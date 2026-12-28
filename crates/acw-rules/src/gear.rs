//! Spur gears and gear pairs (F-410): from a pitch and tooth counts to the
//! outline of the teeth, the centre distance of two gears and the slot their
//! motor needs.
//!
//! The call names the pitch, the teeth, the width and the shaft. The rules
//! give the numbers (AD-04):
//!
//! | For | Numbers |
//! | --- | --- |
//! | a gear | its diameters and the outline of its teeth, and the bore for its shaft |
//! | a pair | the backlash, the centre distance that gives it, the contact ratio, and how far to turn the second gear so the teeth stand in each other's gaps |
//! | a motor mount | the shortest and the longest centre distance its slots must reach |
//!
//! **The teeth** are standard full-depth involute teeth: the addendum is one
//! module, the dedendum 1.25 modules, and the root is rounded with the tip
//! radius of the cutting rack, 0.38 modules (KHK Stock Gears, "Gear
//! Technical Reference", Tables 3.1 and 4.1). The outline is the one that
//! rack cuts as the gear rolls along it. So a gear with few teeth gets the
//! undercut a real one has, and the root never runs into the tip of the gear
//! it meshes with. The kernel gets the outline as lines and arcs, each
//! within [`ARC_WITHIN_MM`] of the exact curve, as it gets letters
//! ([`crate::lettering`]).
//!
//! **The backlash** is made by the centre distance. The teeth keep their
//! full thickness, unless the gear asks for thinner ones: SDP/SI's guide to
//! plastic gears moves the centres apart for the same reason, and with
//! involute teeth the ratio stays exact at any distance.
//!
//! These are agent choices from published practice, made before the first
//! printed pair (ACW-97, AC-21); the owner can change them. Sources:
//!
//! - KHK Stock Gears, "Gear Technical Reference", sections 3.3, 3.5, 4.1
//!   and 6 (<https://khkgears.us/media/izojpong/gear_guide1.pdf>, read
//!   2026-12-27).
//! - SDP/SI, "Elements of Metric Gear Technology", section 14, on backlash
//!   (<https://www.sdp-si.com/resources/elements-of-metric-gear-technology/page7.php>,
//!   read 2026-12-27), and "Design of plastic gears"
//!   (<https://sdp-si.com/Plastic/design-of-plastic-gears.php>, read
//!   2026-12-27).

use std::f64::consts::PI;

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::fit::{FitClass, FitTable};
use crate::hole::{FitValue, SEAT_INTERFERENCE_MM};
use crate::lettering::{Curve, Outline, P};

/// One inch, which a diametral pitch counts its teeth over.
pub const INCH_MM: f64 = 25.4;

/// The pressure angle of a gear that names none, in degrees: the standard
/// one, and that of RC car gears.
pub const PRESSURE_ANGLE_DEG: f64 = 20.0;

/// The pressure angles a gear takes, in degrees: from the old standard to
/// the steepest of the common ones.
pub const PRESSURE_ANGLES_DEG: (f64, f64) = (14.5, 25.0);

/// The fewest teeth a gear takes: igus asks for at least eight on a printed
/// gear ("3 things you need to get right when 3D printing gears",
/// <https://toolbox.igus.com/?p=12528>, read 2026-12-27).
pub const MIN_TEETH: u32 = 8;

/// The most teeth a gear takes. A tooth is about ten faces, so a gear with
/// more would keep the kernel busy; the spur gears of RC cars end at about
/// 130.
pub const MAX_TEETH: u32 = 200;

/// The modules a gear takes, in mm: from about 127 pitch to a tooth 15 mm
/// thick.
pub const MODULES_MM: (f64, f64) = (0.2, 10.0);

/// A tooth's height over the pitch circle, in modules (KHK, Table 4.1).
pub const ADDENDUM: f64 = 1.0;

/// Its depth under the pitch circle, in modules (KHK, Table 4.1).
pub const DEDENDUM: f64 = 1.25;

/// The radius at the tip of the rack that cuts the teeth, in modules (KHK,
/// Table 3.1, tooth profile of ISO 53). Where a steep pressure angle leaves
/// the rack's tip too narrow for it, the tip is one full round.
pub const ROOT_ROUND: f64 = 0.38;

/// How far the outline's lines and arcs may lie from the exact curve, in
/// mm: far below what a printer, or a gear cutter, can hold.
pub const ARC_WITHIN_MM: f64 = 0.001;

/// The backlash a printed gear brings to its pair, at least, in mm: Sovol
/// moves each printed gear's flanks in by 0.1 to 0.2 mm ("3D Printing Gears
/// That Actually Work",
/// <https://www.sovol3d.com/blogs/news/3d-printing-gears-that-actually-work-backlash-orientation-and-material-tips>,
/// read 2026-12-27).
pub const PRINTED_BACKLASH_MM: f64 = 0.1;

/// The share of the fit table's sliding clearance a printed gear brings to
/// its pair. That clearance lets one printed part slide in another, so each
/// of the two answers for half of it.
pub const SLIDING_SHARE: f64 = 0.5;

/// The least backlash of cut stock gears by their diametral pitch, in
/// inches: from this pitch on, this much. (Engineers Edge, "Gear Backlash",
/// recommended backlash, <https://ns1.engineersedge.com/gears/gear_backlash.htm>,
/// read 2026-12-27).
const STOCK_BACKLASH_IN: [(f64, f64); 9] = [
    (33.0, 0.0025),
    (14.0, 0.003),
    (10.0, 0.004),
    (8.0, 0.005),
    (7.0, 0.006),
    (6.0, 0.007),
    (5.0, 0.008),
    (4.0, 0.010),
    (0.0, 0.013),
];

/// The least contact ratio of a pair that runs evenly. Below 1, a pair of
/// teeth lets go before the next one takes over ("contact ratios should be
/// greater than 1.2, because contact between gears must not be lost", Gear
/// Solutions, <https://gearsolutions.com/?p=25086>, read 2026-12-27).
pub const MIN_CONTACT_RATIO: f64 = 1.2;

/// How much backlash the longest end of a motor's slot leaves the largest
/// pinion, as a multiple of the pair's own: room to set the mesh by feel.
pub const SLOT_BACKLASH: f64 = 2.0;

/// The titles of the sources, for the user who asks (F-208).
pub const SOURCES: [&str; 4] = [
    "Gear Technical Reference (KHK Stock Gears)",
    "Elements of Metric Gear Technology, on backlash (SDP/SI)",
    "Gear Backlash (Engineers Edge)",
    "3D Printing Gears That Actually Work (Sovol)",
];

/// What the tooth form of a gear rests on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GearSpec {
    pub teeth: u32,
    pub module_mm: f64,
    /// The pressure angle.
    pub pressure_deg: f64,
    /// How much thinner than half the pitch its teeth are at the pitch
    /// circle; 0 for full teeth.
    pub thinned_mm: f64,
}

/// The numbers of a gear.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GearSize {
    pub teeth: u32,
    pub module_mm: f64,
    pub pressure_deg: f64,
    /// The pitch circle: teeth times module.
    pub pitch_d_mm: f64,
    /// Across the tips of the teeth.
    pub tip_d_mm: f64,
    /// Across the bottoms of the gaps.
    pub root_d_mm: f64,
    /// How thick a tooth is at the pitch circle.
    pub tooth_mm: f64,
    /// Whether the rack cuts into the foot of the teeth, as it does on a
    /// gear with fewer than [`least_teeth`].
    pub undercut: bool,
}

/// The bore of a gear for its shaft.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoreSize {
    /// The shaft, as the call gives it, and across its flat.
    pub shaft_mm: f64,
    pub across_mm: Option<f64>,
    pub fit: FitClass,
    pub diameter_mm: f64,
    /// For a shaft with a flat: from the bore's flat to the wall across
    /// from it.
    pub across_flat_mm: Option<f64>,
    /// The values of the fit table the numbers use.
    pub uses: Vec<FitValue>,
}

/// Two gears that mesh.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PairSize {
    /// Half the sum of the pitch diameters: the distance without any
    /// backlash, for full teeth.
    pub nominal_mm: f64,
    /// The distance to set.
    pub centre_mm: f64,
    /// The play between the teeth at that distance, along the pitch circle.
    pub backlash_mm: f64,
    /// How many pairs of teeth touch, on average.
    pub contact_ratio: f64,
}

/// The centre distances the slots of a motor mount must reach.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SlotSize {
    /// The smallest pinion, pushed in until its teeth have no play.
    pub shortest_mm: f64,
    /// The largest pinion, with [`SLOT_BACKLASH`] times the backlash.
    pub longest_mm: f64,
}

/// The module of a gear with `pitch` teeth on each inch of its pitch
/// diameter.
pub fn module_of(pitch: f64) -> f64 {
    INCH_MM / pitch
}

/// The fewest teeth a rack cuts without undercut, not rounded: 17.1 at 20
/// degrees (KHK, section 3.5: `2 / sin²α`).
pub fn least_teeth(pressure_deg: f64) -> f64 {
    2.0 * ADDENDUM / pressure_deg.to_radians().sin().powi(2)
}

impl GearSpec {
    /// A gear with full teeth at the standard pressure angle.
    pub fn new(teeth: u32, module_mm: f64) -> Self {
        Self {
            teeth,
            module_mm,
            pressure_deg: PRESSURE_ANGLE_DEG,
            thinned_mm: 0.0,
        }
    }

    /// The same gear with another number of teeth.
    pub fn with_teeth(self, teeth: u32) -> Self {
        Self { teeth, ..self }
    }

    /// Its numbers, or why it cannot be made.
    pub fn size(&self) -> Result<GearSize, Error> {
        let form = Form::of(self)?;
        Ok(GearSize {
            teeth: self.teeth,
            module_mm: self.module_mm,
            pressure_deg: self.pressure_deg,
            pitch_d_mm: 2.0 * form.pitch,
            tip_d_mm: 2.0 * form.tip,
            root_d_mm: 2.0 * form.root,
            tooth_mm: PI * self.module_mm / 2.0 - self.thinned_mm,
            undercut: f64::from(self.teeth) < least_teeth(self.pressure_deg),
        })
    }

    /// How thin its teeth are where they are thinnest, at their tips, in mm:
    /// what the nozzle has to draw.
    pub fn tip_mm(&self) -> Result<f64, Error> {
        let form = Form::of(self)?;
        let half = PI / form.teeth - form.flank_angle(form.tip_roll());
        Ok(step(2.0 * half * form.tip))
    }

    /// Its outline, counter-clockwise round its axis at `[0, 0]`. The first
    /// tooth stands on the first axis.
    pub fn outline(&self) -> Result<Outline, Error> {
        Ok(Form::of(self)?.outline())
    }
}

/// The involute function: how far an involute has turned where its pressure
/// angle is `angle`.
fn inv(angle: f64) -> f64 {
    angle.tan() - angle
}

/// The form of a gear's teeth. Radii are in mm and angles in radians. The
/// angles of a gap's side count from the middle of the gap.
struct Form {
    teeth: f64,
    /// The pressure angle at the pitch circle.
    pressure: f64,
    pitch: f64,
    base: f64,
    tip: f64,
    root: f64,
    /// Half the gap at the pitch circle, along it.
    half_gap: f64,
    /// The middle of the round at the tip of the rack's tooth: across from
    /// the tooth's middle, and down from the pitch line.
    round: P,
    round_r: f64,
    /// How far the rack has rolled where the root's curve meets the flank.
    joint: f64,
    /// Where the flank starts: the roll of its involute, `tan` of the
    /// pressure angle there.
    flank: f64,
}

impl Form {
    fn of(spec: &GearSpec) -> Result<Self, Error> {
        let refused = |field, message: String| Err(Error::Gear { field, message });
        let GearSpec {
            teeth,
            module_mm: m,
            pressure_deg,
            thinned_mm,
        } = *spec;
        if !(MIN_TEETH..=MAX_TEETH).contains(&teeth) {
            return refused(
                "teeth",
                format!("a gear takes {MIN_TEETH} to {MAX_TEETH} teeth, not {teeth}"),
            );
        }
        let (least, most) = MODULES_MM;
        if !(least..=most).contains(&m) {
            return refused(
                "module",
                format!(
                    "a gear's module lies from {least} to {most} mm ({:.0} to {:.1} pitch), not {m} mm",
                    INCH_MM / least,
                    INCH_MM / most
                ),
            );
        }
        let (least, most) = PRESSURE_ANGLES_DEG;
        if !(least..=most).contains(&pressure_deg) {
            return refused(
                "pressure_angle",
                format!(
                    "a gear's pressure angle lies from {least} to {most} degrees, not {pressure_deg}"
                ),
            );
        }
        // Half the thickness of a full tooth, more than any backlash.
        let most = PI * m / 4.0;
        if !(0.0..=most).contains(&thinned_mm) {
            return refused(
                "backlash",
                format!(
                    "the teeth of this gear can be 0 to {most:.3} mm thinner, not {thinned_mm} mm"
                ),
            );
        }
        let pressure = pressure_deg.to_radians();
        let teeth = f64::from(teeth);
        let pitch = m * teeth / 2.0;
        let deep = DEDENDUM * m;
        let half_gap = PI * m / 4.0 + thinned_mm / 2.0;
        // The largest round that still fits the tip of the rack's tooth.
        let widest = (half_gap - deep * pressure.tan()) / (1.0 / pressure.cos() - pressure.tan());
        let round_r = (ROOT_ROUND * m).min(widest);
        let down = deep - round_r;
        let across = (half_gap - down * pressure.tan() - round_r / pressure.cos()).max(0.0);
        let mut form = Self {
            teeth,
            pressure,
            pitch,
            base: pitch * pressure.cos(),
            tip: pitch + ADDENDUM * m,
            root: pitch - deep,
            half_gap,
            round: [across, down],
            round_r,
            joint: down / pressure.tan() - across,
            flank: 0.0,
        };
        // Where the straight side of the rack's tooth ends, it stops cutting
        // the flank; further along the line of action than this, it cuts
        // into it instead.
        let end = (down + round_r * pressure.sin()) / pressure.sin();
        let start = (pitch * pressure.sin() - end) / form.base;
        if start >= 0.0 {
            form.flank = start;
        } else {
            form.undercut();
        }
        if form.flank_angle(form.tip_roll()) >= PI / teeth {
            return refused(
                "teeth",
                "the teeth of this gear would end in a point below their tip; give it more teeth \
                 or less backlash"
                    .into(),
            );
        }
        Ok(form)
    }

    /// The roll of the flank at the tip.
    fn tip_roll(&self) -> f64 {
        ((self.tip / self.base).powi(2) - 1.0).sqrt()
    }

    /// How far a gap's side stands from the gap's middle where the flank has
    /// rolled `roll`.
    fn flank_angle(&self, roll: f64) -> f64 {
        self.half_gap / self.pitch - inv(self.pressure) + roll - roll.atan()
    }

    /// A point of the flank, as its radius and its angle.
    fn flank_at(&self, roll: f64) -> (f64, f64) {
        (
            self.base * (1.0 + roll * roll).sqrt(),
            self.flank_angle(roll),
        )
    }

    /// The point of the root's curve the rack cuts when it has rolled
    /// `rolled` along the pitch circle: the round at its tip touches the
    /// gear on the line from the pitch point through the round's middle.
    fn root_at(&self, rolled: f64) -> (f64, f64) {
        let [across, down] = self.round;
        let (x, y) = (rolled + across, -down);
        let far = x.hypot(y);
        let out = (far + self.round_r) / far;
        let (x, y) = (x * out, self.pitch + y * out);
        (x.hypot(y), x.atan2(y) - rolled / self.pitch)
    }

    /// A gear with few teeth: the root's curve cuts the foot of the flank
    /// away and meets it higher up.
    fn undercut(&mut self) {
        // Where the root's curve reaches the base circle, it lies inside
        // the tooth; where the rack's round ends, outside it.
        let over = |form: &Self, rolled: f64| {
            let (radius, angle) = form.root_at(rolled);
            let roll = ((radius / form.base).powi(2) - 1.0).max(0.0).sqrt();
            (radius >= form.base, angle - form.flank_angle(roll), roll)
        };
        let (mut low, mut high) = (-self.round[0], self.joint);
        for _ in 0..HALVINGS {
            let middle = f64::midpoint(low, high);
            let (reached, inside, _) = over(self, middle);
            if !reached || inside > 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        self.joint = high;
        self.flank = over(self, high).2;
    }

    /// The gap's side from the bottom of the gap to the tip of the tooth, as
    /// arcs: each arc's middle and end, as radius and angle.
    fn side(&self) -> Vec<[(f64, f64); 2]> {
        let mut arcs = arcs(|t| self.root_at(t), -self.round[0], self.joint);
        arcs.extend(crate::gear::arcs(
            |t| self.flank_at(t),
            self.flank,
            self.tip_roll(),
        ));
        arcs
    }

    fn outline(&self) -> Outline {
        let side = self.side();
        let bottom = (self.root, self.round[0] / self.pitch);
        let half = PI / self.teeth;
        // Up the tooth's first side, over its tip, down its second side and
        // along the bottom of the next gap.
        let mut from = None;
        let mut curves = Vec::new();
        for tooth in 0..self.teeth as u32 {
            let middle = 2.0 * half * f64::from(tooth);
            let first = |(r, a): (f64, f64)| at(r, middle - half + a);
            let second = |(r, a): (f64, f64)| at(r, middle + half - a);
            from.get_or_insert_with(|| first(bottom));
            curves.extend(side.iter().map(|&[m, e]| Curve::Arc(first(m), first(e))));
            let tip = self.flank_at(self.tip_roll());
            curves.push(Curve::Arc(at(self.tip, middle), second(tip)));
            let starts = std::iter::once(bottom).chain(side.iter().map(|&[_, end]| end));
            let down: Vec<Curve> = side
                .iter()
                .zip(starts)
                .map(|(&[m, _], start)| Curve::Arc(second(m), second(start)))
                .collect();
            curves.extend(down.into_iter().rev());
            // The gap's bottom is no arc where the two rounds meet.
            if self.round[0] > ARC_WITHIN_MM {
                let next = middle + 2.0 * half;
                curves.push(Curve::Arc(
                    at(self.root, middle + half),
                    at(bottom.0, next - half + bottom.1),
                ));
            }
        }
        Outline {
            from: from.unwrap_or_default(),
            curves,
        }
    }

    /// How far along the line of action, from where it touches the base
    /// circle, the flank starts and ends.
    fn action(&self) -> (f64, f64) {
        (self.base * self.flank, self.base * self.tip_roll())
    }
}

/// How often an interval is halved on the way to a number: enough for every
/// digit of an `f64`.
const HALVINGS: usize = 60;

/// The most arcs one curve of a tooth takes.
const MOST_ARCS: usize = 16;

/// The point at `radius` and `angle` round `[0, 0]`.
fn at(radius: f64, angle: f64) -> P {
    [radius * angle.cos(), radius * angle.sin()]
}

/// The curve `along` from `from` to `to` as the fewest arcs, evenly spaced,
/// that stay within [`ARC_WITHIN_MM`] of it: each arc's middle and end, as
/// the curve gives them.
fn arcs(along: impl Fn(f64) -> (f64, f64), from: f64, to: f64) -> Vec<[(f64, f64); 2]> {
    const LOOKED_AT: usize = 8;
    let step = |n: usize, i: f64| from + (to - from) * i / n as f64;
    let fits = |n: usize| {
        (0..n).all(|i| {
            let i = i as f64;
            let point = |part: f64| {
                let (r, a) = along(step(n, i + part));
                at(r, a)
            };
            let arc = Circle::through(point(0.0), point(0.5), point(1.0));
            (1..LOOKED_AT).all(|k| arc.off(point(k as f64 / LOOKED_AT as f64)) <= ARC_WITHIN_MM)
        })
    };
    let n = (1..MOST_ARCS).find(|&n| fits(n)).unwrap_or(MOST_ARCS);
    (0..n)
        .map(|i| {
            let i = i as f64;
            [along(step(n, i + 0.5)), along(step(n, i + 1.0))]
        })
        .collect()
}

/// The circle through three points, or the line through the first two where
/// they lie in line.
enum Circle {
    Round { centre: P, radius: f64 },
    Line { from: P, unit: P },
}

impl Circle {
    fn through(a: P, b: P, c: P) -> Self {
        let (b, c) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
        let cross = b[0] * c[1] - b[1] * c[0];
        let (bb, cc) = (b[0] * b[0] + b[1] * b[1], c[0] * c[0] + c[1] * c[1]);
        if cross.abs() <= 1e-12 * bb.max(cc) {
            let far = cc.sqrt();
            return Self::Line {
                from: a,
                unit: [c[0] / far, c[1] / far],
            };
        }
        let x = (c[1] * bb - b[1] * cc) / (2.0 * cross);
        let y = (b[0] * cc - c[0] * bb) / (2.0 * cross);
        Self::Round {
            centre: [a[0] + x, a[1] + y],
            radius: x.hypot(y),
        }
    }

    /// How far `p` lies from it.
    fn off(&self, p: P) -> f64 {
        match self {
            Self::Round { centre, radius } => {
                ((p[0] - centre[0]).hypot(p[1] - centre[1]) - radius).abs()
            }
            Self::Line { from, unit } => {
                ((p[0] - from[0]) * unit[1] - (p[1] - from[1]) * unit[0]).abs()
            }
        }
    }
}

/// Whether a shaft `shaft_mm` wide can have a flat `across_mm` from its far
/// side: past its middle and inside it.
pub fn flat_fits(shaft_mm: f64, across_mm: Option<f64>) -> Result<(), Error> {
    match across_mm {
        Some(across) if !(across > shaft_mm / 2.0 && across < shaft_mm) => Err(Error::Gear {
            field: "across_flat",
            message: format!(
                "a flat is measured across the shaft, so for a shaft of {shaft_mm} mm it lies \
                 between {} and {shaft_mm} mm, not at {across} mm",
                shaft_mm / 2.0
            ),
        }),
        _ => Ok(()),
    }
}

/// The bore of a printed gear for a metal shaft `shaft_mm` wide, and for one
/// with a flat, `across_mm` from the flat to the far side of the shaft.
///
/// A printed hole comes out smaller than it is drawn, so every bore grows by
/// the fit table's hole shrink at its size, as the holes for a bought part's
/// inserts and bearings do ([`crate::hole`]). On top of that:
///
/// | Fit | Room round the shaft, per side |
/// | --- | --- |
/// | `press` | 0.05 mm less than the shaft, the interference of a bearing's seat |
/// | `sliding` | none, so it goes on with a push and runs true |
/// | `loose` | the table's loose clearance less its sliding one |
pub fn bore(
    shaft_mm: f64,
    across_mm: Option<f64>,
    fit: FitClass,
    table: &FitTable,
) -> Result<BoreSize, Error> {
    flat_fits(shaft_mm, across_mm)?;
    let (room, uses) = match fit {
        FitClass::Press => (-SEAT_INTERFERENCE_MM, vec![FitValue::HoleShrink]),
        FitClass::Sliding => (0.0, vec![FitValue::HoleShrink]),
        FitClass::Loose => (
            table.loose_mm - table.sliding_mm,
            vec![FitValue::HoleShrink, FitValue::Loose, FitValue::Sliding],
        ),
    };
    let grown = 2.0 * (table.hole_shrink_at_mm(shaft_mm) + room);
    Ok(BoreSize {
        shaft_mm,
        across_mm,
        fit,
        diameter_mm: step(shaft_mm + grown),
        across_flat_mm: across_mm.map(|across| step(across + grown)),
        uses,
    })
}

/// The backlash a pair of gears of `module_mm` gets when the call gives
/// none, in mm. `printed` holds the sliding clearance of the fit table of
/// each of the two that is printed.
///
/// Each printed gear brings [`SLIDING_SHARE`] of that clearance, at least
/// [`PRINTED_BACKLASH_MM`]. The pair never gets less than cut gears of the
/// pitch.
pub fn backlash(module_mm: f64, printed: &[f64]) -> f64 {
    let pitch = INCH_MM / module_mm;
    let stock = STOCK_BACKLASH_IN
        .iter()
        .find(|(from, _)| pitch >= *from)
        .map_or(0.0, |(_, inches)| inches * INCH_MM);
    let printed: f64 = printed
        .iter()
        .map(|sliding| (SLIDING_SHARE * sliding).max(PRINTED_BACKLASH_MM))
        .sum();
    step(printed.max(stock))
}

/// Whether two gears can mesh at all, or why not: their teeth must have the
/// same pitch and the same pressure angle.
pub fn fits(a: &GearSpec, b: &GearSpec) -> Result<(), Error> {
    const SAME_MM: f64 = 1e-6;
    if (a.module_mm - b.module_mm).abs() > SAME_MM {
        return Err(Error::Gear {
            field: "second",
            message: format!(
                "gears mesh only with the same pitch: one is {}, the other {}",
                pitch_name(a.module_mm),
                pitch_name(b.module_mm)
            ),
        });
    }
    if (a.pressure_deg - b.pressure_deg).abs() > SAME_MM {
        return Err(Error::Gear {
            field: "second",
            message: format!(
                "gears mesh only with the same pressure angle: one has {} degrees, the other {}",
                a.pressure_deg, b.pressure_deg
            ),
        });
    }
    Ok(())
}

/// What a gear's pitch is called: `module 0.5` or, where the module is that
/// of a whole diametral pitch, `48 pitch`.
pub fn pitch_name(module_mm: f64) -> String {
    let pitch = INCH_MM / module_mm;
    // A module of one decimal, such as 1 mm, is not 25.4 pitch by name.
    if (pitch - pitch.round()).abs() < 1e-3 {
        format!("{} pitch", pitch.round())
    } else {
        format!("module {}", step(module_mm))
    }
}

/// Two gears `backlash_mm` apart along the pitch circle.
///
/// Without backlash, full teeth touch at half the sum of the pitch
/// diameters, `a₀ = m (z₁ + z₂) / 2` (KHK, Table 4.1). Further apart, the
/// teeth meet at a steeper working pressure angle `α_w`, with `a cos α_w =
/// a₀ cos α`, and the play along the working pitch circles is
///
/// `j = 2 a / (z₁ + z₂) · ((Δs₁ + Δs₂) / m + (z₁ + z₂) (inv α_w − inv α))`
///
/// where `Δs` is how much thinner than full a gear's teeth are. This is the
/// tooth thickness at any radius (KHK, section 6) written for both gears.
/// The pair stands where `j` is the backlash, but never closer than `a₀`, so
/// thinned teeth can leave more play than asked for.
pub fn pair(a: &GearSpec, b: &GearSpec, backlash_mm: f64) -> Result<PairSize, Error> {
    fits(a, b)?;
    let (one, other) = (Form::of(a)?, Form::of(b)?);
    let nominal = one.pitch + other.pitch;
    let teeth = one.teeth + other.teeth;
    let thinned = (a.thinned_mm + b.thinned_mm) / a.module_mm;
    let working = |centre: f64| (nominal * one.pressure.cos() / centre).acos();
    let play = |centre: f64| {
        2.0 * centre / teeth * (thinned + teeth * (inv(working(centre)) - inv(one.pressure)))
    };
    // Apart by a tooth's height, no two gears touch any more.
    let apart = nominal + 2.0 * ADDENDUM * a.module_mm;
    if !(backlash_mm >= 0.0 && backlash_mm < play(apart)) {
        return Err(Error::Gear {
            field: "backlash",
            message: format!(
                "gears of {} hold no backlash of {backlash_mm} mm: their teeth would no longer \
                 reach each other",
                pitch_name(a.module_mm)
            ),
        });
    }
    let (mut low, mut high) = (nominal, apart);
    for _ in 0..HALVINGS {
        let middle = f64::midpoint(low, high);
        if play(middle) < backlash_mm {
            low = middle;
        } else {
            high = middle;
        }
    }
    let centre = if play(nominal) >= backlash_mm {
        nominal
    } else {
        high
    };
    Ok(PairSize {
        nominal_mm: to_nm(nominal),
        centre_mm: to_nm(centre),
        backlash_mm: to_nm(play(centre)),
        contact_ratio: step(contact_ratio(&one, &other, a.module_mm, centre)),
    })
}

/// How many pairs of teeth touch at once, on average, when the two stand
/// `centre` apart.
///
/// Teeth touch along the line of action. Each gear's flank reaches from its
/// foot to its tip, so they touch where both do (KHK, section 3.3).
fn contact_ratio(one: &Form, other: &Form, module_mm: f64, centre: f64) -> f64 {
    let nominal = one.pitch + other.pitch;
    let working = (nominal * one.pressure.cos() / centre).acos();
    // How long the line is between the two base circles.
    let line = centre * working.sin();
    let (start, end) = one.action();
    let (other_start, other_end) = other.action();
    let touching = end.min(line - other_start) - start.max(line - other_end);
    let base_pitch = PI * module_mm * one.pressure.cos();
    (touching / base_pitch).max(0.0)
}

/// How far apart the axes of the two may stand, in mm: from where full teeth
/// touch without play to where so few touch at once that the pair no longer
/// runs evenly ([`MIN_CONTACT_RATIO`]). A pair that never does, such as two
/// gears with few teeth, has only the one distance.
pub fn reach(a: &GearSpec, b: &GearSpec) -> Result<[f64; 2], Error> {
    fits(a, b)?;
    let (one, other) = (Form::of(a)?, Form::of(b)?);
    let nominal = one.pitch + other.pitch;
    let even = |centre| contact_ratio(&one, &other, a.module_mm, centre) >= MIN_CONTACT_RATIO;
    let (mut low, mut high) = (nominal, nominal + 2.0 * ADDENDUM * a.module_mm);
    if even(nominal) {
        for _ in 0..HALVINGS {
            let middle = f64::midpoint(low, high);
            if even(middle) {
                low = middle;
            } else {
                high = middle;
            }
        }
    }
    Ok([to_nm(nominal), to_nm(low)])
}

/// The slot a motor mount needs, so that a pinion like `pinion` with any
/// number of teeth from `from` to `to` meshes with `gear`.
pub fn slot(
    pinion: &GearSpec,
    (from, to): (u32, u32),
    gear: &GearSpec,
    backlash_mm: f64,
) -> Result<SlotSize, Error> {
    if from > to {
        return Err(Error::Gear {
            field: "pinion_teeth",
            message: format!("the smallest pinion has {from} teeth, more than the largest, {to}"),
        });
    }
    let shortest = pair(&pinion.with_teeth(from), gear, 0.0)?;
    let longest = pair(&pinion.with_teeth(to), gear, SLOT_BACKLASH * backlash_mm)?;
    Ok(SlotSize {
        shortest_mm: shortest.centre_mm,
        longest_mm: longest.centre_mm,
    })
}

/// How far to turn the second gear, in degrees, so that its teeth stand in
/// the gaps of the first: at least 0 and less than one of its teeth.
///
/// `toward_deg` is the direction from the first gear to the second. A gear
/// stands with a tooth on its first axis; the first one, with `teeth`, is
/// turned by `turn_deg`, and the second has `other` teeth. Where the first
/// gear has a tooth between the two axes, the second needs a gap there, and
/// as the first turns on, the second turns back by the ratio of the teeth.
pub fn interlock_deg(teeth: u32, turn_deg: f64, other: u32, toward_deg: f64) -> f64 {
    let (teeth, other) = (f64::from(teeth), f64::from(other));
    let past = turn_deg - toward_deg;
    let tooth = 360.0 / other;
    let turn = (toward_deg + 180.0 + tooth / 2.0 - past * teeth / other).rem_euclid(tooth);
    // A turn by a whole tooth is none.
    let turn = to_nm(turn);
    if turn >= to_nm(tooth) { 0.0 } else { turn }
}

/// `mm` kept to the micrometre, as hole sizes are.
fn step(mm: f64) -> f64 {
    (mm * 1e3).round() / 1e3
}

/// `mm` kept to the nanometre, as sketch points are: a centre distance is
/// held to 0.001 mm (F-410).
fn to_nm(mm: f64) -> f64 {
    (mm * 1e6).round() / 1e6
}

#[cfg(test)]
mod tests;
