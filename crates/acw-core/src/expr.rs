//! Expressions with units (F-102), such as `3400 mm / scale` or
//! `max(wall, 1.2 mm) * 2`.
//!
//! Grammar, lowest precedence first:
//!
//! ```text
//! expr    = sum
//! sum     = product { ("+" | "-") product }
//! product = unary { ("*" | "/") unary }
//! unary   = "-" unary | power
//! power   = atom [ "^" [ "-" ] integer ]
//! atom    = number [ unit ] | name [ "(" expr { "," expr } ")" ] | "(" expr ")"
//! ```
//!
//! A unit may only follow a number: `3 mm`, `2.5in`, `90 deg`. A name that is
//! not followed by `(` is a parameter. Units: [`crate::units::UNITS`].
//! Functions: `min`, `max`, `abs`, `sqrt`, `sin`, `cos`, `tan`, `atan2`, and
//! the lengths of a steering that no formula gives ([`Func::Steering`]).
//! Evaluation is plain `f64` arithmetic in a fixed order, so the same inputs
//! always give the same result (NF-09).
//!
//! An expression is at most [`MAX_SOURCE_LEN`] bytes and nests at most
//! [`MAX_DEPTH`] levels deep, so parsing, evaluating and dropping it can
//! never overflow the stack.

use std::collections::BTreeSet;

use acw_rules::steering::{self, Car, Drive, Linkage};

use crate::error::Error;
use crate::units::{Dimension, Quantity, unit};

/// A parsed expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A number already converted to base units.
    Number(Quantity),
    /// A parameter.
    Name(String),
    Neg(Box<Expr>),
    Binary(Op, Box<Expr>, Box<Expr>),
    Pow(Box<Expr>, i8),
    Call(Func, Vec<Expr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func {
    Min,
    Max,
    Abs,
    Sqrt,
    Sin,
    Cos,
    Tan,
    Atan2,
    /// A length of a steering (F-412), from the distance of the king pins,
    /// the wheelbase, the share of the Ackermann condition, the lock, how
    /// far the steering lies behind the king pins, and what drives it. The
    /// rules engine solves for it (AD-04), and the parameters of the
    /// steering follow the car that way.
    Steering(Length),
}

/// Which length of a steering, and what its last arguments are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Length {
    /// The arms of a rack: the length of the rods, and for a horn that is
    /// given also its length and how far its servo turns each way.
    RackArm,
    /// How far that rack slides each way.
    RackTravel,
    /// The arms of a rocker: how far apart its holes are, and how far it
    /// turns each way.
    RockerArm,
    /// How far from its pin the holes of that rocker are.
    RockerHorn,
}

impl Func {
    /// The names of the functions that cannot be parameter names. The ones
    /// of a steering can: they came later, and a project may use them.
    pub const NAMES: [&'static str; 8] =
        ["min", "max", "abs", "sqrt", "sin", "cos", "tan", "atan2"];

    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "min" => Self::Min,
            "max" => Self::Max,
            "abs" => Self::Abs,
            "sqrt" => Self::Sqrt,
            "sin" => Self::Sin,
            "cos" => Self::Cos,
            "tan" => Self::Tan,
            "atan2" => Self::Atan2,
            "rack_arm" => Self::Steering(Length::RackArm),
            "rack_travel" => Self::Steering(Length::RackTravel),
            "rocker_arm" => Self::Steering(Length::RockerArm),
            "rocker_horn" => Self::Steering(Length::RockerHorn),
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Min => "min",
            Self::Max => "max",
            Self::Abs => "abs",
            Self::Sqrt => "sqrt",
            Self::Sin => "sin",
            Self::Cos => "cos",
            Self::Tan => "tan",
            Self::Atan2 => "atan2",
            Self::Steering(Length::RackArm) => "rack_arm",
            Self::Steering(Length::RackTravel) => "rack_travel",
            Self::Steering(Length::RockerArm) => "rocker_arm",
            Self::Steering(Length::RockerHorn) => "rocker_horn",
        }
    }
}

/// The longest expression, in bytes.
pub const MAX_SOURCE_LEN: usize = 1000;
/// How deep brackets, minus signs and function calls may nest.
pub const MAX_DEPTH: usize = 64;

/// Parse an expression.
pub fn parse(source: &str) -> Result<Expr, Error> {
    if source.len() > MAX_SOURCE_LEN {
        return Err(Error::Parse {
            at: MAX_SOURCE_LEN,
            message: format!("an expression may be at most {MAX_SOURCE_LEN} characters long"),
        });
    }
    let tokens = lex(source)?;
    let mut parser = Parser {
        tokens,
        pos: 0,
        depth: 0,
    };
    let expr = parser.sum()?;
    match parser.peek() {
        Token::End => Ok(expr),
        token => Err(parser.error(format!("unexpected {}", token.describe()))),
    }
}

/// `source` with every use of the parameter `from` named `to` (F-102). The
/// rest of the text stays as it was written, spaces included, so a file
/// changes only where the name stood.
pub fn renamed(source: &str, from: &str, to: &str) -> Result<String, Error> {
    let tokens = lex(source)?;
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    for (i, (token, at)) in tokens.iter().enumerate() {
        // A name in front of a bracket is a function, and a unit cannot be
        // a parameter's name.
        let used = matches!(token, Token::Name(name) if name == from)
            && !matches!(tokens.get(i + 1), Some((Token::LParen, _)));
        if used {
            out.push_str(&source[copied..*at]);
            out.push_str(to);
            copied = at + from.len();
        }
    }
    out.push_str(&source[copied..]);
    Ok(out)
}

/// `source` in the unit of `dimension`, when it holds nothing but plain
/// numbers and `dimension` is a length or an angle: `0.3` for a length is
/// `0.3 mm`, and `1 / 2` is `(1 / 2) * 1 mm`. None for a source that needs
/// no unit or cannot take one: it has one, it names a parameter, or it is no
/// expression (F-102, NF-21).
pub fn with_unit(source: &str, dimension: Dimension) -> Option<String> {
    if dimension != Dimension::LENGTH && dimension != Dimension::ANGLE {
        return None;
    }
    let value_of = |source: &str| parse(source).ok()?.eval(&|_: &str| None).ok();
    let number = value_of(source)?;
    if number.dimension != Dimension::NONE {
        return None;
    }
    let source = source.trim();
    let unit = dimension.unit_symbol();
    // The unit follows the last number, where that says the same.
    [format!("{source} {unit}"), format!("({source}) * 1 {unit}")]
        .into_iter()
        .find(|written| value_of(written) == Some(Quantity::new(number.value, dimension)))
}

/// `source`, a length, made `mm` longer with the rest left as it was written:
/// `track / 2` becomes `track / 2 + 10 mm`, and by another 5 mm
/// `track / 2 + 15 mm`. What a hand moves in steps that way stays as short as
/// one move (F-406). None for a source that is no expression, or gets too
/// long for one.
pub fn plus_mm(source: &str, mm: f64) -> Option<String> {
    parse(source).ok()?;
    let tokens = lex(source).ok()?;
    let as_mm = |number: f64, name: &str| {
        let made = unit(name).filter(|unit| unit.dimension == Dimension::LENGTH)?;
        Some(number * made.factor)
    };
    // The last term, if it is a plain length: its sign, and where it begins.
    let last = match tokens.as_slice() {
        [
            before @ ..,
            (Token::Number(n), at),
            (Token::Name(name), _),
            _,
        ] => as_mm(*n, name).and_then(|mm| match before {
            [] => Some((mm, *at)),
            [(Token::Minus, from)] => Some((-mm, *from)),
            [
                ..,
                (Token::Number(_) | Token::Name(_) | Token::RParen, _),
                (sign, from),
            ] => match sign {
                Token::Plus => Some((mm, *from)),
                Token::Minus => Some((-mm, *from)),
                _ => None,
            },
            _ => None,
        }),
        _ => None,
    };
    let (was, rest) = last.map_or((0.0, source), |(mm, from)| (mm, &source[..from]));
    let rest = rest.trim();
    // A step of a micrometre is finer than any part is placed.
    let sum = ((was + mm) * 1000.0).round() / 1000.0;
    let made = match (rest, sum) {
        ("", sum) => format!("{} mm", sum + 0.0),
        (rest, 0.0) => rest.to_string(),
        (rest, sum) if sum < 0.0 => format!("{rest} - {} mm", -sum),
        (rest, sum) => format!("{rest} + {sum} mm"),
    };
    parse(&made).ok().map(|_| made)
}

impl Expr {
    /// The parameter names the expression uses.
    pub fn names(&self) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        self.collect_names(&mut found);
        found
    }

    fn collect_names(&self, found: &mut BTreeSet<String>) {
        match self {
            Self::Number(_) => {}
            Self::Name(name) => {
                found.insert(name.clone());
            }
            Self::Neg(inner) | Self::Pow(inner, _) => inner.collect_names(found),
            Self::Binary(_, left, right) => {
                left.collect_names(found);
                right.collect_names(found);
            }
            Self::Call(_, args) => args.iter().for_each(|a| a.collect_names(found)),
        }
    }

    /// Evaluate with parameter values from `lookup`.
    pub fn eval(&self, lookup: &dyn Fn(&str) -> Option<Quantity>) -> Result<Quantity, Error> {
        let q = match self {
            Self::Number(q) => *q,
            Self::Name(name) => {
                lookup(name).ok_or_else(|| Error::UnknownName { name: name.clone() })?
            }
            Self::Neg(inner) => {
                let q = inner.eval(lookup)?;
                Quantity::new(-q.value, q.dimension)
            }
            Self::Binary(op, left, right) => binary(*op, left.eval(lookup)?, right.eval(lookup)?)?,
            Self::Pow(base, n) => {
                let q = base.eval(lookup)?;
                let dimension = q.dimension.checked_pow(*n).ok_or(Error::PowerOutOfRange)?;
                if q.value == 0.0 && *n < 0 {
                    return Err(Error::DivisionByZero);
                }
                Quantity::new(q.value.powi(i32::from(*n)), dimension)
            }
            Self::Call(func, args) => {
                let values = args
                    .iter()
                    .map(|a| a.eval(lookup))
                    .collect::<Result<Vec<_>, _>>()?;
                call(*func, &values)?
            }
        };
        if q.value.is_finite() {
            Ok(q)
        } else {
            Err(Error::NotFinite)
        }
    }
}

fn binary(op: Op, a: Quantity, b: Quantity) -> Result<Quantity, Error> {
    match op {
        Op::Add | Op::Sub => {
            if a.dimension != b.dimension {
                return Err(Error::UnitMismatch {
                    op: if op == Op::Add { "+" } else { "-" },
                    left: a.dimension,
                    right: b.dimension,
                });
            }
            let value = if op == Op::Add {
                a.value + b.value
            } else {
                a.value - b.value
            };
            Ok(Quantity::new(value, a.dimension))
        }
        Op::Mul => {
            let dimension = a
                .dimension
                .checked_mul(b.dimension)
                .ok_or(Error::PowerOutOfRange)?;
            Ok(Quantity::new(a.value * b.value, dimension))
        }
        Op::Div => {
            if b.value == 0.0 {
                return Err(Error::DivisionByZero);
            }
            let dimension = a
                .dimension
                .checked_div(b.dimension)
                .ok_or(Error::PowerOutOfRange)?;
            Ok(Quantity::new(a.value / b.value, dimension))
        }
    }
}

fn call(func: Func, args: &[Quantity]) -> Result<Quantity, Error> {
    let wrong = |message: &str| Error::WrongArguments {
        function: func.name(),
        message: message.to_string(),
    };
    let one = || match args {
        [a] => Ok(*a),
        _ => Err(wrong("takes one value")),
    };
    match func {
        Func::Min | Func::Max => {
            let (first, rest) = args
                .split_first()
                .ok_or_else(|| wrong("takes at least one value"))?;
            let mut best = *first;
            for q in rest {
                if q.dimension != first.dimension {
                    return Err(Error::UnitMismatch {
                        op: func.name(),
                        left: first.dimension,
                        right: q.dimension,
                    });
                }
                let better = if func == Func::Min {
                    q.value < best.value
                } else {
                    q.value > best.value
                };
                if better {
                    best = *q;
                }
            }
            Ok(best)
        }
        Func::Abs => {
            let a = one()?;
            Ok(Quantity::new(a.value.abs(), a.dimension))
        }
        Func::Sqrt => {
            let a = one()?;
            let dimension = a
                .dimension
                .checked_sqrt()
                .ok_or_else(|| wrong("needs even unit powers, such as an area"))?;
            if a.value < 0.0 {
                return Err(wrong("needs a value of 0 or more"));
            }
            Ok(Quantity::new(a.value.sqrt(), dimension))
        }
        Func::Sin | Func::Cos | Func::Tan => {
            let a = one()?;
            if a.dimension != Dimension::ANGLE {
                // The function is at fault, not the field the value is for.
                return Err(wrong("takes an angle, such as 30 deg"));
            }
            let radians = a.value.to_radians();
            let value = match func {
                Func::Sin => radians.sin(),
                Func::Cos => radians.cos(),
                _ => radians.tan(),
            };
            Ok(Quantity::new(value, Dimension::NONE))
        }
        Func::Atan2 => match args {
            [y, x] if y.dimension == x.dimension => Ok(Quantity::new(
                y.value.atan2(x.value).to_degrees(),
                Dimension::ANGLE,
            )),
            [y, x] => Err(Error::UnitMismatch {
                op: "atan2",
                left: y.dimension,
                right: x.dimension,
            }),
            _ => Err(wrong("takes two values, y and x")),
        },
        Func::Steering(length) => {
            let (dimensions, takes) = length.takes(args.len());
            let units = args.iter().map(|a| a.dimension);
            if !units.eq(dimensions.iter().copied()) {
                return Err(wrong(takes));
            }
            let values: Vec<f64> = args.iter().map(|a| a.value).collect();
            length.of(&values).map_or_else(
                || Err(wrong(takes)),
                |made| {
                    made.map(Quantity::length_mm)
                        .map_err(|why| Error::Steering(Box::new(why)))
                },
            )
        }
    }
}

impl Length {
    /// The dimensions of its values, of which there are `given`, and what
    /// they are in words.
    fn takes(self, given: usize) -> (&'static [Dimension], &'static str) {
        const MM: Dimension = Dimension::LENGTH;
        const DEG: Dimension = Dimension::ANGLE;
        const RACK: [Dimension; 8] = [MM, MM, Dimension::NONE, DEG, MM, MM, MM, DEG];
        const ROCKER: [Dimension; 7] = [MM, MM, Dimension::NONE, DEG, MM, MM, DEG];
        match self {
            Self::RackArm | Self::RackTravel => (
                if given == 6 { &RACK[..6] } else { &RACK },
                "takes the distance of the king pins, the wheelbase, the share of the Ackermann \
                 condition, the lock, how far the rack is behind the king pins and the length of \
                 the rods, and then the length of a horn and the turn of its servo",
            ),
            Self::RockerArm | Self::RockerHorn => (
                &ROCKER,
                "takes the distance of the king pins, the wheelbase, the share of the Ackermann \
                 condition, the lock, how far the rocker is behind the king pins, the distance of \
                 its holes and how far it turns",
            ),
        }
    }

    /// The length in mm, or none for a wrong number of values.
    fn of(self, values: &[f64]) -> Option<Result<f64, acw_rules::Error>> {
        let [
            kingpins_mm,
            wheelbase_mm,
            share,
            lock_deg,
            behind_mm,
            drive @ ..,
        ] = values
        else {
            return None;
        };
        let car = Car {
            kingpins_mm: *kingpins_mm,
            wheelbase_mm: *wheelbase_mm,
            share: *share,
            lock_deg: *lock_deg,
            behind_mm: *behind_mm,
        };
        let made = match (self, drive) {
            (Self::RackArm | Self::RackTravel, [rod]) => {
                Linkage::new(car, Drive::Rack { rod_mm: *rod })
            }
            (Self::RackArm | Self::RackTravel, [rod, horn, turn]) => {
                steering::driven_rack(car, *rod, *horn, *turn)
            }
            (Self::RockerArm | Self::RockerHorn, [apart, turn]) => Linkage::new(
                car,
                Drive::Rocker {
                    apart_mm: *apart,
                    turn_deg: *turn,
                },
            ),
            _ => return None,
        };
        Some(made.map(|made| match self {
            Self::RackTravel => made.travel,
            Self::RockerHorn => made.reach_mm,
            _ => made.arm_mm,
        }))
    }
}

// ---- Lexer ---------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Name(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    LParen,
    RParen,
    Comma,
    End,
}

impl Token {
    fn describe(&self) -> String {
        match self {
            Self::Number(n) => format!("number {n}"),
            Self::Name(name) => format!("name {name:?}"),
            Self::Plus => "\"+\"".into(),
            Self::Minus => "\"-\"".into(),
            Self::Star => "\"*\"".into(),
            Self::Slash => "\"/\"".into(),
            Self::Caret => "\"^\"".into(),
            Self::LParen => "\"(\"".into(),
            Self::RParen => "\")\"".into(),
            Self::Comma => "\",\"".into(),
            Self::End => "end of the expression".into(),
        }
    }
}

fn lex(source: &str) -> Result<Vec<(Token, usize)>, Error> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        let start = i;
        let simple = match c {
            b' ' | b'\t' => {
                i += 1;
                continue;
            }
            b'+' => Some(Token::Plus),
            b'-' => Some(Token::Minus),
            b'*' => Some(Token::Star),
            b'/' => Some(Token::Slash),
            b'^' => Some(Token::Caret),
            b'(' => Some(Token::LParen),
            b')' => Some(Token::RParen),
            b',' => Some(Token::Comma),
            _ => None,
        };
        if let Some(token) = simple {
            tokens.push((token, start));
            i += 1;
        } else if c.is_ascii_digit() || c == b'.' {
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            // An exponent: e or E, an optional sign, then digits.
            if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
                let mut j = i + 1;
                if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') {
                    j += 1;
                }
                if j < bytes.len() && bytes[j].is_ascii_digit() {
                    while j < bytes.len() && bytes[j].is_ascii_digit() {
                        j += 1;
                    }
                    i = j;
                }
            }
            let text = &source[start..i];
            let value: f64 = text.parse().map_err(|_| Error::Parse {
                at: start,
                message: format!("{text:?} is not a number"),
            })?;
            tokens.push((Token::Number(value), start));
        } else if c.is_ascii_alphabetic() || c == b'_' {
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            tokens.push((Token::Name(source[start..i].to_string()), start));
        } else {
            let ch = source[start..].chars().next().unwrap_or('?');
            return Err(Error::Parse {
                at: start,
                message: format!("{ch:?} is not allowed in an expression"),
            });
        }
    }
    tokens.push((Token::End, source.len()));
    Ok(tokens)
}

// ---- Parser --------------------------------------------------------------

struct Parser {
    tokens: Vec<(Token, usize)>,
    pos: usize,
    /// How many `unary` calls are open: every bracket, minus sign and
    /// function argument goes through one.
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).map_or(&Token::End, |(t, _)| t)
    }

    fn at(&self) -> usize {
        self.tokens.get(self.pos).map_or(0, |(_, at)| *at)
    }

    fn next(&mut self) -> Token {
        let token = self.peek().clone();
        if self.pos < self.tokens.len() {
            self.pos += 1;
        }
        token
    }

    fn error(&self, message: String) -> Error {
        Error::Parse {
            at: self.at(),
            message,
        }
    }

    fn expect(&mut self, token: &Token) -> Result<(), Error> {
        if self.peek() == token {
            self.next();
            Ok(())
        } else {
            Err(self.error(format!(
                "expected {}, found {}",
                token.describe(),
                self.peek().describe()
            )))
        }
    }

    fn sum(&mut self) -> Result<Expr, Error> {
        let mut left = self.product()?;
        loop {
            let op = match self.peek() {
                Token::Plus => Op::Add,
                Token::Minus => Op::Sub,
                _ => return Ok(left),
            };
            self.next();
            let right = self.product()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
    }

    fn product(&mut self) -> Result<Expr, Error> {
        let mut left = self.unary()?;
        loop {
            let op = match self.peek() {
                Token::Star => Op::Mul,
                Token::Slash => Op::Div,
                _ => return Ok(left),
            };
            self.next();
            let right = self.unary()?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
    }

    fn unary(&mut self) -> Result<Expr, Error> {
        if self.depth >= MAX_DEPTH {
            return Err(self.error(format!(
                "the expression nests more than {MAX_DEPTH} levels deep"
            )));
        }
        self.depth += 1;
        let result = if self.peek() == &Token::Minus {
            self.next();
            self.unary().map(|inner| Expr::Neg(Box::new(inner)))
        } else {
            self.power()
        };
        self.depth -= 1;
        result
    }

    fn power(&mut self) -> Result<Expr, Error> {
        let base = self.atom()?;
        if self.peek() != &Token::Caret {
            return Ok(base);
        }
        self.next();
        let negative = if self.peek() == &Token::Minus {
            self.next();
            true
        } else {
            false
        };
        let at = self.at();
        match self.next() {
            Token::Number(n) if n.fract() == 0.0 && n <= 9.0 => {
                // n is a whole number from 0 to 9, so the cast is exact.
                #[allow(clippy::cast_possible_truncation)]
                let n = n as i8;
                Ok(Expr::Pow(Box::new(base), if negative { -n } else { n }))
            }
            token => Err(Error::Parse {
                at,
                message: format!(
                    "a power must be a whole number from -9 to 9, not {}",
                    token.describe()
                ),
            }),
        }
    }

    fn atom(&mut self) -> Result<Expr, Error> {
        let at = self.at();
        match self.next() {
            Token::Number(value) => {
                if let Token::Name(symbol) = self.peek()
                    && let Some(u) = unit(symbol)
                {
                    self.next();
                    return Ok(Expr::Number(Quantity::new(value * u.factor, u.dimension)));
                }
                Ok(Expr::Number(Quantity::new(value, Dimension::NONE)))
            }
            Token::Name(name) => {
                if self.peek() == &Token::LParen {
                    let func = Func::from_name(&name).ok_or(Error::Parse {
                        at,
                        message: format!("{name:?} is not a function"),
                    })?;
                    self.next();
                    let mut args = vec![self.sum()?];
                    while self.peek() == &Token::Comma {
                        self.next();
                        args.push(self.sum()?);
                    }
                    self.expect(&Token::RParen)?;
                    return Ok(Expr::Call(func, args));
                }
                if unit(&name).is_some() {
                    return Err(Error::Parse {
                        at,
                        message: format!(
                            "the unit {name:?} must follow a number, as in \"1 {name}\""
                        ),
                    });
                }
                if Func::NAMES.contains(&name.as_str()) {
                    return Err(Error::Parse {
                        at,
                        message: format!("the function {name:?} needs its arguments in brackets"),
                    });
                }
                Ok(Expr::Name(name))
            }
            Token::LParen => {
                let inner = self.sum()?;
                self.expect(&Token::RParen)?;
                Ok(inner)
            }
            token => Err(Error::Parse {
                at,
                message: format!(
                    "expected a number, a name or \"(\", found {}",
                    token.describe()
                ),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::why::Why;

    fn eval(source: &str) -> Result<Quantity, Error> {
        let lookup = |name: &str| match name {
            "wall" => Some(Quantity::length_mm(1.6)),
            "scale" => Some(Quantity::new(7.0, Dimension::NONE)),
            "tilt" => Some(Quantity::new(30.0, Dimension::ANGLE)),
            _ => None,
        };
        parse(source)?.eval(&lookup)
    }

    fn mm(source: &str) -> f64 {
        let q = eval(source).unwrap();
        assert_eq!(q.dimension, Dimension::LENGTH, "{source}");
        q.value
    }

    #[test]
    fn a_length_grows_by_its_last_term_alone() {
        let plus = |source: &str, mm: f64| plus_mm(source, mm).unwrap();
        assert_eq!(plus("0 mm", 10.0), "10 mm");
        assert_eq!(plus("-25 mm", 10.0), "-15 mm");
        assert_eq!(plus("10 mm", -10.0), "0 mm");
        assert_eq!(plus("1 in", 0.6), "26 mm");
        assert_eq!(plus("track / 2", 10.0), "track / 2 + 10 mm");
        assert_eq!(plus("track / 2 + 10 mm", 5.0), "track / 2 + 15 mm");
        assert_eq!(plus("track / 2 + 10 mm", -12.5), "track / 2 - 2.5 mm");
        assert_eq!(plus("track / 2 - 2.5 mm", 2.5), "track / 2");
        // What is no term of its own stays.
        assert_eq!(plus("track - 2 * 5 mm", 1.0), "track - 2 * 5 mm + 1 mm");
        assert_eq!(plus("max(a, 5 mm)", 1.0), "max(a, 5 mm) + 1 mm");
        assert_eq!(plus("5 mm / 2", 1.0), "5 mm / 2 + 1 mm");
        // Steps add up without a tail of digits.
        assert_eq!(plus("0.1 mm", 0.2), "0.3 mm");
        assert_eq!(plus_mm("track /", 1.0), None);
        assert_eq!(plus_mm(&"a + ".repeat(249), 1.0), None);
        let long = format!("{}a", "a + ".repeat(249));
        assert_eq!(plus_mm(&long, 1.0), None);
        let three = |name: &str| (name == "a").then_some(Quantity::new(3.0, Dimension::LENGTH));
        for source in [
            "a - -2 mm",
            "-(a + 2 mm)",
            "a * -2 mm / a",
            "-a - 2 mm",
            "a / a * -2 mm",
        ] {
            let value = |source: &str| parse(source).unwrap().eval(&three).unwrap().value;
            assert!(
                (value(&plus(source, 7.0)) - value(source) - 7.0).abs() < 1e-9,
                "{source}"
            );
        }
    }

    #[test]
    fn numbers_with_units_become_millimetres_and_degrees() {
        assert_eq!(mm("3 mm"), 3.0);
        assert_eq!(mm("2.5cm"), 25.0);
        assert_eq!(mm("0.5 m"), 500.0);
        assert_eq!(mm("1 in"), 25.4);
        assert_eq!(mm("1e1 mm"), 10.0);
        assert_eq!(mm("1.5E-1 mm"), 0.15);
        let half_turn = eval("3.141592653589793 rad").unwrap();
        assert_eq!(half_turn.dimension, Dimension::ANGLE);
        assert!((half_turn.value - 180.0).abs() < 1e-9);
    }

    #[test]
    fn the_spec_example_resolves() {
        // F-102: wheelbase = 3400 mm / scale
        assert!((mm("3400 mm / scale") - 485.714_285_714_285_7).abs() < 1e-9);
    }

    #[test]
    fn precedence_and_brackets() {
        assert_eq!(mm("1 mm + 2 * 3 mm"), 7.0);
        assert_eq!(mm("(1 mm + 2 mm) * 3"), 9.0);
        assert_eq!(mm("-wall * 2"), -3.2);
        assert_eq!(mm("10 mm - 4 mm - 3 mm"), 3.0);
        assert_eq!(eval("2 mm ^ 2").unwrap().dimension, Dimension::AREA);
        assert_eq!(eval("-2 ^ 2").unwrap().value, -4.0);
        assert_eq!(
            eval("(1 mm) ^ -1").unwrap().dimension,
            Dimension {
                length: -1,
                angle: 0
            }
        );
    }

    #[test]
    fn units_must_match_for_add_subtract_min_and_max() {
        assert!(matches!(
            eval("1 mm + 1"),
            Err(Error::UnitMismatch { op: "+", .. })
        ));
        assert!(matches!(
            eval("90 deg - 3 mm"),
            Err(Error::UnitMismatch { op: "-", .. })
        ));
        assert!(matches!(
            eval("max(1 mm, 1 deg)"),
            Err(Error::UnitMismatch { op: "max", .. })
        ));
        assert_eq!(mm("max(wall, 1.2 mm, 0.8 mm)"), 1.6);
        assert_eq!(mm("min(wall, 1.2 mm)"), 1.2);
    }

    #[test]
    fn functions_check_their_units() {
        assert!((eval("sin(tilt)").unwrap().value - 0.5).abs() < 1e-12);
        assert!(matches!(
            eval("sin(0.5)"),
            Err(Error::WrongArguments {
                function: "sin",
                ..
            })
        ));
        assert_eq!(mm("sqrt(16 mm * 1 mm)"), 4.0);
        assert!(matches!(
            eval("sqrt(4 mm)"),
            Err(Error::WrongArguments {
                function: "sqrt",
                ..
            })
        ));
        assert!(matches!(
            eval("sqrt(-4)"),
            Err(Error::WrongArguments {
                function: "sqrt",
                ..
            })
        ));
        let angle = eval("atan2(1 mm, 1 mm)").unwrap();
        assert_eq!(angle.dimension, Dimension::ANGLE);
        assert!((angle.value - 45.0).abs() < 1e-12);
        assert!(matches!(
            eval("abs(1, 2)"),
            Err(Error::WrongArguments { .. })
        ));
        assert_eq!(mm("abs(-wall)"), 1.6);
    }

    /// F-412: a length of a steering is worked out by the rules engine, and
    /// follows the values it is given.
    #[test]
    fn a_steering_is_worked_out_where_it_is_used() {
        let car = Car {
            kingpins_mm: 208.0,
            wheelbase_mm: 379.0,
            share: 1.0,
            lock_deg: 30.0,
            behind_mm: 40.0,
        };
        let rack = Linkage::new(car, Drive::Rack { rod_mm: 56.0 }).unwrap();
        let of_rack = |lock: &str| format!("rack_arm(208 mm, 379 mm, 1, {lock}, 40 mm, 56 mm)");
        assert_eq!(mm(&of_rack("30 deg")), rack.arm_mm);
        assert_eq!(mm(&of_rack("tilt")), rack.arm_mm);
        assert_ne!(mm(&of_rack("tilt - 5 deg")), rack.arm_mm);
        assert_eq!(mm(&of_rack("tilt").replace("arm", "travel")), rack.travel);
        let drive = Drive::Rocker {
            apart_mm: 20.0,
            turn_deg: 45.0,
        };
        let rocker = Linkage::new(car, drive).unwrap();
        let of = |what| format!("{what}(208 mm, 379 mm, 1, tilt, 40 mm, 20 mm, 45 deg)");
        assert_eq!(mm(&of("rocker_arm")), rocker.arm_mm);
        assert_eq!(mm(&of("rocker_horn")), rocker.reach_mm);
        // A horn that does not reach the lock names the largest one.
        let horn = |mm| format!("rack_arm(208 mm, 379 mm, 1, tilt, 40 mm, 56 mm, {mm} mm, 60 deg)");
        assert_eq!(mm(&horn(30)), rack.arm_mm);
        let err = eval(&horn(12)).unwrap_err();
        assert!(err.to_string().contains("The largest lock it can reach is"));
        assert!(matches!(
            Why::of(&err),
            Some(Why::LockTooLarge { largest }) if largest.parse::<f64>().is_ok()
        ));
        let err = eval(&of_rack("0 deg")).unwrap_err();
        let smallest = "1".to_string();
        assert_eq!(Why::of(&err), Some(Why::LockTooSmall { smallest }));
        let err = eval("rack_arm(208 mm, 379 mm, 1, tilt, 40 mm, 560 mm)").unwrap_err();
        assert_eq!(Why::of(&err), Some(Why::NoSteering));
        // Too few values, too many and wrong units are said.
        for source in [
            "rack_arm(208 mm)",
            "rack_arm(208 mm, 379 mm, 1, tilt, 40 mm, 56 mm, 12 mm)",
            "rack_arm(208 mm, 379 mm, 1 mm, tilt, 40 mm, 56 mm)",
            "rocker_arm(208 mm, 379 mm, 1, tilt, 40 mm, 20 mm)",
        ] {
            let err = eval(source).unwrap_err();
            assert!(
                matches!(err, Error::WrongArguments { .. }),
                "{source}: {err}"
            );
        }
        // An older project may have a parameter of that name.
        let expr = parse("rack_arm * 2").unwrap();
        assert!(expr.names().contains("rack_arm"));
        assert_eq!(crate::params::check_name("rack_arm"), Ok(()));
    }

    #[test]
    fn errors_say_what_and_where() {
        assert_eq!(
            eval("2 * wal"),
            Err(Error::UnknownName { name: "wal".into() })
        );
        assert!(matches!(eval("1 mm / 0"), Err(Error::DivisionByZero)));
        assert!(matches!(eval("0 ^ -1"), Err(Error::DivisionByZero)));
        let Err(Error::Parse { at, .. }) = parse("3 mm +") else {
            panic!("expected a parse error")
        };
        assert_eq!(at, 6);
        let Err(Error::Parse { at, message }) = parse("3 wall") else {
            panic!()
        };
        assert_eq!(at, 2);
        assert!(message.contains("unexpected name"), "{message}");
        assert!(matches!(parse("mm * 2"), Err(Error::Parse { .. })));
        assert!(matches!(parse("sin + 1"), Err(Error::Parse { .. })));
        assert!(matches!(parse("foo(1)"), Err(Error::Parse { .. })));
        assert!(matches!(parse("1 mm ^ 1.5"), Err(Error::Parse { .. })));
        assert!(matches!(parse("1 $ 2"), Err(Error::Parse { at: 2, .. })));
        assert!(matches!(parse("(1 mm"), Err(Error::Parse { .. })));
        assert!(matches!(parse("1.2.3"), Err(Error::Parse { .. })));
        assert!(matches!(eval("1e308 * 10"), Err(Error::NotFinite)));
    }

    #[test]
    fn names_lists_every_parameter_once() {
        let names: Vec<String> = parse("max(wall, wall * 2) + base_t / scale")
            .unwrap()
            .names()
            .into_iter()
            .collect();
        assert_eq!(names, ["base_t", "scale", "wall"]);
    }

    #[test]
    fn renaming_changes_the_name_and_nothing_else() {
        let to = |source: &str| renamed(source, "wall", "rim_t").unwrap();
        assert_eq!(to("wall"), "rim_t");
        assert_eq!(
            to("max( wall,wall*2 ) + 3 mm"),
            "max( rim_t,rim_t*2 ) + 3 mm"
        );
        // Only whole names, never a function or a unit.
        assert_eq!(to("wall_2 + base_wall"), "wall_2 + base_wall");
        assert_eq!(
            renamed("min(1 mm, min_t)", "min", "x").unwrap(),
            "min(1 mm, min_t)"
        );
        assert_eq!(to("-wall / 2"), "-rim_t / 2");
        assert!(renamed("wall $", "wall", "rim_t").is_err());
    }

    /// F-107: a number typed for a length or an angle gets its unit, and says
    /// the same as before.
    #[test]
    fn a_plain_number_takes_the_unit_of_what_it_is_for() {
        let length = |source: &str| with_unit(source, Dimension::LENGTH);
        for (typed, stored) in [
            ("0.3", "0.3 mm"),
            (" 40 ", "40 mm"),
            ("-2.5", "-2.5 mm"),
            ("1e2", "1e2 mm"),
            ("0", "0 mm"),
            ("3 * 2", "3 * 2 mm"),
            ("1 / 2", "(1 / 2) * 1 mm"),
            ("3 + 2", "(3 + 2) * 1 mm"),
            ("(5)", "((5)) * 1 mm"),
            ("max(3, 4)", "(max(3, 4)) * 1 mm"),
        ] {
            assert_eq!(length(typed).as_deref(), Some(stored));
            let (typed, stored) = (eval(typed).unwrap(), eval(stored).unwrap());
            assert_eq!(stored, Quantity::length_mm(typed.value));
        }
        assert_eq!(with_unit("45", Dimension::ANGLE).as_deref(), Some("45 deg"));
        // It has a unit, uses a parameter, or says nothing.
        for kept in ["3 mm", "45 deg", "3 mm / 1 mm * wall", "scale", "2 *", ""] {
            assert_eq!(length(kept), None, "{kept}");
        }
        assert_eq!(length("scale * 2"), None);
        // A plain number stays one, and nothing else is typed as a number.
        assert_eq!(with_unit("3", Dimension::NONE), None);
        assert_eq!(with_unit("3", Dimension::AREA), None);
    }

    #[test]
    fn the_same_input_gives_the_same_bits() {
        let a = eval("3400 mm / scale * sin(tilt) + sqrt(2 mm * 3 mm)").unwrap();
        let b = eval("3400 mm / scale * sin(tilt) + sqrt(2 mm * 3 mm)").unwrap();
        assert_eq!(a.value.to_bits(), b.value.to_bits());
    }
}
