//! Whether a part fits a printer's usable volume (F-802).
//!
//! The check reads the box of the part as it lies on the plate: X and Y on
//! the plate and Z up. For a part as modeled those are its own axes; one
//! that was laid on a face has the box it has there (F-506). Turns about Z
//! are tried too: they change nothing about how a part prints, unlike laying
//! it on another face.
//!
//! - **A box** ([`Usable::fit`]) is tried as it is and turned a quarter turn.
//! - **A part** ([`Usable::fit_turned`]) that fits neither way is tried in the
//!   middle of the bed, in every whole degree, by its [`Outline`]. So a long
//!   part may lie on the slant. The way that leaves the most room to the
//!   edge wins, and of two alike the smaller turn (NF-09).
//! - **The limits** are the usable area less the edge margin on both sides,
//!   and the printable height (D-07, F-801). Where the box sits in model
//!   space does not matter: the slicer places it on the plate.
//! - **The excess** is how far the box reaches past each limit, in mm.
//!   Lengths within [`SLACK_MM`] of a limit fit, so a 256 mm part fits a
//!   256 mm plate in spite of the kernel's rounding.
//! - **Exclusion zones** take corners and strips of the plate. A box that
//!   fits every limit but finds no place on the plate, inside the margin,
//!   clear of them names the zones in its way. From the box alone nobody can
//!   tell whether the part would clear them, as a round one may. Its outline
//!   tells, in the middle of the bed.

use serde::Serialize;

use crate::outline::Outline;
use crate::packing::{HAIR_MM, Piece, ZONE_APART_MM};
use crate::profile::{ExclusionZone, Usable};

/// Two lengths closer than this, in mm, are equal: the kernel's numbers
/// carry rounding noise far below what a print shows (NF-21).
pub const SLACK_MM: f64 = 1e-6;

/// How a part's box sits in a printer's usable volume.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VolumeFit {
    /// The box's length along X, Y and Z, in mm, as it was given.
    pub size_mm: [f64; 3],
    /// The usable length along X, Y and Z, in mm.
    pub limit_mm: [f64; 3],
    /// How far the box, as given, reaches past each limit, in mm: 0
    /// where it fits.
    pub excess_mm: [f64; 3],
    /// What the fit means: for the box as given, or turned where the turn
    /// does better.
    pub verdict: VolumeVerdict,
    /// How far the part is turned about Z for the verdict, in degrees,
    /// counter-clockwise from above: 0 as given, 90 where a quarter turn does
    /// better, and any other whole degree for one that fits only on the slant.
    pub turn_deg: u16,
    /// It fits in the middle of the bed and there alone, as far as anyone
    /// looked: on the slant, or since a zone reaches only into a corner of
    /// its box that holds nothing.
    pub middle_only: bool,
    /// The exclusion zones that leave the box no place on the plate, by
    /// name, in the profile's order, for the box as the verdict has it.
    /// Only a box that fits the limits along X and Y is placed, so a box
    /// too wide for the plate names none.
    pub zones: Vec<String>,
}

/// What the fit means for the part, from best to worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeVerdict {
    /// The box fits, with a place on the plate clear of every exclusion
    /// zone.
    Fits,
    /// The box fits the limits, but every place on the plate reaches into
    /// an exclusion zone: the part fits only if its outline clears them.
    Zones,
    /// The box reaches past a limit along at least one axis.
    TooBig,
}

impl VolumeFit {
    /// What keeps the part from fitting, in English, as a tool reports it,
    /// or None when it fits. The window writes its own text in the user's
    /// language (NF-19).
    pub fn problem(&self) -> Option<String> {
        let size = triple(self.size_mm);
        let limit = triple(self.limit_mm);
        let turned = if self.turn_deg == 0 {
            String::new()
        } else {
            format!(", turned {} about Z,", self.turn())
        };
        match self.verdict {
            VolumeVerdict::Fits => None,
            VolumeVerdict::TooBig => {
                let past: Vec<String> = ["X", "Y", "Z"]
                    .iter()
                    .zip(self.excess_mm)
                    .filter(|(_, e)| *e > 0.0)
                    .map(|(axis, e)| format!("{} along {axis}", length(e)))
                    .collect();
                Some(format!(
                    "its box of {size} mm reaches past the usable {limit} mm by {}",
                    and_list(&past)
                ))
            }
            VolumeVerdict::Zones => {
                let zones: Vec<String> = self.zones.iter().map(|z| format!("{z:?}")).collect();
                let (noun, them) = if zones.len() == 1 {
                    ("zone", "it")
                } else {
                    ("zones", "them")
                };
                Some(format!(
                    "its box of {size} mm{turned} fits the usable {limit} mm, but finds no \
                     place on the plate clear of the exclusion {noun} {}: the part fits only \
                     if its outline clears {them}",
                    and_list(&zones)
                ))
            }
        }
    }

    /// How the part fits when that is worth saying, in English: a part
    /// that fits only once turned about Z.
    pub fn note(&self) -> Option<String> {
        (self.verdict == VolumeVerdict::Fits && self.turn_deg != 0).then(|| {
            format!(
                "its box of {} mm fits the usable {} mm once turned {} about Z",
                triple(self.size_mm),
                triple(self.limit_mm),
                self.turn()
            )
        })
    }

    fn turn(&self) -> String {
        match self.turn_deg {
            90 => "a quarter turn".into(),
            turn => format!("by {turn} degrees"),
        }
    }
}

/// A length as people read it: to the thousandth of a millimetre, without
/// trailing zeros. A value that is not a number reads as `?`.
fn mm(value: f64) -> String {
    if !value.is_finite() {
        return "?".into();
    }
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}

/// A length above zero with its unit, or `an unknown length`. One that
/// would read as 0 reads as less than the thousandth it rounds to.
fn length(value: f64) -> String {
    if !value.is_finite() {
        "an unknown length".into()
    } else if value < 0.0005 {
        "less than 0.001 mm".into()
    } else {
        format!("{} mm", mm(value))
    }
}

fn triple(values: [f64; 3]) -> String {
    values.map(mm).join(" x ")
}

fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

impl Usable {
    /// The usable length along X, Y and Z, in mm: the printable area less
    /// the edge margin on both sides, and the printable height.
    pub fn limits_mm(&self) -> [f64; 3] {
        [
            self.x_mm - 2.0 * self.edge_margin_mm,
            self.y_mm - 2.0 * self.edge_margin_mm,
            self.height_mm,
        ]
    }

    /// How a box of `size_mm`, along X, Y and Z, sits in this volume
    /// (F-802): as given, or turned a quarter turn about Z where that does
    /// better. The excess is always the box's as given. A length
    /// that is not a finite number, or below zero, never fits: its excess
    /// is infinite.
    pub fn fit(&self, size_mm: [f64; 3]) -> VolumeFit {
        let limit_mm = self.limits_mm();
        let (excess_mm, verdict, zones) = self.place(size_mm, limit_mm);
        let turned = self.place([size_mm[1], size_mm[0], size_mm[2]], limit_mm);
        let (verdict, turn_deg, zones) = if turned.1 < verdict {
            (turned.1, 90, turned.2)
        } else {
            (verdict, 0, zones)
        };
        VolumeFit {
            size_mm,
            limit_mm,
            excess_mm,
            verdict,
            turn_deg,
            middle_only: false,
            zones,
        }
    }

    /// How a part that looks like `outline` from above and is `height_mm` high
    /// sits in this volume (F-802): as [`Usable::fit`] says of its box, and
    /// where that finds no place, in the middle of the bed, turned about Z in
    /// whole degrees. A part that is too high is not turned.
    pub fn fit_turned(&self, outline: &Outline, height_mm: f64) -> VolumeFit {
        let [x, y] = outline.size_mm();
        let straight = self.fit([x, y, height_mm]);
        if straight.verdict == VolumeVerdict::Fits || straight.excess_mm[2] > 0.0 {
            return straight;
        }
        let Some(turn_deg) = self.turn_in_the_middle(outline) else {
            return straight;
        };
        VolumeFit {
            verdict: VolumeVerdict::Fits,
            turn_deg,
            middle_only: true,
            zones: Vec::new(),
            ..straight
        }
    }

    /// The turn about Z that gives a part a place in the middle of the bed:
    /// none or one by quarters if that does, else the one that leaves the most
    /// room to the edge. Half a turn more takes the same room, but puts other
    /// corners of the part over the zones. It stays [`ZONE_APART_MM`] off a zone, or a hair where
    /// no turn leaves that.
    fn turn_in_the_middle(&self, outline: &Outline) -> Option<u16> {
        [ZONE_APART_MM, HAIR_MM].into_iter().find_map(|apart| {
            let room = |turn: u16| {
                let piece = Piece::of(&outline.turned(turn), false);
                self.room_in_the_middle(&piece, apart)
            };
            let mut quarters = [0, 90, 180, 270].into_iter();
            let straight = quarters.find(|turn| room(*turn).is_some());
            straight.or_else(|| {
                let found = (1..360).filter_map(|turn| Some((room(turn)?, turn)));
                let best = found.min_by_key(|(room, turn)| (-room, *turn))?;
                Some(best.1)
            })
        })
    }

    /// The excess, verdict and zones in the way of a box lying as
    /// `size_mm` says.
    fn place(
        &self,
        size_mm: [f64; 3],
        limit_mm: [f64; 3],
    ) -> ([f64; 3], VolumeVerdict, Vec<String>) {
        let excess_mm: [f64; 3] = std::array::from_fn(|i| excess(size_mm[i], limit_mm[i]));
        if excess_mm.iter().any(|e| *e > 0.0) {
            let zones = if excess_mm[0] == 0.0 && excess_mm[1] == 0.0 {
                self.zones_in_the_way(size_mm[0], size_mm[1])
            } else {
                Vec::new()
            };
            return (excess_mm, VolumeVerdict::TooBig, zones);
        }
        let zones = self.zones_in_the_way(size_mm[0], size_mm[1]);
        let verdict = if zones.is_empty() {
            VolumeVerdict::Fits
        } else {
            VolumeVerdict::Zones
        };
        (excess_mm, verdict, zones)
    }

    /// The zones that leave a box of `width_mm` by `depth_mm` no place on
    /// the plate, or none when it has one. The box fits the area less the
    /// margins.
    ///
    /// A place is the box's front-left corner. The places a zone takes form
    /// an open rectangle, so the free places are a closed set: if there is
    /// one, sliding it left and then to the front stops at the margin or at
    /// a zone's right or back edge beyond the margin. Those few corners are
    /// all the places to try.
    fn zones_in_the_way(&self, width_mm: f64, depth_mm: f64) -> Vec<String> {
        let margin = self.edge_margin_mm;
        let x_max = (self.x_mm - margin - width_mm).max(margin);
        let y_max = (self.y_mm - margin - depth_mm).max(margin);
        let takes = |zone: &ExclusionZone, x: f64, y: f64| {
            x > zone.x_min_mm - width_mm + SLACK_MM
                && x < zone.x_max_mm - SLACK_MM
                && y > zone.y_min_mm - depth_mm + SLACK_MM
                && y < zone.y_max_mm - SLACK_MM
        };
        let zones = &self.exclusion_zones;
        // A zone edge inside the margin stops nothing: the margin does.
        let xs = std::iter::once(margin).chain(zones.iter().map(|z| z.x_max_mm.max(margin)));
        let free = xs.filter(|x| *x <= x_max + SLACK_MM).any(|x| {
            let ys = std::iter::once(margin).chain(zones.iter().map(|z| z.y_max_mm.max(margin)));
            ys.filter(|y| *y <= y_max + SLACK_MM)
                .any(|y| !zones.iter().any(|zone| takes(zone, x, y)))
        });
        if free {
            return Vec::new();
        }
        // Every zone that takes a place the margins leave the box; a zone
        // inside the margin takes none. Each name once: an imported
        // printer's zones share theirs.
        let mut names: Vec<String> = Vec::new();
        for zone in zones.iter().filter(|zone| {
            zone.x_min_mm - width_mm + SLACK_MM < x_max
                && zone.x_max_mm - SLACK_MM > margin
                && zone.y_min_mm - depth_mm + SLACK_MM < y_max
                && zone.y_max_mm - SLACK_MM > margin
        }) {
            if !names.contains(&zone.name) {
                names.push(zone.name.clone());
            }
        }
        names
    }
}

impl Usable {
    /// Where a box of `width_mm` by `depth_mm`, as given, goes on the
    /// plate for the slicer (F-509): the middle of its footprint, in plate
    /// coordinates. It is the middle of the bed when the box lies there
    /// inside the margins and clear of every exclusion zone, and
    /// otherwise the free place nearest it, so a part that fits the plate
    /// goes where the printer can print it. It stays [`ZONE_APART_MM`] off
    /// a zone, or a hair where that leaves no place, since a slicer refuses
    /// a part that touches one ([`crate::packing`]). The middle with a hair
    /// goes before another place with more, since a slicer moves the part to
    /// the middle anyway ([`Usable::slicer_move`]). The box is not turned.
    /// `None` when it finds no such place: too wide or deep for the area
    /// inside the margins, or in the way of a zone wherever it goes.
    ///
    /// The places a zone takes form an open rectangle, so the free places
    /// are a closed set. The free place nearest the middle is the middle
    /// itself, or lies on an edge of a taken rectangle or of the area, at
    /// the middle's own coordinate along that edge or at another edge's.
    /// Those few points are all the places to try. Of two places equally
    /// near, the one further left, then further to the front, wins, so the
    /// same box always goes to the same place (NF-09).
    pub fn spot_on_plate(&self, width_mm: f64, depth_mm: f64) -> Option<[f64; 2]> {
        let spots =
            [ZONE_APART_MM, HAIR_MM].map(|apart| self.spot_off_zones(width_mm, depth_mm, apart));
        let middle = self.middle_mm();
        let is_middle = |spot: &[f64; 2]| {
            let off = |i: usize| (spot[i] - middle[i]).abs();
            off(0) < SLACK_MM && off(1) < SLACK_MM
        };
        let found = || spots.iter().flatten();
        found()
            .find(|spot| is_middle(spot))
            .or(found().next())
            .copied()
    }

    /// The spot with `apart` mm between the box and every zone.
    fn spot_off_zones(&self, width_mm: f64, depth_mm: f64, apart: f64) -> Option<[f64; 2]> {
        if !(width_mm.is_finite() && depth_mm.is_finite() && width_mm >= 0.0 && depth_mm >= 0.0) {
            return None;
        }
        let margin = self.edge_margin_mm;
        let x_max = self.x_mm - margin - width_mm;
        let y_max = self.y_mm - margin - depth_mm;
        if x_max < margin - SLACK_MM || y_max < margin - SLACK_MM {
            return None;
        }
        let (x_max, y_max) = (x_max.max(margin), y_max.max(margin));
        // The box's front-left corner when its middle is the bed's.
        let [middle_x, middle_y] = self.middle_mm();
        let centre = [
            (middle_x - width_mm / 2.0).clamp(margin, x_max),
            (middle_y - depth_mm / 2.0).clamp(margin, y_max),
        ];
        let zones: Vec<ExclusionZone> = self
            .exclusion_zones
            .iter()
            .map(|zone| ExclusionZone {
                x_min_mm: zone.x_min_mm - apart,
                y_min_mm: zone.y_min_mm - apart,
                x_max_mm: zone.x_max_mm + apart,
                y_max_mm: zone.y_max_mm + apart,
                ..zone.clone()
            })
            .collect();
        let along = |middle: f64, low: f64, high: f64, edges: Vec<f64>| -> Vec<f64> {
            let mut at = vec![middle, low, high];
            at.extend(
                edges
                    .into_iter()
                    .filter(|e| *e >= low - SLACK_MM && *e <= high + SLACK_MM)
                    .map(|e| e.clamp(low, high)),
            );
            at
        };
        let xs = along(
            centre[0],
            margin,
            x_max,
            zones
                .iter()
                .flat_map(|z| [z.x_min_mm - width_mm, z.x_max_mm])
                .collect(),
        );
        let ys = along(
            centre[1],
            margin,
            y_max,
            zones
                .iter()
                .flat_map(|z| [z.y_min_mm - depth_mm, z.y_max_mm])
                .collect(),
        );
        let takes = |zone: &ExclusionZone, x: f64, y: f64| {
            x > zone.x_min_mm - width_mm + SLACK_MM
                && x < zone.x_max_mm - SLACK_MM
                && y > zone.y_min_mm - depth_mm + SLACK_MM
                && y < zone.y_max_mm - SLACK_MM
        };
        let distance = |x: f64, y: f64| (x - centre[0]).powi(2) + (y - centre[1]).powi(2);
        let best = xs
            .iter()
            .flat_map(|x| ys.iter().map(move |y| (*x, *y)))
            .filter(|(x, y)| !zones.iter().any(|zone| takes(zone, *x, *y)))
            .min_by(|a, b| {
                distance(a.0, a.1)
                    .total_cmp(&distance(b.0, b.1))
                    .then(a.0.total_cmp(&b.0))
                    .then(a.1.total_cmp(&b.1))
            })?;
        Some([best.0 + width_mm / 2.0, best.1 + depth_mm / 2.0])
    }
}

/// How far `size` reaches past `limit`: 0 within [`SLACK_MM`], infinite
/// for a length that is not a number or below zero.
fn excess(size: f64, limit: f64) -> f64 {
    if !size.is_finite() || size < 0.0 {
        f64::INFINITY
    } else if size <= limit + SLACK_MM {
        0.0
    } else {
        size - limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::PrinterProfile;

    fn p1s() -> Usable {
        let text = include_str!("../data/printers/bambu-lab-p1s.toml");
        PrinterProfile::parse("bambu-lab-p1s.toml", text)
            .unwrap()
            .usable
    }

    fn plain(x_mm: f64, y_mm: f64, height_mm: f64, edge_margin_mm: f64) -> Usable {
        Usable {
            x_mm,
            y_mm,
            height_mm,
            edge_margin_mm,
            corner_mm: [0.0; 2],
            bed_middle_mm: None,
            cite: vec!["s".into()],
            exclusion_zones: Vec::new(),
        }
    }

    /// The box's footprint, front-left and back-right corners, around a
    /// spot.
    fn footprint(spot: [f64; 2], width: f64, depth: f64) -> [f64; 4] {
        [
            spot[0] - width / 2.0,
            spot[1] - depth / 2.0,
            spot[0] + width / 2.0,
            spot[1] + depth / 2.0,
        ]
    }

    #[test]
    fn a_box_clear_of_the_zones_goes_on_the_middle_of_the_plate() {
        assert_eq!(p1s().spot_on_plate(40.0, 20.0), Some([128.0, 128.0]));
        // Centred, a box as wide as the plate just touches the cutter
        // stopper's back edge, which a slicer refuses: it goes 1 mm back. A
        // deeper one has less room there, and one still deeper none.
        assert_eq!(p1s().spot_on_plate(256.0, 200.0), Some([128.0, 129.0]));
        // Half a millimetre off it, the middle is clear, and a slicer would
        // move the part there anyway (ACW-265).
        assert_eq!(p1s().spot_on_plate(256.0, 199.0), Some([128.0, 128.0]));
        assert_eq!(p1s().spot_on_plate(256.0, 227.5), Some([128.0, 141.76]));
        assert_eq!(p1s().spot_on_plate(256.0, 228.0), None);
        assert_eq!(p1s().spot_on_plate(256.0, 240.0), None);
        assert_eq!(
            plain(256.0, 256.0, 250.0, 0.0).spot_on_plate(256.0, 256.0),
            Some([128.0, 128.0])
        );
    }

    #[test]
    fn a_box_the_middle_puts_on_a_zone_moves_to_the_nearest_free_place() {
        // ACW-58 review: centred, a 240 x 220 mm box lies on the P1S's
        // filament cutter stopper (x 0 to 18, y 0 to 28).
        let usable = p1s();
        let spot = usable.spot_on_plate(240.0, 220.0).unwrap();
        let [x0, y0, x1, y1] = footprint(spot, 240.0, 220.0);
        assert!(
            x0 >= -SLACK_MM && y0 >= -SLACK_MM && x1 <= 256.0 + SLACK_MM && y1 <= 256.0 + SLACK_MM
        );
        assert!(x0 >= 18.0 - SLACK_MM || y0 >= 28.0 - SLACK_MM, "{spot:?}");
        // The nearest: moved back to clear the zone, as little as it takes.
        assert_eq!(spot, [128.0, 139.0]);
        // The fit check agrees that it fits.
        assert_eq!(
            usable.fit([240.0, 220.0, 10.0]).verdict,
            VolumeVerdict::Fits
        );
    }

    #[test]
    fn a_box_with_no_free_place_has_no_spot() {
        // Too wide for the plate.
        assert_eq!(p1s().spot_on_plate(300.0, 20.0), None);
        // Fits the plate, but every place reaches into a zone.
        let mut usable = plain(100.0, 100.0, 100.0, 0.0);
        usable.exclusion_zones = vec![zone("post", [45.0, 55.0], [45.0, 55.0])];
        assert_eq!(usable.spot_on_plate(60.0, 60.0), None);
        // A margin narrows the plate on both sides.
        assert_eq!(
            plain(100.0, 100.0, 100.0, 5.0).spot_on_plate(95.0, 10.0),
            None
        );
        assert_eq!(p1s().spot_on_plate(f64::NAN, 10.0), None);
    }

    #[test]
    fn of_two_equal_places_the_left_one_wins() {
        let mut usable = plain(100.0, 100.0, 100.0, 0.0);
        usable.exclusion_zones = vec![zone("post", [45.0, 55.0], [0.0, 100.0])];
        // The middle is taken; left and right of the post are as near.
        assert_eq!(usable.spot_on_plate(20.0, 20.0), Some([34.0, 50.0]));
    }

    fn zone(name: &str, x: [f64; 2], y: [f64; 2]) -> ExclusionZone {
        ExclusionZone {
            name: name.into(),
            x_min_mm: x[0],
            y_min_mm: y[0],
            x_max_mm: x[1],
            y_max_mm: y[1],
            cite: vec!["s".into()],
        }
    }

    const CUTTER: &str = "Filament cutter stopper";

    #[test]
    fn a_part_that_fits_has_no_excess() {
        let fit = p1s().fit([100.0, 80.0, 40.0]);
        assert_eq!(fit.limit_mm, [256.0, 256.0, 250.0]);
        assert_eq!(fit.excess_mm, [0.0, 0.0, 0.0]);
        assert!(fit.zones.is_empty());
        assert_eq!(fit.verdict, VolumeVerdict::Fits);
    }

    // AC-14: a part that grows past the P1's 256 mm limit is flagged, with
    // the excess in mm per axis.
    #[test]
    fn a_part_past_the_p1_limit_reports_the_excess_per_axis() {
        let fit = p1s().fit([268.5, 40.0, 251.25]);
        assert_eq!(fit.excess_mm, [12.5, 0.0, 1.25]);
        assert_eq!(fit.verdict, VolumeVerdict::TooBig);
        // A box too wide for the plate is not placed.
        assert!(fit.zones.is_empty());

        let fit = p1s().fit([40.0, 300.0, 10.0]);
        assert_eq!(fit.excess_mm, [0.0, 44.0, 0.0]);
    }

    #[test]
    fn the_problem_says_how_far_past_which_axis() {
        assert_eq!(p1s().fit([100.0, 80.0, 40.0]).problem(), None);
        assert_eq!(
            p1s().fit([268.5, 40.0, 251.25]).problem().unwrap(),
            "its box of 268.5 x 40 x 251.25 mm reaches past the usable 256 x 256 x 250 mm \
             by 12.5 mm along X and 1.25 mm along Z"
        );
        assert_eq!(
            p1s().fit([256.0, 256.0, 10.0]).problem().unwrap(),
            "its box of 256 x 256 x 10 mm fits the usable 256 x 256 x 250 mm, but finds no \
             place on the plate clear of the exclusion zone \"Filament cutter stopper\": the \
             part fits only if its outline clears it"
        );
        // An excess past the slack never reads as 0 mm.
        assert_eq!(
            p1s().fit([256.000002, 10.0, 1.0]).problem().unwrap(),
            "its box of 256 x 10 x 1 mm reaches past the usable 256 x 256 x 250 mm by less \
             than 0.001 mm along X"
        );
        assert!(
            p1s()
                .fit([f64::NAN, 1.0, 1.0])
                .problem()
                .unwrap()
                .contains("by an unknown length along X")
        );
    }

    #[test]
    fn the_printable_height_is_the_z_limit() {
        // Bambu Studio leaves room for Z hop: 250 mm, not the 256 mm the
        // tool head travels.
        assert_eq!(p1s().fit([10.0, 10.0, 250.0]).verdict, VolumeVerdict::Fits);
        let fit = p1s().fit([10.0, 10.0, 253.0]);
        assert_eq!(fit.excess_mm, [0.0, 0.0, 3.0]);
    }

    #[test]
    fn a_limit_holds_within_the_slack() {
        let usable = plain(256.0, 256.0, 250.0, 0.0);
        let fit = usable.fit([256.0 + SLACK_MM / 2.0, 256.0, 250.0]);
        assert_eq!(fit.excess_mm, [0.0, 0.0, 0.0]);
        let fit = usable.fit([256.001, 256.0, 250.0]);
        assert!(fit.excess_mm[0] > 0.0009 && fit.excess_mm[0] < 0.0011);
    }

    #[test]
    fn the_edge_margin_counts_on_both_sides() {
        let usable = plain(256.0, 220.0, 200.0, 3.0);
        assert_eq!(usable.limits_mm(), [250.0, 214.0, 200.0]);
        let fit = usable.fit([251.0, 214.0, 200.0]);
        assert_eq!(fit.excess_mm, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn a_size_that_is_not_a_length_never_fits() {
        let fit = p1s().fit([f64::NAN, -1.0, f64::INFINITY]);
        assert_eq!(fit.excess_mm, [f64::INFINITY; 3]);
        assert_eq!(fit.verdict, VolumeVerdict::TooBig);
    }

    #[test]
    fn a_box_that_clears_the_cutter_corner_fits() {
        // 256 deep: placed right of the 18 mm corner, 238 mm wide fits.
        assert_eq!(p1s().fit([238.0, 256.0, 10.0]).verdict, VolumeVerdict::Fits);
        // 256 wide: placed behind the 28 mm corner, 228 mm deep fits.
        assert_eq!(p1s().fit([256.0, 228.0, 10.0]).verdict, VolumeVerdict::Fits);
        // Touching the corner is not reaching into it.
        assert_eq!(
            p1s().fit([238.0 + SLACK_MM / 2.0, 256.0, 10.0]).verdict,
            VolumeVerdict::Fits
        );
    }

    #[test]
    fn a_box_with_no_place_clear_of_the_cutter_corner_names_it() {
        let fit = p1s().fit([256.0, 256.0, 10.0]);
        assert_eq!(fit.excess_mm, [0.0, 0.0, 0.0]);
        assert_eq!(fit.zones, vec![CUTTER.to_string()]);
        assert_eq!(fit.verdict, VolumeVerdict::Zones);

        // Too wide to pass the corner on the right and too deep to pass it
        // behind, also when turned.
        let fit = p1s().fit([240.0, 240.0, 10.0]);
        assert_eq!(fit.zones, vec![CUTTER.to_string()]);
        assert_eq!(fit.turn_deg, 0);
    }

    #[test]
    fn a_quarter_turn_about_z_may_clear_the_corner() {
        // 256 x 238 meets the corner wherever it goes; turned, 238 x 256
        // passes right of it.
        for size in [[256.0, 238.0, 10.0], [239.0, 229.0, 10.0]] {
            let fit = p1s().fit(size);
            assert_eq!(fit.verdict, VolumeVerdict::Fits, "{size:?}");
            assert_eq!((fit.turn_deg, fit.middle_only), (90, false));
            assert!(fit.zones.is_empty());
            assert_eq!(fit.problem(), None);
        }
        assert_eq!(
            p1s().fit([256.0, 238.0, 10.0]).note().unwrap(),
            "its box of 256 x 238 x 10 mm fits the usable 256 x 256 x 250 mm once turned a \
             quarter turn about Z"
        );
        // A box that fits as modeled is not turned, and needs no note.
        let fit = p1s().fit([238.0, 256.0, 10.0]);
        assert_eq!(fit.turn_deg, 0);
        assert_eq!(fit.note(), None);
    }

    #[test]
    fn on_a_plate_that_is_not_square_the_turn_counts_but_the_excess_is_as_modeled() {
        let mut usable = plain(300.0, 200.0, 250.0, 0.0);
        // 290 deep reaches past the 200 mm; turned, 290 wide fits.
        let fit = usable.fit([190.0, 290.0, 1.0]);
        assert_eq!(fit.verdict, VolumeVerdict::Fits);
        assert_eq!(fit.turn_deg, 90);
        assert_eq!(fit.excess_mm, [0.0, 90.0, 0.0]);

        usable.exclusion_zones = vec![zone("corner", [0.0, 20.0], [0.0, 20.0])];
        let fit = usable.fit([190.0, 290.0, 1.0]);
        assert_eq!(fit.verdict, VolumeVerdict::Zones);
        assert_eq!(fit.turn_deg, 90);
        assert_eq!(
            fit.problem().unwrap(),
            "its box of 190 x 290 x 1 mm, turned a quarter turn about Z, fits the usable \
             300 x 200 x 250 mm, but finds no place on the plate clear of the exclusion zone \
             \"corner\": the part fits only if its outline clears it"
        );

        // Too big either way: the excess as modeled.
        let fit = usable.fit([310.0, 290.0, 1.0]);
        assert_eq!(fit.verdict, VolumeVerdict::TooBig);
        assert_eq!(fit.turn_deg, 0);
        assert_eq!(fit.excess_mm, [10.0, 90.0, 0.0]);
    }

    /// A part whose box is all anyone knows of it, `x` by `y` mm.
    fn boxed(x: f64, y: f64) -> Outline {
        Outline::of_box([0.0, 0.0], [x, y])
    }

    /// How far a ring of `points` reaches in each whole degree.
    fn reach(points: &[[f64; 2]]) -> Vec<f64> {
        let along = |deg: f64| {
            let (sin, cos) = deg.to_radians().sin_cos();
            let points = points.iter().map(move |[x, y]| x * cos + y * sin);
            points.fold(f64::MIN, f64::max)
        };
        (0..360).map(|deg| along(f64::from(deg))).collect()
    }

    // ACW-281: 277 x 80.2 x 93.2 mm was refused on 256 x 256 x 250 mm, and
    // turned by 45 degrees it takes 252.6 mm each way.
    #[test]
    fn a_long_part_may_lie_on_the_slant() {
        let fit = p1s().fit_turned(&boxed(277.0, 80.2), 93.2);
        assert_eq!(fit.verdict, VolumeVerdict::Fits);
        assert_eq!((fit.turn_deg, fit.middle_only), (45, true));
        // The excess stays that of the box as given.
        assert_eq!(fit.excess_mm, [21.0, 0.0, 0.0]);
        assert_eq!(fit.problem(), None);
        assert_eq!(
            fit.note().unwrap(),
            "its box of 277 x 80.2 x 93.2 mm fits the usable 256 x 256 x 250 mm once turned \
             by 45 degrees about Z"
        );
        // A little more, and no turn helps: the box speaks for itself.
        let fit = p1s().fit_turned(&boxed(283.0, 80.2), 93.2);
        assert_eq!((fit.verdict, fit.turn_deg), (VolumeVerdict::TooBig, 0));
        assert_eq!(fit, p1s().fit([283.0, 80.2, 93.2]));
    }

    #[test]
    fn a_part_that_fits_straight_is_not_laid_on_the_slant() {
        for (x, y) in [(200.0, 80.0), (256.0, 238.0), (238.0, 256.0)] {
            let fit = p1s().fit_turned(&boxed(x, y), 10.0);
            assert_eq!(fit, p1s().fit([x, y, 10.0]));
            assert!(!fit.middle_only);
        }
        // No turn about Z makes a part lower.
        let tall = p1s().fit_turned(&boxed(277.0, 80.0), 251.0);
        assert_eq!((tall.verdict, tall.turn_deg), (VolumeVerdict::TooBig, 0));
        assert_eq!(tall.excess_mm, [21.0, 0.0, 1.0]);
    }

    #[test]
    fn the_part_itself_counts_where_it_was_measured() {
        // A rhombus: 340 mm long, 40 mm across, and thin at its ends.
        let bow = [[-170.0, 0.0], [0.0, -20.0], [170.0, 0.0], [0.0, 20.0]];
        let boxed = Outline::of_box([-170.0, -20.0], [170.0, 20.0]);
        let fit = p1s().fit_turned(&boxed, 10.0);
        assert_eq!(fit.verdict, VolumeVerdict::TooBig);
        let fit = p1s().fit_turned(&boxed.reaching(&reach(&bow)), 10.0);
        assert_eq!((fit.verdict, fit.turn_deg), (VolumeVerdict::Fits, 135));
    }

    #[test]
    fn a_slant_keeps_off_the_zones() {
        // A thin bar of 320 mm would reach the cutter's corner from the front
        // left to the back right. The other way round it is clear.
        let fit = p1s().fit_turned(&boxed(320.0, 10.0), 10.0);
        assert_eq!((fit.verdict, fit.turn_deg), (VolumeVerdict::Fits, 135));
        // On a plate without the corner, the smaller turn of the two wins.
        let open = plain(256.0, 256.0, 250.0, 0.0);
        assert_eq!(open.fit_turned(&boxed(320.0, 10.0), 10.0).turn_deg, 45);
        // With a zone in each corner neither way is clear.
        let mut closed = open;
        let corner = |x: [f64; 2], y: [f64; 2]| zone("corner", x, y);
        let (low, high) = ([0.0, 50.0], [206.0, 256.0]);
        closed.exclusion_zones = vec![
            corner(low, low),
            corner(high, low),
            corner(low, high),
            corner(high, high),
        ];
        let fit = closed.fit_turned(&boxed(320.0, 10.0), 10.0);
        assert_eq!(fit.verdict, VolumeVerdict::TooBig);
    }

    #[test]
    fn half_a_turn_more_may_clear_a_zone() {
        // A wide part that leaves one corner of its box free, which only
        // turned by 355 degrees lies over the cutter.
        let corners = [
            [239.0, 257.8],
            [274.1, 25.8],
            [195.1, 13.1],
            [8.8, 240.5],
            [56.9, 82.1],
            [196.3, 259.1],
        ];
        let about = |sign: f64| {
            let points = corners.map(|[x, y]| [sign * x, sign * y]);
            let ends = |end: fn(f64, f64) -> f64, from: f64| {
                [0, 1].map(|i| points.iter().map(|p| p[i]).fold(from, end))
            };
            let (low, high) = (ends(f64::min, f64::MAX), ends(f64::max, f64::MIN));
            let outline = Outline::of_box(low, high).reaching(&reach(&points));
            let fit = p1s().fit_turned(&outline, 10.0);
            (fit.verdict, fit.turn_deg)
        };
        assert_eq!(about(1.0), (VolumeVerdict::Fits, 355));
        assert_eq!(about(-1.0), (VolumeVerdict::Fits, 175));
    }

    #[test]
    fn a_round_part_as_wide_as_the_plate_clears_a_zone_in_the_corner() {
        let circle: Vec<[f64; 2]> = (0..360)
            .map(|deg| {
                let (sin, cos) = f64::from(deg).to_radians().sin_cos();
                [128.0 * cos, 128.0 * sin]
            })
            .collect();
        let disc = Outline::of_box([-128.0; 2], [128.0; 2]);
        // From its box alone nobody can tell.
        let fit = p1s().fit_turned(&disc, 10.0);
        assert_eq!(fit.verdict, VolumeVerdict::Zones);
        let fit = p1s().fit_turned(&disc.reaching(&reach(&circle)), 10.0);
        assert_eq!(fit.verdict, VolumeVerdict::Fits);
        assert_eq!((fit.turn_deg, fit.middle_only), (0, true));
        assert_eq!(fit.note(), None);
    }

    #[test]
    fn zones_in_two_corners_leave_room_between_them() {
        let mut usable = plain(256.0, 256.0, 250.0, 0.0);
        usable.exclusion_zones = vec![
            zone("front left", [0.0, 20.0], [0.0, 20.0]),
            zone("back right", [236.0, 256.0], [236.0, 256.0]),
        ];
        // 216 x 256 fits between them only from x = 20 to 236.
        assert_eq!(usable.fit([216.0, 256.0, 1.0]).verdict, VolumeVerdict::Fits);
        // 217 does not: it reaches into one corner or the other.
        let fit = usable.fit([217.0, 256.0, 1.0]);
        assert_eq!(
            fit.zones,
            vec!["front left".to_string(), "back right".to_string()]
        );
        // A small box finds a place anywhere in between.
        assert_eq!(usable.fit([50.0, 50.0, 1.0]).verdict, VolumeVerdict::Fits);
    }

    #[test]
    fn a_zone_in_the_margin_takes_nothing_the_margin_has_not() {
        let mut usable = plain(256.0, 256.0, 250.0, 10.0);
        usable.exclusion_zones = vec![zone("strip", [0.0, 256.0], [0.0, 10.0])];
        let fit = usable.fit([236.0, 236.0, 1.0]);
        assert_eq!(fit.verdict, VolumeVerdict::Fits);
    }

    // The review of PR 79: a zone edge inside the margin is no place to
    // start from.
    #[test]
    fn a_zone_in_the_margin_opens_no_place_in_the_margin() {
        let mut usable = plain(256.0, 256.0, 250.0, 10.0);
        usable.exclusion_zones = vec![
            zone("right strip", [221.0, 256.0], [0.0, 256.0]),
            zone("in the margin", [0.0, 5.0], [0.0, 256.0]),
        ];
        let fit = usable.fit([216.0, 216.0, 1.0]);
        assert_eq!(fit.verdict, VolumeVerdict::Zones);
        assert_eq!(fit.zones, vec!["right strip".to_string()]);
    }

    #[test]
    fn a_zone_that_takes_no_place_is_not_named() {
        let mut usable = plain(256.0, 256.0, 250.0, 10.0);
        usable.exclusion_zones = vec![
            zone("left strip", [10.0, 20.0], [0.0, 256.0]),
            zone("right strip", [226.0, 246.0], [0.0, 256.0]),
            zone("front margin", [0.0, 256.0], [0.0, 10.0]),
        ];
        // 216 wide finds no place between the strips, also turned. The
        // front strip lies in the margin, which the box keeps clear of
        // anyway.
        let fit = usable.fit([216.0, 216.0, 1.0]);
        assert_eq!(
            fit.zones,
            vec!["left strip".to_string(), "right strip".to_string()]
        );
    }

    #[test]
    fn zones_that_share_a_name_are_named_once() {
        // An imported printer names each of its zones after its slicer.
        let mut usable = plain(256.0, 256.0, 250.0, 0.0);
        let name = "Kept free in OrcaSlicer";
        usable.exclusion_zones = vec![
            zone(name, [0.0, 20.0], [0.0, 20.0]),
            zone(name, [236.0, 256.0], [236.0, 256.0]),
        ];
        let fit = usable.fit([217.0, 256.0, 1.0]);
        assert_eq!(fit.verdict, VolumeVerdict::Zones);
        assert_eq!(fit.zones, vec![name.to_string()]);
        assert!(
            fit.problem()
                .unwrap()
                .contains("exclusion zone \"Kept free in OrcaSlicer\":")
        );
    }
}
