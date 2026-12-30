//! The way of the nozzle in a G-code file, for the picture of the plate
//! (F-807, F-810): what is printed where, and what of it is support.
//!
//! The picture is to show the job that goes to the printer, so it is drawn
//! from that job and not from the model. Only what can be seen from outside
//! is told: no infill, and no filament that is pushed out to clean the
//! nozzle.

use std::io::BufRead;

use super::gcode::{lines, value};

/// A straight stretch of printed filament. Lengths in mm, places from the
/// origin of the printer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub from: [f64; 2],
    pub to: [f64; 2],
    /// The height of its top above the plate.
    pub top_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub of: Feature,
}

/// What a stretch is part of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    Part,
    Support,
    /// The rim round a part that holds it on the plate, or a line round
    /// everything. The user pulls it off.
    Brim,
}

/// How far a stretch of an arc turns at most, in degrees.
const TURN_DEG: f64 = 12.0;

/// Tells `each` stretch that can be seen in the G-code `file` of Bambu
/// Studio, or of OrcaSlicer for a printer of Bambu Lab's.
pub(super) fn read(file: impl BufRead, mut each: impl FnMut(Stretch)) -> Result<(), String> {
    let mut nozzle = Nozzle::default();
    lines(file, |line| nozzle.take(line, &mut each))
}

/// Where the nozzle is, and what it prints.
struct Nozzle {
    at: [f64; 2],
    /// Whether a move says how far it goes, and not where to.
    relative: bool,
    /// The same for the filament, and where that stands.
    relative_filament: bool,
    filament_mm: f64,
    /// What is printed: `None` for what cannot be seen.
    of: Option<Feature>,
    top_mm: f64,
    width_mm: f64,
    height_mm: f64,
}

impl Default for Nozzle {
    fn default() -> Self {
        Self {
            at: [0.0; 2],
            relative: false,
            relative_filament: false,
            filament_mm: 0.0,
            of: None,
            top_mm: 0.0,
            width_mm: 0.4,
            height_mm: 0.2,
        }
    }
}

impl Nozzle {
    fn take(&mut self, line: &str, each: &mut impl FnMut(Stretch)) {
        if let Some(comment) = line.strip_prefix(';') {
            self.comment(comment.trim());
            return;
        }
        let code = line.split(';').next().unwrap_or_default();
        let mut words = code.split_ascii_whitespace();
        match words.next() {
            Some("G90") => self.relative = false,
            Some("G91") => self.relative = true,
            Some("M82") => self.relative_filament = false,
            Some("M83") => self.relative_filament = true,
            Some("G92") => {
                if let Some(at) = value(words, 'E') {
                    self.filament_mm = at;
                }
            }
            Some("G0" | "G1") => {
                let to = self.goes_to(words.clone());
                if self.prints(words) {
                    self.stretch(to, each);
                }
                self.at = to;
            }
            Some(turn @ ("G2" | "G3")) => {
                let to = self.goes_to(words.clone());
                let middle = [('I', 0), ('J', 1)]
                    .map(|(axis, i)| self.at[i] + value(words.clone(), axis).unwrap_or(0.0));
                if self.prints(words) {
                    self.arc(middle, to, turn == "G2", each);
                }
                self.at = to;
            }
            _ => {}
        }
    }

    fn comment(&mut self, comment: &str) {
        let size = |text: &str| text.trim().parse().ok().filter(|mm: &f64| *mm > 0.0);
        if let Some(feature) = comment.strip_prefix("FEATURE:") {
            self.of = match feature.trim() {
                "Custom"
                | "Sparse infill"
                | "Internal solid infill"
                | "Internal Bridge"
                | "Internal bridge"
                | "Prime tower" => None,
                "Brim" | "Skirt" => Some(Feature::Brim),
                other if other.starts_with("Support") => Some(Feature::Support),
                _ => Some(Feature::Part),
            };
        } else if let Some(mm) = comment.strip_prefix("Z_HEIGHT:").and_then(size) {
            self.top_mm = mm;
        } else if let Some(mm) = comment.strip_prefix("LAYER_HEIGHT:").and_then(size) {
            self.height_mm = mm;
        } else if let Some(mm) = comment.strip_prefix("LINE_WIDTH:").and_then(size) {
            self.width_mm = mm;
        }
    }

    /// Where a move ends that has these words.
    fn goes_to<'a>(&self, words: impl Iterator<Item = &'a str> + Clone) -> [f64; 2] {
        [('X', 0), ('Y', 1)].map(|(axis, i)| match value(words.clone(), axis) {
            Some(by) if self.relative => self.at[i] + by,
            Some(to) => to,
            None => self.at[i],
        })
    }

    /// Whether a move pushes filament out.
    fn prints<'a>(&mut self, words: impl Iterator<Item = &'a str>) -> bool {
        let Some(e) = value(words, 'E') else {
            return false;
        };
        let fed = if self.relative_filament {
            e
        } else {
            e - self.filament_mm
        };
        self.filament_mm = e;
        fed > 0.0
    }

    fn stretch(&mut self, to: [f64; 2], each: &mut impl FnMut(Stretch)) {
        let Some(of) = self.of else {
            return;
        };
        if to != self.at && to.iter().chain(&self.at).all(|mm| mm.is_finite()) {
            each(Stretch {
                from: self.at,
                to,
                top_mm: self.top_mm,
                width_mm: self.width_mm,
                height_mm: self.height_mm,
                of,
            });
        }
        self.at = to;
    }

    /// An arc round `middle`, as short stretches.
    fn arc(
        &mut self,
        middle: [f64; 2],
        to: [f64; 2],
        clockwise: bool,
        each: &mut impl FnMut(Stretch),
    ) {
        let angle = |at: [f64; 2]| (at[1] - middle[1]).atan2(at[0] - middle[0]).to_degrees();
        let radius = (self.at[0] - middle[0]).hypot(self.at[1] - middle[1]);
        let start = angle(self.at);
        let mut turn = (angle(to) - start).rem_euclid(360.0);
        if clockwise {
            turn -= 360.0;
        }
        // An arc that ends where it starts is a whole circle.
        if turn.abs() < 1e-9 {
            turn = if clockwise { -360.0 } else { 360.0 };
        }
        let steps = (turn.abs() / TURN_DEG).ceil().max(1.0);
        for step in 1..steps as u32 {
            let (y, x) = (start + turn * f64::from(step) / steps)
                .to_radians()
                .sin_cos();
            self.stretch([middle[0] + radius * x, middle[1] + radius * y], each);
        }
        self.stretch(to, each);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(gcode: &str) -> Vec<Stretch> {
        let mut found = Vec::new();
        read(gcode.as_bytes(), |stretch| found.push(stretch)).unwrap();
        found
    }

    /// As OrcaSlicer 2.5.4 writes it for a P1S, made up and short.
    const PLATE: &str = "\
; FEATURE: Custom
G91
G0 Z10 F1200
G90
G0 X240 E15 F400
M83
; Z_HEIGHT: 0.2
; LAYER_HEIGHT: 0.2
G1 X10 Y10 F9000
G1 E.8 F1800
; FEATURE: Outer wall
; LINE_WIDTH: 0.5
G1 X20 Y10 E1
G1 X20 Y20 E1 ; a word: X99
G1 E-.8 F1800
G1 X30 Y30 F9000
; FEATURE: Sparse infill
G1 X40 Y30 E1
; Z_HEIGHT: 0.48
; LAYER_HEIGHT: 0.28
; FEATURE: Support interface
; LINE_WIDTH: 0.42
G1 X40 Y35 E.5
; FEATURE: Brim
G1 X41 Y35 E.1
";

    #[test]
    fn each_printed_stretch_that_can_be_seen_is_told() {
        let [first, second, support, brim] = seen(PLATE)[..] else {
            panic!("four stretches: {:?}", seen(PLATE));
        };
        assert_eq!(
            first,
            Stretch {
                from: [10.0, 10.0],
                to: [20.0, 10.0],
                top_mm: 0.2,
                width_mm: 0.5,
                height_mm: 0.2,
                of: Feature::Part,
            }
        );
        assert_eq!((second.from, second.to), ([20.0, 10.0], [20.0, 20.0]));
        // From where the infill ended.
        assert_eq!((support.from, support.to), ([40.0, 30.0], [40.0, 35.0]));
        assert_eq!((support.top_mm, support.height_mm), (0.48, 0.28));
        assert_eq!(support.of, Feature::Support);
        assert_eq!(brim.of, Feature::Brim);
    }

    #[test]
    fn an_arc_goes_round_its_middle_the_way_it_says() {
        // A quarter to the left, then the same way back, then a circle.
        let arcs = "M83\n; FEATURE: Outer wall\nG1 X10 Y0\n\
                    G3 X0 Y10 I-10 J0 E1\nG2 X10 Y0 I0 J-10 E1\nG2 I-10 J0 E1\n";
        let all = seen(arcs);
        for stretch in &all {
            let off = stretch.to[0].hypot(stretch.to[1]) - 10.0;
            assert!(off.abs() < 1e-9, "{stretch:?}");
        }
        for pair in all.windows(2) {
            assert_eq!(pair[0].to, pair[1].from);
        }
        assert_eq!(all[7].to, [0.0, 10.0]);
        assert_eq!(all[15].to, [10.0, 0.0]);
        assert_eq!(all.len(), 8 + 8 + 30);
        // The quarters stay in the first quadrant, the circle goes down first.
        assert!(all[..16].iter().all(|s| s.to[0] > -1e-9 && s.to[1] > -1e-9));
        assert!(all[16].to[1] < 0.0);
    }

    #[test]
    fn filament_by_its_place_and_moves_by_their_way_count_too() {
        let all = seen(
            "M82\nG92 E0\n; FEATURE: Top surface\nG91\nG1 X5 Y5\nG1 X5 E1\nG1 X5 E1\nG1 Y5 E1.5\n",
        );
        // The second one pushes nothing out.
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].from, all[0].to), ([5.0, 5.0], [10.0, 5.0]));
        assert_eq!((all[1].from, all[1].to), ([15.0, 5.0], [15.0, 10.0]));
    }
}
