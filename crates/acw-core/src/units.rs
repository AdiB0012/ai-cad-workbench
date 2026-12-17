//! Dimensions, units and quantities (F-102, NF-21).
//!
//! A quantity is a number in base units plus its dimension: powers of length
//! and angle. The base units are the millimetre and the degree, in double
//! precision. Other units convert when an expression is parsed.

use std::fmt;

/// Powers of length and angle. `{ length: 2, angle: 0 }` is an area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Dimension {
    pub length: i8,
    pub angle: i8,
}

impl Dimension {
    pub const NONE: Self = Self {
        length: 0,
        angle: 0,
    };
    pub const LENGTH: Self = Self {
        length: 1,
        angle: 0,
    };
    pub const AREA: Self = Self {
        length: 2,
        angle: 0,
    };
    pub const VOLUME: Self = Self {
        length: 3,
        angle: 0,
    };
    pub const ANGLE: Self = Self {
        length: 0,
        angle: 1,
    };

    /// The dimension of a product, or `None` if a power leaves the `i8` range.
    pub fn checked_mul(self, other: Self) -> Option<Self> {
        Some(Self {
            length: self.length.checked_add(other.length)?,
            angle: self.angle.checked_add(other.angle)?,
        })
    }

    /// The dimension of a quotient.
    pub fn checked_div(self, other: Self) -> Option<Self> {
        Some(Self {
            length: self.length.checked_sub(other.length)?,
            angle: self.angle.checked_sub(other.angle)?,
        })
    }

    /// The dimension raised to an integer power.
    pub fn checked_pow(self, n: i8) -> Option<Self> {
        Some(Self {
            length: self.length.checked_mul(n)?,
            angle: self.angle.checked_mul(n)?,
        })
    }

    /// The dimension of a square root, if every power is even.
    pub fn checked_sqrt(self) -> Option<Self> {
        (self.length % 2 == 0 && self.angle % 2 == 0).then_some(Self {
            length: self.length / 2,
            angle: self.angle / 2,
        })
    }

    /// The base unit written after a value: `mm`, `mm²`, `deg`, or nothing.
    pub fn unit_symbol(self) -> String {
        let part = |symbol: &str, power: i8| match power {
            0 => String::new(),
            1 => symbol.to_string(),
            2 => format!("{symbol}²"),
            3 => format!("{symbol}³"),
            p => format!("{symbol}^{p}"),
        };
        let parts: Vec<String> = [part("mm", self.length), part("deg", self.angle)]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect();
        parts.join("·")
    }
}

impl fmt::Display for Dimension {
    /// Names a dimension the way an error message needs it: "a length".
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::NONE => write!(f, "a plain number"),
            Self::LENGTH => write!(f, "a length"),
            Self::AREA => write!(f, "an area"),
            Self::VOLUME => write!(f, "a volume"),
            Self::ANGLE => write!(f, "an angle"),
            other => write!(f, "a value in {}", other.unit_symbol()),
        }
    }
}

/// A unit an expression may write after a number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unit {
    pub symbol: &'static str,
    pub dimension: Dimension,
    /// How many base units one of this unit is.
    pub factor: f64,
}

/// The units an expression may use. Names here cannot be parameter names.
pub const UNITS: [Unit; 6] = [
    Unit {
        symbol: "mm",
        dimension: Dimension::LENGTH,
        factor: 1.0,
    },
    Unit {
        symbol: "cm",
        dimension: Dimension::LENGTH,
        factor: 10.0,
    },
    Unit {
        symbol: "m",
        dimension: Dimension::LENGTH,
        factor: 1000.0,
    },
    Unit {
        symbol: "in",
        dimension: Dimension::LENGTH,
        factor: 25.4,
    },
    Unit {
        symbol: "deg",
        dimension: Dimension::ANGLE,
        factor: 1.0,
    },
    Unit {
        symbol: "rad",
        dimension: Dimension::ANGLE,
        factor: 180.0 / std::f64::consts::PI,
    },
];

/// The unit with this symbol, if there is one.
pub fn unit(symbol: &str) -> Option<&'static Unit> {
    UNITS.iter().find(|u| u.symbol == symbol)
}

/// A value in base units with its dimension.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quantity {
    pub value: f64,
    pub dimension: Dimension,
}

impl Quantity {
    pub fn new(value: f64, dimension: Dimension) -> Self {
        Self { value, dimension }
    }

    pub fn length_mm(value: f64) -> Self {
        Self::new(value, Dimension::LENGTH)
    }

    /// The value to two decimals with its unit, as the app shows it
    /// (NF-21): `4.00 mm`, `90.00 deg`, `7.00`.
    pub fn display(&self) -> String {
        let number = if self.value.abs() >= 1e15 {
            // Too large to round through * 100 without overflowing.
            format!("{:.2e}", self.value)
        } else {
            // Round first, so -0.001 shows as 0.00 and not -0.00.
            let rounded = (self.value * 100.0).round() / 100.0;
            let value = if rounded == 0.0 { 0.0 } else { rounded };
            format!("{value:.2}")
        };
        let symbol = self.dimension.unit_symbol();
        if symbol.is_empty() {
            number
        } else {
            format!("{number} {symbol}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_combine_and_check_their_range() {
        assert_eq!(
            Dimension::LENGTH.checked_mul(Dimension::LENGTH),
            Some(Dimension::AREA)
        );
        assert_eq!(
            Dimension::VOLUME.checked_div(Dimension::LENGTH),
            Some(Dimension::AREA)
        );
        assert_eq!(Dimension::AREA.checked_sqrt(), Some(Dimension::LENGTH));
        assert_eq!(Dimension::VOLUME.checked_sqrt(), None);
        assert_eq!(
            Dimension::LENGTH.checked_pow(127),
            Some(Dimension {
                length: 127,
                angle: 0
            })
        );
        assert_eq!(Dimension::AREA.checked_pow(100), None);
    }

    #[test]
    fn values_show_to_two_decimals_with_their_unit() {
        assert_eq!(Quantity::length_mm(4.0).display(), "4.00 mm");
        assert_eq!(Quantity::length_mm(3400.0 / 7.0).display(), "485.71 mm");
        assert_eq!(Quantity::length_mm(-0.001).display(), "0.00 mm");
        assert_eq!(Quantity::new(90.0, Dimension::ANGLE).display(), "90.00 deg");
        assert_eq!(Quantity::new(12.5, Dimension::AREA).display(), "12.50 mm²");
        assert_eq!(Quantity::new(7.0, Dimension::NONE).display(), "7.00");
    }

    #[test]
    fn units_convert_to_millimetres_and_degrees() {
        assert_eq!(unit("in").map(|u| u.factor), Some(25.4));
        assert_eq!(unit("m").map(|u| u.dimension), Some(Dimension::LENGTH));
        let rad = unit("rad").map(|u| u.factor).unwrap_or_default();
        assert!((rad * std::f64::consts::PI - 180.0).abs() < 1e-12);
        assert_eq!(unit("ft"), None);
    }

    #[test]
    fn dimensions_name_themselves_for_messages() {
        assert_eq!(Dimension::LENGTH.to_string(), "a length");
        assert_eq!(
            Dimension {
                length: 1,
                angle: -1
            }
            .to_string(),
            "a value in mm·deg^-1"
        );
    }
}
