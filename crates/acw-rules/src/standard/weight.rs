//! What a standard part weighs (F-406): the sum of a car needs its screws and
//! bearings too, and nobody weighs them one by one.
//!
//! A screw, a nut, a heat insert and a shaft weigh their volume times the
//! density of what they are sold in ([`Weights`]). The volume is worked out
//! here from the nominal sizes, as the geometry worker draws them, but for the
//! thread: it is drawn as a plain cylinder at its largest diameter and counts
//! here at its pitch diameter, where the ridges fill the grooves (ISO 724).
//!
//! A bearing weighs what its maker says. One nobody published a mass of
//! weighs the share of a solid ring that the others do.

use std::collections::BTreeMap;
use std::f64::consts::PI;

use serde::Deserialize;

use super::{Bearing, Head, NutStyle, StandardParts, Thread};
use crate::error::Error;
use crate::source::Source;

/// Grams per cubic millimetre in one gram per cubic centimetre.
const G_PER_MM3: f64 = 1e-3;

/// How far the weight of a standard part may be off, to each side, in %: a
/// real socket is a little deeper than the least one, a real edge is broken,
/// and a plain steel screw is 0.6 % lighter than a stainless one.
pub const ACCURACY_PCT: f64 = 10.0;

/// The radius of the flat on a button head's dome, as a share of the hexagon's
/// width across flats: `BUTTON_FLAT` of `workers/acw_geometry/standard.py`.
const BUTTON_FLAT: f64 = 0.75;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Weights {
    pub schema_version: u32,
    pub steel: Dense,
    pub brass: Dense,
    pub bearings: Bearings,
    pub sources: BTreeMap<String, Source>,
}

/// What a material weighs.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Dense {
    pub density_g_cm3: f64,
    pub cite: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Bearings {
    pub ring_share: f64,
    pub mass_g: BTreeMap<String, f64>,
    pub cite: Vec<String>,
}

impl Dense {
    fn weighs(&self, volume_mm3: f64) -> f64 {
        volume_mm3 * self.density_g_cm3 * G_PER_MM3
    }
}

/// The mass of one piece, in g.
impl StandardParts {
    /// A screw this long, as its head counts its length.
    pub fn screw_g(&self, head: Head, size: &str, length_mm: f64) -> Result<f64, Error> {
        let (name, screw) = self.screw(head, size)?;
        let (_, thread) = self.thread(name)?;
        let (rim, high) = (screw.head_d_mm / 2.0, screw.head_h_mm);
        let shank = pitch_d(thread) / 2.0;
        let (head_mm3, thread_mm) = match head {
            Head::SocketHead => (cylinder(rim, high), length_mm),
            // The layer of a sphere between the head's rim and its flat.
            Head::ButtonHead => {
                let flat = BUTTON_FLAT * screw.hex_mm;
                let layer = 3.0 * (rim * rim + flat * flat) + high * high;
                (PI * high * layer / 6.0, length_mm)
            }
            // The cone counts to the screw's length.
            Head::Countersunk => {
                let neck = thread.d_mm / 2.0;
                let high = rim - neck;
                let cone = PI * high * (rim * rim + rim * neck + neck * neck) / 3.0;
                (cone, (length_mm - high).max(0.0))
            }
        };
        let socket = hexagon(screw.hex_mm) * screw.hex_depth_mm;
        let volume = head_mm3 - socket + cylinder(shank, thread_mm);
        Ok(self.weights.steel.weighs(volume))
    }

    pub fn nut_g(&self, style: NutStyle, size: &str) -> Result<f64, Error> {
        let (name, nut) = self.nut(style, size)?;
        let (_, thread) = self.thread(name)?;
        let full = hexagon(nut.flats_mm) * nut.height_mm;
        let bore = cylinder(pitch_d(thread) / 2.0, nut.height_mm);
        Ok(self.weights.steel.weighs(full - bore))
    }

    /// A heat insert, which is brass.
    pub fn insert_g(&self, size: &str) -> Result<f64, Error> {
        let (_, insert) = self.insert(size)?;
        let (_, thread) = self.thread(&insert.thread)?;
        // Its knurls stand out over a body as wide as its smooth end.
        let outside = (insert.outer_d_mm + insert.pilot_d_mm) / 4.0;
        let volume =
            cylinder(outside, insert.length_mm) - cylinder(pitch_d(thread) / 2.0, insert.length_mm);
        Ok(self.weights.brass.weighs(volume))
    }

    pub fn bearing_g(&self, size: &str) -> Result<f64, Error> {
        let (name, bearing) = self.bearing(size)?;
        let published = self.weights.bearings.mass_g.get(name).copied();
        Ok(published.unwrap_or_else(|| self.weights.bearings.ring_share * self.ring_g(bearing)))
    }

    pub fn shaft_g(&self, size: &str, length_mm: f64) -> Result<f64, Error> {
        let d_mm = self.shaft(size)?;
        Ok(self.weights.steel.weighs(cylinder(d_mm / 2.0, length_mm)))
    }

    /// A solid steel ring as large as `bearing`.
    pub(super) fn ring_g(&self, bearing: &Bearing) -> f64 {
        let full = cylinder(bearing.outer_d_mm / 2.0, bearing.width_mm);
        let bore = cylinder(bearing.bore_d_mm / 2.0, bearing.width_mm);
        self.weights.steel.weighs(full - bore)
    }
}

/// The pitch diameter of an ISO metric thread: d2 = d − 0.6495 P (ISO 724).
fn pitch_d(thread: &Thread) -> f64 {
    thread.d_mm - 0.6495 * thread.pitch_mm
}

fn cylinder(radius_mm: f64, high_mm: f64) -> f64 {
    PI * radius_mm * radius_mm * high_mm
}

/// The area of a hexagon this wide across flats.
fn hexagon(flats_mm: f64) -> f64 {
    3f64.sqrt() / 2.0 * flats_mm * flats_mm
}
