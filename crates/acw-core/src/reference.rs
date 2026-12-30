//! The files a project refers to: models brought in as reference bodies, the
//! images its blueprints show, and the drawings whose outlines its sketches
//! hold (F-700, F-701, F-704, F-709; architecture, "Files brought in").
//!
//! A file lies in the project's `references/` folder under the SHA-256 of
//! its bytes, and `references.lock` holds what is known of it: the name it
//! had, where it came from, its license, and whether it may be passed on.
//! A feature or a blueprint names it by that hash, so it can only ever mean
//! the file it was made with.
//!
//! The name, the source and the license are text from outside: a project
//! may come from another computer. They are shown to the user, and no
//! message here quotes them (NF-12).

use serde::{Deserialize, Serialize};

use crate::display;

/// The schema version of `references.lock` this module reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The most characters of a source or a license.
pub const MAX_TEXT_CHARS: usize = 300;

/// The most bytes a file has. The geometry worker reads no more either.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// The widest and highest image, in pixels: what every graphics card takes
/// as one picture.
pub const MAX_PIXELS: u32 = 16_384;

/// The most pixels an image has in all: a large sheet scanned at 300 dpi.
pub const MAX_AREA: u64 = 100_000_000;

/// How large a project's reference and body geometry is beside the real
/// thing (F-103): at least 1:1000, and at most 100:1.
pub const SCALES: std::ops::RangeInclusive<f64> = 0.001..=100.0;

/// The 7 of a project of 1:7, whose scale is a seventh: what the user typed,
/// without what the division left over.
pub fn one_to(scale: f64) -> f64 {
    (1e9 / scale).round() / 1e9
}

/// A scale as people write it: `1:7`, and `2:1` for a project twice as large
/// as the real thing.
pub fn ratio(one_to: f64) -> String {
    if one_to < 1.0 {
        return format!("{}:1", self::one_to(one_to));
    }
    format!("1:{one_to}")
}

/// How a file is named, as a message says it.
pub const NAMED: &str =
    "a file is named by its SHA-256 and step, stl, 3mf, obj, svg, dxf, png, jpg or webp";

/// What a file is, by its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Step,
    Stl,
    #[serde(rename = "3mf")]
    ThreeMf,
    Obj,
    Svg,
    Dxf,
    Png,
    Jpg,
    Webp,
}

impl Format {
    pub const ALL: [Self; 9] = [
        Self::Step,
        Self::Stl,
        Self::ThreeMf,
        Self::Obj,
        Self::Svg,
        Self::Dxf,
        Self::Png,
        Self::Jpg,
        Self::Webp,
    ];

    /// The extension its files have in `references/`.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Step => "step",
            Self::Stl => "stl",
            Self::ThreeMf => "3mf",
            Self::Obj => "obj",
            Self::Svg => "svg",
            Self::Dxf => "dxf",
            Self::Png => "png",
            Self::Jpg => "jpg",
            Self::Webp => "webp",
        }
    }

    /// Whether it is a picture, for a blueprint.
    pub fn is_image(self) -> bool {
        matches!(self, Self::Png | Self::Jpg | Self::Webp)
    }

    /// Whether it is a drawing of lines, whose outlines a sketch takes
    /// (F-701).
    pub fn is_drawing(self) -> bool {
        matches!(self, Self::Svg | Self::Dxf)
    }

    /// Whether it is a model, which stands in a part as a reference body.
    pub fn is_model(self) -> bool {
        !self.is_image() && !self.is_drawing()
    }

    /// Whether it is a model whose numbers have no unit of their own.
    pub fn takes_unit(self) -> bool {
        matches!(self, Self::Stl | Self::Obj)
    }

    /// The format of the file named `file` in `references/`:
    /// `<sha256>.<extension>`. None for any other name, so nothing that
    /// comes from a project's files can name a path.
    pub fn of(file: &str) -> Option<Self> {
        let (hash, extension) = file.split_once('.')?;
        let hashed = hash.len() == 64
            && hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        Self::ALL
            .into_iter()
            .find(|format| hashed && format.extension() == extension)
    }
}

/// What `references.lock` holds of a file (F-709).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReferenceFile {
    /// What the file was called when it was picked.
    pub name: String,
    pub bytes: u64,
    /// An image's width and height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pixels: Option<[u32; 2]>,
    /// Where the user got it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Its license, in the user's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Whether the license lets the user pass the file on. A file nobody
    /// said so of counts as one that may not be.
    #[serde(default)]
    pub may_share: bool,
}

impl ReferenceFile {
    /// Why `file` cannot be kept as this, or None. The message quotes
    /// nothing of the record.
    pub fn problem(&self, file: &str) -> Option<&'static str> {
        let Some(format) = Format::of(file) else {
            return Some(NAMED);
        };
        let one_line = |text: &str, most: usize| {
            !text.trim().is_empty()
                && text.chars().count() <= most
                && !text.chars().any(display::unseen)
        };
        let texts = [self.source.as_deref(), self.license.as_deref()];
        if !one_line(&self.name, MAX_TEXT_CHARS) {
            Some("the file's name is one line of plain text")
        } else if !texts
            .into_iter()
            .flatten()
            .all(|text| one_line(text, MAX_TEXT_CHARS))
        {
            Some("a source and a license are one line of plain text, up to 300 characters")
        } else if !(1..=MAX_BYTES).contains(&self.bytes) {
            Some("a file has 1 byte to 64 MB")
        } else if format.is_image() != self.pixels.is_some() {
            Some("an image has a width and a height in pixels, and no other file has")
        } else if self
            .pixels
            .is_some_and(|size| size.iter().any(|side| !(1..=MAX_PIXELS).contains(side)))
        {
            Some("an image is 1 to 16384 pixels wide and high")
        } else if self
            .pixels
            .is_some_and(|[wide, high]| u64::from(wide) * u64::from(high) > MAX_AREA)
        {
            Some("an image has at most 100 million pixels")
        } else {
            None
        }
    }
}

/// `text` as a name, a source or a license is kept: one line, with single
/// spaces, nothing in it that is not seen, and cut to the longest a record
/// takes. None when nothing is left.
pub fn tidy(text: &str) -> Option<String> {
    let seen: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !display::unseen(*c))
        .collect();
    let line = seen.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = line.chars().take(MAX_TEXT_CHARS).collect();
    let cut = cut.trim_end();
    (!cut.is_empty()).then(|| cut.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00f1e2d3c4b5a69788796a5b4c3d2e1f0";

    fn model() -> ReferenceFile {
        ReferenceFile {
            name: "motor.step".into(),
            bytes: 1200,
            pixels: None,
            source: Some("The maker's page".into()),
            license: None,
            may_share: false,
        }
    }

    #[test]
    fn a_file_is_named_by_its_hash_and_nothing_else() {
        assert_eq!(Format::of(&format!("{HASH}.step")), Some(Format::Step));
        assert_eq!(Format::of(&format!("{HASH}.webp")), Some(Format::Webp));
        for bad in [
            HASH.to_string(),
            format!("{HASH}.exe"),
            format!("{HASH}.STEP"),
            format!("{HASH}.step.stl"),
            format!("../{HASH}.step"),
            format!("{}.step", &HASH[1..]),
            format!("{}.step", HASH.to_uppercase()),
            format!("{HASH}/../x.step"),
        ] {
            assert_eq!(Format::of(&bad), None, "{bad}");
        }
    }

    #[test]
    fn a_record_says_what_a_file_is() {
        let step = format!("{HASH}.step");
        let png = format!("{HASH}.png");
        assert_eq!(model().problem(&step), None);
        let with = |edit: fn(&mut ReferenceFile)| {
            let mut record = model();
            edit(&mut record);
            record
        };
        assert!(with(|r| r.name = " ".into()).problem(&step).is_some());
        assert!(with(|r| r.name = "a\nb".into()).problem(&step).is_some());
        assert!(
            with(|r| r.name = "a\u{202E}b".into())
                .problem(&step)
                .is_some()
        );
        assert!(
            with(|r| r.license = Some(String::new()))
                .problem(&step)
                .is_some()
        );
        assert!(
            with(|r| r.source = Some("x".repeat(301)))
                .problem(&step)
                .is_some()
        );
        assert!(with(|r| r.bytes = 0).problem(&step).is_some());
        assert!(with(|r| r.bytes = MAX_BYTES + 1).problem(&step).is_some());
        assert!(model().problem("motor.step").is_some());
        // An image has its size, and only an image has one.
        let sized = with(|r| r.pixels = Some([1600, 900]));
        assert_eq!(sized.problem(&png), None);
        assert!(sized.problem(&step).is_some());
        assert!(model().problem(&png).is_some());
        assert!(with(|r| r.pixels = Some([0, 9])).problem(&png).is_some());
        assert!(
            with(|r| r.pixels = Some([9, 16_385]))
                .problem(&png)
                .is_some()
        );
        assert!(
            with(|r| r.pixels = Some([10_001, 10_000]))
                .problem(&png)
                .is_some()
        );
    }

    #[test]
    fn text_is_kept_as_one_line_that_is_seen_whole() {
        assert_eq!(tidy("  a\r\n b\t c ").as_deref(), Some("a b c"));
        assert_eq!(
            tidy("ev\u{202E}il\u{0007}.stl").as_deref(),
            Some("evil.stl")
        );
        assert_eq!(tidy(" \n\u{200B} "), None);
        assert_eq!(tidy(&"x".repeat(400)).unwrap().len(), 300);
    }
}
