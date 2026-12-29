//! The difference of two expressions, written as short as it goes (F-102).
//!
//! The skeleton says where things are, and a tool often needs how far apart
//! two of them are: from `wheelbase / 2` to `-wheelbase / 2` is `wheelbase`.
//! A parameter that holds that distance follows the skeleton only when it is
//! written with the same names, and the user reads it, so the names that
//! cancel out go.
//!
//! It works on sums of parameters, each times a plain number. Of anything
//! else, such as a square root, the difference is written as it stands:
//! `(a) - (b)`.

use std::fmt::Write;

use crate::expr::{Expr, Op, parse};
use crate::units::{Dimension, Quantity};

/// A sum of parameters, each times a number, and one number more.
#[derive(Debug, Clone, Default, PartialEq)]
struct Sum {
    /// In the order they come first.
    terms: Vec<(String, f64)>,
    /// None while no number was added, which goes with every unit.
    number: Option<Quantity>,
}

/// `a - b`, for two expressions of one unit.
pub fn difference(a: &str, b: &str) -> String {
    let sum = |source: &str| Sum::of(&parse(source).ok()?);
    let short = sum(a)
        .zip(sum(b))
        .and_then(|(a, b)| a.plus(&b.times(-1.0)))
        .and_then(|sum| sum.written());
    short.unwrap_or_else(|| {
        if a.trim() == b.trim() {
            "0 mm".to_string()
        } else {
            format!("({}) - ({})", a.trim(), b.trim())
        }
    })
}

impl Sum {
    /// None for an expression that is no such sum.
    fn of(expr: &Expr) -> Option<Self> {
        match expr {
            Expr::Number(number) => Some(Self {
                terms: Vec::new(),
                number: Some(*number),
            }),
            Expr::Name(name) => Some(Self {
                terms: vec![(name.clone(), 1.0)],
                number: None,
            }),
            Expr::Neg(inner) => Some(Self::of(inner)?.times(-1.0)),
            Expr::Binary(Op::Add, a, b) => Self::of(a)?.plus(&Self::of(b)?),
            Expr::Binary(Op::Sub, a, b) => Self::of(a)?.plus(&Self::of(b)?.times(-1.0)),
            Expr::Binary(Op::Mul, a, b) => {
                let (a, b) = (Self::of(a)?, Self::of(b)?);
                match (a.plain(), b.plain()) {
                    (_, Some(n)) => Some(a.times(n)),
                    (Some(n), None) => Some(b.times(n)),
                    (None, None) => None,
                }
            }
            Expr::Binary(Op::Div, a, b) => {
                let by = Self::of(b)?.plain().filter(|by| *by != 0.0)?;
                Some(Self::of(a)?.times(1.0 / by))
            }
            Expr::Pow(..) | Expr::Call(..) => None,
        }
    }

    /// The number, when it is nothing but one without a unit.
    fn plain(&self) -> Option<f64> {
        let number = self.number.filter(|n| n.dimension == Dimension::NONE)?;
        self.terms.is_empty().then_some(number.value)
    }

    fn times(mut self, by: f64) -> Self {
        for (_, times) in &mut self.terms {
            *times *= by;
        }
        if let Some(number) = &mut self.number {
            number.value *= by;
        }
        self
    }

    fn plus(mut self, other: &Self) -> Option<Self> {
        for (name, times) in &other.terms {
            match self.terms.iter_mut().find(|(known, _)| known == name) {
                Some((_, sum)) => *sum += times,
                None => self.terms.push((name.clone(), *times)),
            }
        }
        self.number = match (self.number, other.number) {
            (Some(a), Some(b)) if a.dimension == b.dimension => {
                Some(Quantity::new(a.value + b.value, a.dimension))
            }
            (Some(_), Some(_)) => return None,
            (a, b) => a.or(b),
        };
        Some(self)
    }

    /// As an expression. None for a number in a unit no expression writes.
    fn written(&self) -> Option<String> {
        let mut out = String::new();
        let mut add = |value: f64, of: &dyn Fn(f64) -> String| {
            let sign = match (value < 0.0, out.is_empty()) {
                (true, true) => "-",
                (true, false) => " - ",
                (false, true) => "",
                (false, false) => " + ",
            };
            // Writing to a string cannot fail.
            let _ = write!(out, "{sign}{}", of(value.abs()));
        };
        for (name, times) in &self.terms {
            if times.abs() < 1e-12 {
                continue;
            }
            add(*times, &|times| {
                let parts = 1.0 / times;
                if (times - 1.0).abs() < 1e-12 {
                    name.clone()
                } else if parts > 1.0 && (parts - parts.round()).abs() < 1e-9 {
                    format!("{name} / {}", parts.round())
                } else {
                    format!("{} * {name}", digits(times))
                }
            });
        }
        if let Some(number) = self.number.filter(|n| n.value.abs() >= 1e-12) {
            let unit = match number.dimension {
                Dimension::LENGTH => " mm",
                Dimension::ANGLE => " deg",
                Dimension::NONE => "",
                _ => return None,
            };
            add(number.value, &|value| format!("{}{unit}", digits(value)));
        }
        Some(if out.is_empty() { "0 mm".into() } else { out })
    }
}

/// Without the last digits that sums and shares leave.
fn digits(value: f64) -> f64 {
    let scale = 1e9;
    (value * scale).round() / scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cancels_out_goes() {
        for (a, b, wanted) in [
            ("wheelbase / 2", "-wheelbase / 2", "wheelbase"),
            ("kingpin_y", "-kingpin_y", "2 * kingpin_y"),
            ("wheelbase / 2", "wheelbase / 2 - steer_x", "steer_x"),
            ("wheelbase / 2 - steer_x", "wheelbase / 2", "-steer_x"),
            ("a + b", "b", "a"),
            ("a", "a", "0 mm"),
            ("40 mm", "-10 mm", "50 mm"),
            ("a + 3 mm", "1 mm - b", "a + b + 2 mm"),
            ("(a + b) / 2", "b / 2", "a / 2"),
            ("a * 0.3", "0 mm", "0.3 * a"),
            ("0 mm", "a / 4 + 1 mm", "-a / 4 - 1 mm"),
            // What is no sum stands as it was written.
            ("sqrt(a * b)", "c", "(sqrt(a * b)) - (c)"),
            ("a * b", "a * b", "0 mm"),
            ("3400 mm / scale", "0 mm", "(3400 mm / scale) - (0 mm)"),
            ("a + 1", "2 mm", "(a + 1) - (2 mm)"),
        ] {
            assert_eq!(difference(a, b), wanted, "{a} - {b}");
        }
    }

    /// Whatever it writes says the same as the two did.
    #[test]
    fn it_comes_to_the_same_number() {
        let value = |source: &str| {
            let of = |name: &str| match name {
                "a" => Some(Quantity::length_mm(17.3)),
                "b" => Some(Quantity::length_mm(-4.1)),
                "n" => Some(Quantity::new(7.0, Dimension::NONE)),
                _ => None,
            };
            parse(source).unwrap().eval(&of).unwrap().value
        };
        let sources = [
            "a",
            "b / 3 - 2 mm",
            "-(a - b) * 1.7",
            "a * n",
            "3 mm",
            "max(a, b) + b",
            "2 * (a + 1 in)",
        ];
        for a in sources {
            for b in sources {
                let written = difference(a, b);
                let off = value(&written) - (value(a) - value(b));
                assert!(off.abs() < 1e-6, "{a} - {b} is {written}");
            }
        }
    }
}
