//! The time and the filament a G-code file says the print takes (F-510).
//!
//! The slicers write both as comments, at the start or at the end of the
//! file: the numbers their windows show. What the support takes is in no
//! comment, so it is added up from the moves: a comment before each stretch
//! names what it prints.

use std::f64::consts::PI;
use std::io::BufRead;

use super::presets::Settings;
use super::{Sliced, number};

/// The filament's sizes, from its preset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Filament {
    diameter_mm: f64,
    density_g_per_cm3: f64,
}

impl Filament {
    pub(super) fn of(settings: &Settings) -> Self {
        let above_zero = |key| number(settings, key).filter(|n| *n > 0.0);
        Self {
            diameter_mm: above_zero("filament_diameter").unwrap_or(1.75),
            density_g_per_cm3: above_zero("filament_density").unwrap_or(0.0),
        }
    }

    /// The volume of a length of it, in cm³.
    fn cm3(self, length_mm: f64) -> f64 {
        PI * (self.diameter_mm / 2.0).powi(2) * length_mm / 1000.0
    }
}

/// The longest line that is read. The comments with whole settings at the
/// end of a file can be long; no move is.
const MAX_LINE: usize = 512;

/// Reads the numbers of a G-code file, or says what is missing. A slicer
/// that got no settings still ends well and says 0 grams, so zero is
/// missing too.
pub(super) fn read(file: impl BufRead, filament: &Filament) -> Result<Sliced, String> {
    let mut found = Found::default();
    lines(file, |line| found.take(line))?;
    let time_s = found
        .time_s
        .filter(|time| *time > 0)
        .ok_or("its G-code names no time")?;
    let grams = found
        .grams
        .filter(|grams| *grams > 0.0)
        .ok_or("its G-code names no filament")?;
    let support_cm3 = filament.cm3(found.support_mm);
    Ok(Sliced {
        time_s,
        grams,
        support_grams: support_cm3 * filament.density_g_per_cm3,
        support_cm3,
    })
}

/// Tells `each` line of a G-code file, without the space around it.
pub(super) fn lines(mut file: impl BufRead, mut each: impl FnMut(&str)) -> Result<(), String> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let more = file
            .read_until(b'\n', &mut line)
            .map_err(|err| format!("its G-code does not read: {}", err.kind()))?;
        if more == 0 {
            return Ok(());
        }
        line.truncate(MAX_LINE);
        // A cut or damaged character only ends the line early.
        let text = match std::str::from_utf8(&line) {
            Ok(text) => text,
            Err(err) => std::str::from_utf8(&line[..err.valid_up_to()]).unwrap_or_default(),
        };
        each(text.trim());
    }
}

/// What the lines read so far say.
#[derive(Default)]
struct Found {
    time_s: Option<u64>,
    grams: Option<f64>,
    /// Whether the moves print support now.
    supporting: bool,
    /// Whether a move says how much filament it takes, and not where the
    /// filament then stands.
    relative: bool,
    /// Where the filament stands, in mm.
    at_mm: f64,
    /// The filament the support takes, in mm.
    support_mm: f64,
}

impl Found {
    fn take(&mut self, line: &str) {
        if let Some(comment) = line.strip_prefix(';') {
            self.comment(comment.trim());
            return;
        }
        let code = line.split(';').next().unwrap_or_default();
        let mut words = code.split_ascii_whitespace();
        match words.next() {
            Some("M83") => self.relative = true,
            Some("M82") => self.relative = false,
            Some("G92") => {
                if let Some(at) = value(words, 'E') {
                    self.at_mm = at;
                }
            }
            // Straight moves and arcs.
            Some("G0" | "G1" | "G2" | "G3") => {
                let Some(e) = value(words.clone(), 'E') else {
                    return;
                };
                let fed = if self.relative { e } else { e - self.at_mm };
                self.at_mm = e;
                // Without a way along the plate the filament only moves back
                // into the nozzle, or out of it.
                let moves = words.clone().any(|w| w.starts_with(['X', 'Y', 'I', 'J']));
                if self.supporting && moves && fed > 0.0 {
                    self.support_mm += fed;
                }
            }
            _ => {}
        }
    }

    fn comment(&mut self, comment: &str) {
        // Bambu Studio, and OrcaSlicer for Bambu Lab's printers, name what
        // is printed as `FEATURE: Support`; the others as `TYPE:Support
        // material`.
        if let Some(feature) = comment
            .strip_prefix("FEATURE:")
            .or_else(|| comment.strip_prefix("TYPE:"))
        {
            self.supporting = feature.trim_start().starts_with("Support");
        } else if let Some((_, total)) = comment.split_once("total estimated time:") {
            self.time_s = duration(total);
        } else if let Some(time) = after(comment, "estimated printing time (normal mode)") {
            self.time_s = self.time_s.or_else(|| duration(time));
        } else if let Some(grams) = after(comment, "total filament weight [g]")
            .or_else(|| after(comment, "filament used [g]"))
        {
            // One number for each filament.
            let sum: Option<f64> = grams.split(',').map(|g| g.trim().parse::<f64>().ok()).sum();
            self.grams = self.grams.or(sum.filter(|g| g.is_finite()));
        }
    }
}

/// What stands after `name` and a `=` or a `:`.
fn after<'a>(comment: &'a str, name: &str) -> Option<&'a str> {
    let rest = comment.strip_prefix(name)?.trim_start();
    rest.strip_prefix(['=', ':']).map(str::trim)
}

/// The number after the letter `axis` in a move's words.
pub(super) fn value<'a>(mut words: impl Iterator<Item = &'a str>, axis: char) -> Option<f64> {
    words.find_map(|word| word.strip_prefix(axis)?.parse().ok())
}

/// A time such as `1d 2h 3m 4s`, in seconds.
fn duration(text: &str) -> Option<u64> {
    let mut seconds = 0_u64;
    for word in text.split_ascii_whitespace() {
        let unit = word.chars().last()?;
        let count: u64 = word.strip_suffix(unit)?.parse().ok()?;
        let of = match unit {
            'd' => 86_400,
            'h' => 3_600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        seconds = seconds.checked_add(count.checked_mul(of)?)?;
    }
    (!text.trim().is_empty()).then_some(seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLA: Filament = Filament {
        diameter_mm: 1.75,
        density_g_per_cm3: 1.24,
    };

    fn sliced(gcode: &str) -> Result<Sliced, String> {
        read(gcode.as_bytes(), &PLA)
    }

    /// The head of a file as Bambu Studio writes it, and OrcaSlicer for a
    /// printer of Bambu Lab's.
    const BAMBU: &str = "\
; HEADER_BLOCK_START
; model printing time: 13m 52s; total estimated time: 19m 46s
; total layer number: 125
; total filament length [mm] : 2321.13
; total filament weight [g] : 6.92
; HEADER_BLOCK_END
";

    #[test]
    fn the_whole_time_counts_with_the_printers_start() {
        let sliced = sliced(BAMBU).unwrap();
        assert_eq!(sliced.time_s, 19 * 60 + 46);
        assert_eq!(sliced.grams, 6.92);
        assert_eq!((sliced.support_grams, sliced.support_cm3), (0.0, 0.0));
    }

    #[test]
    fn prusaslicer_says_it_at_the_end_and_for_each_filament() {
        let sliced = sliced(
            "G1 X1 Y1 E1\n\
             ; filament used [mm] = 100.0, 50.0\n\
             ; filament used [g] = 1.50, 0.25\n\
             ; total filament used [g] = 1.75\n\
             ; estimated printing time (normal mode) = 1d 2h 3m 4s\n\
             ; estimated printing time (silent mode) = 9d 0h 0m 0s\n",
        )
        .unwrap();
        assert_eq!(sliced.time_s, 86_400 + 2 * 3_600 + 3 * 60 + 4);
        assert_eq!(sliced.grams, 1.75);
    }

    #[test]
    fn only_the_moves_of_support_count_as_support() {
        // 100 mm of filament for the support, and as much for the part. The
        // filament is drawn back and pushed out again on the way.
        let relative = "\
M83
; FEATURE: Outer wall
G1 X10 Y10 E100
; FEATURE: Support
G1 E-0.8 F1800
G1 X20 Y20 F9000
G1 E0.8 F1800
G1 X30 E40
G3 X40 Y20 I5 J5 E20
; FEATURE: Support interface
G1 Y30 E40 ; a word: E500
; FEATURE: Inner wall
G1 X1 Y1 E3
";
        // The same with the filament's place in each move.
        let absolute = "\
M82
G92 E0
;TYPE:External perimeter
G1 X10 Y10 E100
;TYPE:Support material
G1 E99.2 F1800
G1 X20 Y20 F9000
G1 E100 F1800
G1 X30 E140
G92 E0
G3 X40 Y20 I5 J5 E20
;TYPE:Support material interface
G1 Y30 E60
;TYPE:Perimeter
G1 X1 Y1 E63
";
        for moves in [relative, absolute] {
            let sliced = sliced(&format!("{BAMBU}{moves}")).unwrap();
            let cm3 = PI * 0.875 * 0.875 * 100.0 / 1000.0;
            assert!((sliced.support_cm3 - cm3).abs() < 1e-9, "{sliced:?}");
            assert!((sliced.support_grams - cm3 * 1.24).abs() < 1e-9);
        }
    }

    #[test]
    fn a_file_without_numbers_gives_none() {
        assert_eq!(sliced("").unwrap_err(), "its G-code names no time");
        // Bambu Studio says success and 0 g when its presets were not whole.
        let nothing = BAMBU.replace("6.92", "0.00");
        assert_eq!(
            sliced(&nothing).unwrap_err(),
            "its G-code names no filament"
        );
        let odd = BAMBU.replace("19m 46s", "soon");
        assert_eq!(sliced(&odd).unwrap_err(), "its G-code names no time");
    }

    #[test]
    fn a_long_line_and_broken_text_do_not_stop_it() {
        let mut file = format!("; start = {}\n", "é".repeat(4000)).into_bytes();
        file.extend(b"; thumbnail \xff\xfe\n");
        file.extend(BAMBU.as_bytes());
        assert_eq!(read(&file[..], &PLA).unwrap().grams, 6.92);
    }
}
