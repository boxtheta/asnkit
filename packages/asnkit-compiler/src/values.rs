// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! Whether a value is of a type (X.680), as far as the compiler can be
//! sure of it: the check of the defaults of members, of value
//! assignments, of the numbers of named numbers, named bits and
//! enumerations given by reference, of the single values of constraints,
//! and of the settings of information objects and the defaults of their
//! classes (`information.rs`), which all share it.
//!
//! A value is judged by the type it is written for, followed through
//! references, tags and constraints to the built-in type it is. A value
//! by reference is judged by the type of the value it refers to, and then
//! by the type it is written for: `TRUE` of a `BOOLEAN` is not a value of
//! an `INTEGER`, however it is named.
//!
//! What the compiler can not follow is not judged, and is told as such
//! (`Problem::Unresolved` and `Problem::Imported`), not as a value that
//! is not of its type: a type given actual parameters, a dummy parameter,
//! a name imported from a module that is not given, a value the parser
//! did not read. A value outside a constraint is not of its type only
//! where the constraint is told in full: single values, ranges and `SIZE`
//! of a root that is not extensible, of the type and of the types it
//! refers to. Any other constraint is not looked at.

use crate::Warning;
use crate::ast::{
    self, Body, Constraint, Element, ElementSet, EnumItem, MemberItem, Module, NamedNumber, Type,
    Value,
};
use crate::compile::{CHARACTER_STRING, is_builtin_type_name, is_restricted_string_type};
use crate::lookup::{Found, Lookup, Section};
use num_bigint::BigInt;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Why a value is not taken.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Problem {
    /// The value, as told, is surely not one of its type, for the reason
    /// told after it, as `is not a value of INTEGER`.
    NotOfType(String, String),
    /// The compiler does not read it, or what it is of, for the reason
    /// told: it is valid, and not checked, which is told as a `NotRead`.
    Unresolved(String),
    /// The compiler does not follow what it is of here, for the reason
    /// told, as a dummy parameter, which is checked once it is given one,
    /// or a name that is not found, which is an error of its own.
    Unfollowed(String),
    /// A name in it, or in its type, is imported from the module told,
    /// which is not given; the reason is told first.
    Imported(String, String),
    /// It meets a limit of the compiler, which is told.
    Limit(String),
    /// It is a constraint that no runtime enforces, a limit of asnkit,
    /// for the reason told.
    NotEnforced(String),
    /// It is a constraint that no runtime checks, as it is not visible to
    /// PER, for the reason told, as a single value of a type that is not
    /// an INTEGER: told as a `NotRead` once for each member it is of, with
    /// what the schemas of `asnkitcc schema` have of it.
    Unchecked(String, Carried),
}

/// What the schemas of `asnkitcc schema` have of a constraint that no
/// runtime checks, which a compiled specification has for them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Carried {
    Nothing,
    /// A single value of a restricted character string type.
    SingleValues,
    /// A single value or a range of a REAL.
    RealValues,
    /// A `WITH COMPONENTS` of a REAL, of the type itself, of which they
    /// have what values it may have.
    RealComponents,
}

/// A value of a type, with values by reference followed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Typed {
    Boolean(bool),
    Integer(BigInt),
    /// The identifier of an item of an ENUMERATED.
    Enumerated(String),
    /// A value of a restricted character string type.
    Text(String),
    Null,
    /// A value of any other type, as the syntax tree has it.
    Other(Value),
}

/// What a type is, once references are followed: the built-in type, with
/// what of it a value is judged by.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Kind<'a> {
    Boolean,
    Integer(&'a [NamedNumber]),
    Enumerated(&'a [EnumItem]),
    Real,
    BitString(&'a [NamedNumber]),
    OctetString,
    Null,
    ObjectIdentifier,
    RelativeOid,
    /// A restricted character string type, by its name.
    Text(&'a str),
    /// A time type, or `ObjectDescriptor`, of which values are strings
    /// that are not looked into.
    Time(&'a str),
    Sequence(&'a [MemberItem]),
    Set(&'a [MemberItem]),
    Choice(&'a [MemberItem]),
    SequenceOf(&'a Type, Option<&'a str>),
    SetOf(&'a Type, Option<&'a str>),
    /// `EXTERNAL`, `EMBEDDED PDV` or `CHARACTER STRING`, of which values
    /// are in braces and are not looked into.
    Structured(&'a str),
    /// An open type or, if `true`, an `ANY`, which takes any value.
    Open(bool),
}

impl Kind<'_> {
    /// The name of the built-in type, as a message tells it.
    pub(crate) fn name(&self) -> &str {
        match self {
            Kind::Boolean => "BOOLEAN",
            Kind::Integer(_) => "INTEGER",
            Kind::Enumerated(_) => "ENUMERATED",
            Kind::Real => "REAL",
            Kind::BitString(_) => "BIT STRING",
            Kind::OctetString => "OCTET STRING",
            Kind::Null => "NULL",
            Kind::ObjectIdentifier => "OBJECT IDENTIFIER",
            Kind::RelativeOid => "RELATIVE-OID",
            Kind::Text(name) | Kind::Time(name) | Kind::Structured(name) => name,
            Kind::Sequence(_) => "SEQUENCE",
            Kind::Set(_) => "SET",
            Kind::Choice(_) => "CHOICE",
            Kind::SequenceOf(..) => "SEQUENCE OF",
            Kind::SetOf(..) => "SET OF",
            Kind::Open(_) => "an open type",
        }
    }

    /// Values of two kinds of the same family may be values of the same
    /// type; of two families, never. The character string types and the
    /// time types are one family, as their values are strings that map to
    /// one another (X.680 B.5), and an open type is of every family.
    fn family(&self) -> Option<&str> {
        match self {
            Kind::Text(_) | Kind::Time(_) => Some("string"),
            Kind::Open(_) => None,
            Kind::Structured(name) => Some(name),
            other => Some(other.name()),
        }
    }

    /// Whether its values have a size (X.680 51.5.2), which the compiler
    /// can tell.
    fn is_sized(&self) -> bool {
        match self {
            Kind::BitString(named) => named.is_empty(),
            Kind::OctetString | Kind::SequenceOf(..) | Kind::SetOf(..) => true,
            Kind::Text(name) => counts_characters(name),
            _ => false,
        }
    }
}

/// The restricted character string types of which the compiler can tell
/// the characters of a string, and so its size.
fn counts_characters(name: &str) -> bool {
    matches!(
        name,
        "IA5String"
            | "VisibleString"
            | "ISO646String"
            | "PrintableString"
            | "NumericString"
            | "UTF8String"
            | "BMPString"
            | "UniversalString"
    )
}

/// Whether a character is of a restricted character string type, or
/// `None` if the compiler does not tell (X.680 41).
fn is_character_of(name: &str, c: char) -> Option<bool> {
    let code = c as u32;

    Some(match name {
        "NumericString" => c.is_ascii_digit() || c == ' ',
        "PrintableString" => c.is_ascii_alphanumeric() || " '()+,-./:=?".contains(c),
        "IA5String" => code < 128,
        "VisibleString" | "ISO646String" => (32..127).contains(&code),
        "BMPString" => code < 0x10000,
        "UTF8String" | "UniversalString" => true,
        _ => return None,
    })
}

/// The kind of a built-in type, by its name, or `None` if the compiler
/// does not read it.
fn builtin_kind(name: &str) -> Option<Kind<'_>> {
    Some(match name {
        "BOOLEAN" => Kind::Boolean,
        "INTEGER" => Kind::Integer(&[]),
        "REAL" => Kind::Real,
        "BIT STRING" => Kind::BitString(&[]),
        "OCTET STRING" => Kind::OctetString,
        "NULL" => Kind::Null,
        "OBJECT IDENTIFIER" => Kind::ObjectIdentifier,
        "RELATIVE-OID" => Kind::RelativeOid,
        name if is_restricted_string_type(name) => Kind::Text(name),
        "UTCTime" | "GeneralizedTime" | "DATE" | "TIME-OF-DAY" | "DATE-TIME" | "DURATION"
        | "TIME" | "ObjectDescriptor" => Kind::Time(name),
        "EXTERNAL" | "EMBEDDED PDV" | "CHARACTER STRING" => Kind::Structured(name),
        "ANY" => Kind::Open(true),
        "OpenType" => Kind::Open(false),
        _ => return None,
    })
}

/// Integers, as ranges, of which a bound that is `None` is none.
#[derive(Debug, Clone, PartialEq)]
struct Ints(Vec<(Option<BigInt>, Option<BigInt>)>);

impl Ints {
    fn one(number: BigInt) -> Ints {
        Ints(vec![(Some(number.clone()), Some(number))])
    }

    /// The same integers as ranges in order, none of which overlap or
    /// touch, so that a set has no more ranges than bounds were written.
    fn normalised(mut ranges: Vec<(Option<BigInt>, Option<BigInt>)>) -> Ints {
        ranges.retain(|(lower, upper)| match (lower, upper) {
            (Some(lower), Some(upper)) => lower <= upper,
            _ => true,
        });
        // No lower bound sorts first.
        ranges.sort_by(|(a, _), (b, _)| match (a, b) {
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Less,
            (Some(_), None) => std::cmp::Ordering::Greater,
            (Some(a), Some(b)) => a.cmp(b),
        });

        let mut merged: Vec<(Option<BigInt>, Option<BigInt>)> = Vec::with_capacity(ranges.len());

        for (lower, upper) in ranges {
            if let Some((_, last_upper)) = merged.last_mut() {
                // The last has no upper bound, or reaches this one.
                let touches = match (&*last_upper, &lower) {
                    (None, _) | (_, None) => true,
                    (Some(last), Some(lower)) => lower <= &(last + 1),
                };

                if touches {
                    *last_upper = match (last_upper.take(), upper) {
                        (Some(a), Some(b)) => Some(a.max(b)),
                        _ => None,
                    };

                    continue;
                }
            }

            merged.push((lower, upper));
        }

        Ints(merged)
    }

    fn contains(&self, number: &BigInt) -> bool {
        self.0.iter().any(|(lower, upper)| {
            lower.as_ref().is_none_or(|lower| lower <= number)
                && upper.as_ref().is_none_or(|upper| number <= upper)
        })
    }

    /// The integers of both: of two sets in order, in a pass over each.
    fn intersection(&self, other: &Ints) -> Ints {
        let mut ranges = Vec::new();
        let (mut a, mut b) = (0, 0);

        while a < self.0.len() && b < other.0.len() {
            let (a_lower, a_upper) = &self.0[a];
            let (b_lower, b_upper) = &other.0[b];
            let lower = match (a_lower, b_lower) {
                (Some(x), Some(y)) => Some(x.max(y).clone()),
                (x, y) => x.clone().or(y.clone()),
            };
            let upper = match (a_upper, b_upper) {
                (Some(x), Some(y)) => Some(x.min(y).clone()),
                (x, y) => x.clone().or(y.clone()),
            };

            ranges.push((lower, upper));

            // The one that ends first is done with.
            match (a_upper, b_upper) {
                (None, None) => break,
                (None, _) => b += 1,
                (_, None) => a += 1,
                (Some(x), Some(y)) if x <= y => a += 1,
                _ => b += 1,
            }
        }

        Ints::normalised(ranges)
    }

    /// The integers of `self` that are not of `other`.
    fn difference(&self, other: &Ints) -> Ints {
        // The integers that are not of `other`, between its ranges.
        let mut outside = Vec::new();
        let mut from: Option<Option<BigInt>> = Some(None);

        for (lower, upper) in &other.0 {
            if let (Some(start), Some(lower)) = (&from, lower) {
                outside.push((start.clone(), Some(lower - 1)));
            }

            from = upper.as_ref().map(|upper| Some(upper + 1));
        }

        if let Some(start) = from {
            outside.push((start, None));
        }

        self.intersection(&Ints::normalised(outside))
    }
}

/// All the integers.
fn all_ints() -> Ints {
    Ints(vec![(None, None)])
}

/// A single value of a constraint, as a value of its type is compared
/// with it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Single {
    Boolean(bool),
    Text(String),
    Item(String),
}

/// What the constraints of a type, and of the types it refers to, surely
/// permit: `None` where they tell nothing the compiler can be sure of.
#[derive(Debug, Clone, Default)]
struct Sure {
    ints: Option<Ints>,
    sizes: Option<Ints>,
    singles: Option<Vec<Single>>,
    /// Of a REAL, the ranges of each constraint, of all of which a value
    /// is in one.
    reals: Vec<Reals>,
    /// Of a restricted character string type, the characters its `FROM`
    /// surely permits all those of, as ranges of code points.
    alphabet: Option<Vec<(u32, u32)>>,
    /// The forms of the constraints a value is not checked against, as
    /// `PATTERN`, which a value that is otherwise of the type is told as
    /// not read for.
    unchecked: Vec<&'static str>,
}

/// Ranges of real numbers, of which a bound that is `None` is none, and
/// one that is `true` is open.
type Reals = Vec<(Option<(Real, bool)>, Option<(Real, bool)>)>;

/// A real number held exactly: an infinity, or a mantissa, of the sign of
/// the number, times a power of two and a power of five, so that one of
/// base 2 or 10 of any exponent, and one written in decimal, are what
/// they are, and not the double nearest them; or minus zero, which is
/// less than zero, or NOT-A-NUMBER, which is greater than any other
/// (X.680 51.4.2 NOTE). A `Finite` of mantissa 0 is plus zero.
#[derive(Debug, Clone, PartialEq)]
enum Real {
    MinusInfinity,
    Finite {
        mantissa: BigInt,
        twos: BigInt,
        fives: BigInt,
    },
    MinusZero,
    PlusInfinity,
    NotANumber,
}

/// How many bits a number is worked out to at most, to compare two real
/// numbers that are near each other: 2^20, a number of 315 653 decimal
/// digits.
const REAL_BITS: f64 = 1_048_576.0;

impl Real {
    /// A number as written in decimal, as a `Number` has it.
    fn decimal(text: &str) -> Option<Real> {
        let (mantissa, exponent) = match text.find(['e', 'E']) {
            Some(at) => (&text[..at], text[at + 1..].parse::<BigInt>().ok()?),
            None => (text, BigInt::ZERO),
        };
        let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let digits: BigInt = format!("{integer}{fraction}").parse().ok()?;
        let power = exponent - BigInt::from(fraction.len());

        Some(Real::Finite {
            mantissa: digits,
            twos: power.clone(),
            fives: power,
        })
    }

    /// Where `self` is beside `other`, or `None` if they are too near each
    /// other and too far from 1 to tell in `REAL_BITS`.
    fn compare(&self, other: &Real) -> Option<std::cmp::Ordering> {
        use std::cmp::Ordering;

        let (
            Real::Finite {
                mantissa: m1,
                twos: t1,
                fives: f1,
            },
            Real::Finite {
                mantissa: m2,
                twos: t2,
                fives: f2,
            },
        ) = (self, other)
        else {
            // Minus zero is between the negative numbers and plus zero.
            let rank = |real: &Real| match real {
                Real::MinusInfinity => 0,
                Real::Finite { mantissa, .. } if mantissa.sign() == num_bigint::Sign::Minus => 1,
                Real::MinusZero => 2,
                Real::Finite { .. } => 3,
                Real::PlusInfinity => 4,
                Real::NotANumber => 5,
            };

            return Some(rank(self).cmp(&rank(other)));
        };

        let signs = m1.sign().cmp(&m2.sign());

        if signs != Ordering::Equal || m1.sign() == num_bigint::Sign::NoSign {
            return Some(signs);
        }

        // The magnitudes, over the powers of two and five they have both.
        let twos = t1.min(t2);
        let fives = f1.min(f2);
        let (a2, a5) = (
            i64::try_from(t1 - twos).ok()?,
            i64::try_from(f1 - fives).ok()?,
        );
        let (b2, b5) = (
            i64::try_from(t2 - twos).ok()?,
            i64::try_from(f2 - fives).ok()?,
        );
        let bits = |mantissa: &BigInt, two: i64, five: i64| {
            mantissa.bits() as f64 + two as f64 + five as f64 * 5f64.log2()
        };
        let (left, right) = (bits(m1, a2, a5), bits(m2, b2, b5));
        let magnitudes = if left > right + 2.0 {
            Ordering::Greater
        } else if right > left + 2.0 {
            Ordering::Less
        } else if left.max(right) > REAL_BITS {
            return None;
        } else {
            let exact = |mantissa: &BigInt, two: i64, five: i64| {
                mantissa.magnitude().clone()
                    * num_bigint::BigUint::from(2u8).pow(two as u32)
                    * num_bigint::BigUint::from(5u8).pow(five as u32)
            };

            exact(m1, a2, a5).cmp(&exact(m2, b2, b5))
        };

        Some(match m1.sign() {
            num_bigint::Sign::Minus => magnitudes.reverse(),
            _ => magnitudes,
        })
    }
}

/// A real number as written, if it is told by itself: a number, of which
/// `-0` is minus zero (X.680 21.6 NOTE), a special value, or the mantissa,
/// base and exponent of a SEQUENCE.
fn real_of(value: &Value) -> Option<Real> {
    match value {
        Value::Number(number) => {
            let text = number.to_string();
            let real = Real::decimal(&text)?;

            Some(match &real {
                Real::Finite { mantissa, .. }
                    if text.starts_with('-') && mantissa.sign() == num_bigint::Sign::NoSign =>
                {
                    Real::MinusZero
                }
                _ => real,
            })
        }
        Value::PlusInfinity => Some(Real::PlusInfinity),
        Value::MinusInfinity => Some(Real::MinusInfinity),
        Value::NotANumber => Some(Real::NotANumber),
        Value::SequenceValue(members) => {
            let member = |name: &str| {
                members
                    .iter()
                    .find(|(n, _)| n == name)
                    .and_then(|(_, value)| match value {
                        Value::Number(number) => integer_of(number),
                        _ => None,
                    })
            };
            let mantissa = member("mantissa")?;
            let exponent = member("exponent")?;
            let fives = match u8::try_from(member("base")?).ok()? {
                2 => BigInt::ZERO,
                10 => exponent.clone(),
                _ => return None,
            };

            Some(Real::Finite {
                mantissa,
                twos: exponent,
                fives,
            })
        }
        _ => None,
    }
}

fn intersect(a: Option<Ints>, b: Option<Ints>) -> Option<Ints> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.intersection(&b)),
        (a, b) => a.or(b),
    }
}

/// A type, with references followed: what it is, the module its parts
/// are found in, and what its constraints surely permit.
#[derive(Debug, Clone)]
pub(crate) struct Chain<'a> {
    pub(crate) kind: Kind<'a>,
    module: usize,
    sure: Sure,
    /// The inner subtyping of its constraints, `WITH COMPONENT` and `WITH
    /// COMPONENTS`, that each value surely satisfies, with the module the
    /// names in each are found in.
    inner: Vec<(&'a Element, usize)>,
}

/// The arcs of an OBJECT IDENTIFIER from the root, as far as a check
/// needs them: the first three, beneath which X.660 names no arc, and how
/// many there are.
#[derive(Debug, Clone, Default)]
struct Arcs {
    head: Vec<BigInt>,
    count: usize,
}

impl Arcs {
    fn push(&mut self, arc: BigInt) {
        if self.head.len() < 3 {
            self.head.push(arc);
        }

        self.count += 1;
    }

    /// Those of `other` after these.
    fn extend(&mut self, other: &Arcs) {
        for arc in &other.head {
            if self.head.len() < 3 {
                self.head.push(arc.clone());
            }
        }

        self.count += other.count;
    }

    /// The arcs, if they are all held: X.660 names arcs only beneath them.
    fn path(&self) -> Option<&[BigInt]> {
        (self.count == self.head.len()).then_some(&self.head)
    }
}

/// The arcs of a value of an OBJECT IDENTIFIER, if they are known.
type KnownArcs = Option<Rc<Arcs>>;

/// Where a way of integers ends: at a number, at a name passed already on
/// it, with the names on it, or where the compiler can not tell.
#[derive(Clone)]
enum Walk {
    Number(BigInt),
    Cycle(Vec<String>),
    Unknown,
}

/// A step from a type to the one it is.
enum Step<'a> {
    Next(&'a Type, usize),
    End(Kind<'a>),
}

/// Whether a number of the syntax tree is a real number, which is
/// written with a point or an exponent.
pub(crate) fn is_real(number: &serde_json::Number) -> bool {
    number.to_string().contains(['.', 'e', 'E'])
}

fn integer_of(number: &serde_json::Number) -> Option<BigInt> {
    if is_real(number) {
        return None;
    }

    number.to_string().parse().ok()
}

/// A value as a person writes it, as a message tells it.
pub(crate) fn notation(value: &Value) -> String {
    let components = |items: &[Value]| {
        items.iter().all(|item| {
            matches!(
                item,
                Value::Number(_) | Value::Identifier(_) | Value::NamedValue(..)
            )
        })
    };
    // Items in braces, as many as `QUOTED` characters hold, and how many
    // more there are.
    let braced = |items: Vec<String>, total: usize, separator: &str| {
        let mut text = String::from("{ ");
        let mut told = 0;

        for item in items {
            if told > 0 && text.len() + item.len() > QUOTED {
                break;
            }

            if told > 0 {
                text.push_str(separator);
            }

            text.push_str(&item);
            told += 1;
        }

        if told < total {
            text.push_str(&format!("{separator}... and {} more", total - told));
        }

        text.push_str(" }");
        text
    };
    // Of many items, the first that may be told: what is not is not
    // written either.
    let first = |items: &[Value]| items.len().min(QUOTED / 2);

    match value {
        Value::Number(number) => number.to_string(),
        Value::Bool(true) => "TRUE".to_string(),
        Value::Bool(false) => "FALSE".to_string(),
        Value::Str(text) => quoted_text(text),
        Value::Identifier(name) => name.clone(),
        Value::BinaryString(bits) => format!("'{}'B", shortened(bits)),
        Value::HexString(digits) => format!("'{}'H", shortened(&digits.to_uppercase())),
        Value::Null => "NULL".to_string(),
        Value::PlusInfinity => "PLUS-INFINITY".to_string(),
        Value::MinusInfinity => "MINUS-INFINITY".to_string(),
        Value::NotANumber => "NOT-A-NUMBER".to_string(),
        Value::List(items) if items.is_empty() => "{ }".to_string(),
        Value::List(items) if components(items) => {
            let told: Vec<String> = items[..first(items)]
                .iter()
                .map(|item| match item {
                    Value::NamedValue(name, number) => format!("{name}({})", notation(number)),
                    other => notation(other),
                })
                .collect();

            braced(told, items.len(), " ")
        }
        Value::List(items) => {
            let told: Vec<String> = items[..first(items)].iter().map(notation).collect();

            braced(told, items.len(), ", ")
        }
        Value::NamedValue(name, value) => format!("{name} : {}", notation(value)),
        Value::SequenceValue(members) => {
            let shown = members.len().min(QUOTED / 2);
            let told: Vec<String> = members[..shown]
                .iter()
                .map(|(name, value)| format!("{name} {}", notation(value)))
                .collect();

            braced(told, members.len(), ", ")
        }
        _ => "a value".to_string(),
    }
}

/// How many characters of a value a message quotes, about: what is
/// beyond is told by how much there is.
const QUOTED: usize = 120;

/// A text as a value is written, quoted, of `QUOTED` characters at most.
fn quoted_text(text: &str) -> String {
    format!("\"{}\"", shortened(&text.replace('"', "\"\"")))
}

/// The first `QUOTED` characters of a text, and how many more there are.
fn shortened(text: &str) -> String {
    let count = text.chars().count();

    match count > QUOTED {
        true => format!(
            "{}... and {} more characters",
            text.chars().take(QUOTED).collect::<String>(),
            count - QUOTED
        ),
        false => text.to_string(),
    }
}

/// A value by reference that is defined by itself, through the values
/// told, which is not a value.
pub(crate) fn defined_by_itself(way: &[String]) -> Problem {
    // The last is one before it again, or one being resolved.
    let through = match way.len() {
        0..=2 => &[][..],
        len => &way[1..len - 1],
    };
    let through = match listed(through) {
        listed if listed.is_empty() => String::new(),
        listed => format!(", through {listed}"),
    };

    Problem::NotOfType(
        format!("'{}'", way[0]),
        format!("{DEFINED_BY_ITSELF}{through}, and is not a value"),
    )
}

/// The problem of the value at `start` of a cycle of values that each
/// name the next, the last naming the first: it is defined by itself,
/// through the others, of which the first are told.
fn cycle_problem(cycle: &[String], start: usize) -> Problem {
    let others: Vec<String> = (1..cycle.len())
        .take(LISTED + 1)
        .map(|k| cycle[(start + k) % cycle.len()].clone())
        .collect();
    let through = match cycle.len() > LISTED + 1 {
        true => format!(
            ", through {} and {} more",
            listed(&others[..LISTED]).replace(" and ", ", "),
            cycle.len() - 1 - LISTED
        ),
        false if others.is_empty() => String::new(),
        false => format!(", through {}", listed(&others)),
    };

    Problem::NotOfType(
        format!("'{}'", cycle[start]),
        format!("{DEFINED_BY_ITSELF}{through}, and is not a value"),
    )
}

/// How a message tells that a value is defined by itself.
const DEFINED_BY_ITSELF: &str = "is defined by itself";

/// How many warnings of a limit are told; of the others, how many.
const SHOWN: usize = 5;

/// How the key of a constraint no runtime checks, which is told once for
/// each member, begins in `Values::told_once`.
const UNCHECKED: &str = "unchecked ";

/// How many names a message lists, before it tells how many more there
/// are.
const LISTED: usize = 5;

/// Names, quoted, as a message lists them: the first `LISTED`, and how
/// many more there are.
fn listed(names: &[String]) -> String {
    let quoted: Vec<String> = names
        .iter()
        .take(LISTED)
        .map(|name| format!("'{name}'"))
        .collect();

    match (quoted.as_slice(), names.len() > LISTED) {
        ([], _) => String::new(),
        (_, true) => format!("{} and {} more", quoted.join(", "), names.len() - LISTED),
        ([one], false) => one.clone(),
        ([first @ .., last], false) => format!("{} and {last}", first.join(", ")),
    }
}

/// A problem of a value told with the value by reference it was written
/// as, if any: `'x' (1.5)` for a value `x` of which the value is 1.5,
/// however many values are on the way to it, told once.
fn as_written(problem: Problem, first: Option<&str>) -> Problem {
    let (Problem::NotOfType(value, why), Some(first)) = (&problem, first) else {
        return problem;
    };

    if why.starts_with(DEFINED_BY_ITSELF) || *value == format!("'{first}'") {
        return problem;
    }

    // What the value that was named is, as told already.
    let value = match value
        .strip_prefix('\'')
        .and_then(|rest| rest.split_once("' ("))
    {
        Some((_, inner)) if value.ends_with(')') => inner[..inner.len() - 1].to_string(),
        _ => value.clone(),
    };

    Problem::NotOfType(format!("'{first}' ({value})"), why.clone())
}

/// How many characters of why a value is not of its type are told, of
/// a value in values in values: the first and the last half of them.
const WHY: usize = 2000;

/// Why a value is not of its type, with its middle left out if it is
/// longer than `WHY`, as of a value in many others, each of which tells
/// the next: each is told in no more, however many there are.
fn elided(why: String) -> String {
    let count = why.chars().count();

    if count <= WHY {
        return why;
    }

    let first: String = why.chars().take(WHY / 2).collect();
    let last: String = why.chars().skip(count - WHY / 2).collect();

    format!("{first} ... {last}")
}

/// The type of a type as a message tells it: its name, and the built-in
/// type it is if it is a reference.
pub(crate) fn type_description(written: &Type, kind: &Kind) -> String {
    match &written.body {
        Body::Referenced(name) if !is_builtin_type_name(name) => {
            format!("'{name}' ({})", kind.name())
        }
        _ => kind.name().to_string(),
    }
}

/// The members of a SEQUENCE, a SET or a CHOICE, with the groups and
/// `COMPONENTS OF` opened, each with whether it is an extension addition
/// and the module it is written in, where the names in its type are
/// found, or `None` if a type of `COMPONENTS OF` is not followed.
type Members<'a> = Vec<(&'a ast::Member, bool, usize)>;

/// The members of a type, and the place of each by its name.
type MemberIndex<'a> = (Members<'a>, HashMap<&'a str, usize>);

/// `Values::member_index()` of each type worked out, by its members and
/// its module.
type MemberIndexes<'a> = RefCell<HashMap<(usize, usize), Option<Rc<MemberIndex<'a>>>>>;

/// The members each `WITH COMPONENTS` makes present, by it and the
/// members of its type.
type RequiredComponents<'a> = RefCell<HashMap<(usize, usize), Rc<Vec<&'a str>>>>;

/// The components of a `WITH COMPONENTS`, by their names.
type NamedComponents<'a> = Rc<HashMap<&'a str, &'a ast::NamedConstraint>>;

/// A type followed to what it is, or why it is not.
type Followed<'a> = Result<Rc<Chain<'a>>, Problem>;

/// Checks values against the types they are written for.
pub(crate) struct Values<'a> {
    modules: &'a [Module],
    pub(crate) lookup: Lookup,
    /// The types followed already, by where they are and their module.
    chains: RefCell<HashMap<(usize, usize), Followed<'a>>>,
    /// The types being followed, of which what is in them is not
    /// followed again.
    following: RefCell<HashSet<(usize, usize)>>,
    /// Whether the chains of the contained subtypes of a type are being
    /// worked out ahead of it (`prepare()`).
    preparing: std::cell::Cell<bool>,
    /// How many chains are being worked out, one in another, and the most
    /// there have been.
    chain_depth: std::cell::Cell<(usize, usize)>,
    /// `member_index()` of each type, by its members and its module.
    member_indexes: MemberIndexes<'a>,
    /// `named_components()` of each `WITH COMPONENTS`.
    named_components: RefCell<HashMap<usize, NamedComponents<'a>>>,
    /// The members each `WITH COMPONENTS` makes present, by it and the
    /// members of its type.
    required_components: RequiredComponents<'a>,
    /// The kinds of the types followed already, as `chains`.
    kinds: RefCell<HashMap<(usize, usize), Option<KindAt<'a>>>>,
    /// The value assignments resolved already, each as a value of its
    /// own type, by module and place.
    assigned: RefCell<HashMap<(usize, usize), Assigned<'a>>>,
    /// The value assignments being resolved, of which one met again is
    /// defined by itself.
    resolving: RefCell<HashSet<(usize, usize)>>,
    /// How many values, in braces and by reference, are being resolved in
    /// one another.
    depth: std::cell::Cell<usize>,
    /// Where the way of integers from each value assignment passed on one
    /// ends, by module and place, when it ends at a number or where the
    /// compiler can not tell (`integer_walk()`), so that each is followed
    /// once.
    walks: RefCell<HashMap<(usize, usize), Walk>>,
    /// The arcs of each value assignment of an OBJECT IDENTIFIER found,
    /// if they are known (`arcs_of()`).
    arcs: RefCell<HashMap<(usize, usize), KnownArcs>>,
    /// The warnings of the check, and what each was told once for, by its
    /// kind and the assignment or the module not given: where it is, and
    /// how many more there are.
    told: RefCell<Vec<Warning>>,
    told_once: RefCell<ToldOnce>,
    /// How many values met a limit, and what it is.
    limits: RefCell<(usize, String)>,
    /// The whole numbers given as values of a REAL that are not their
    /// double, each once, by the module and the number as written, with
    /// the double.
    reals: RefCell<Vec<(String, String, f64)>>,
    /// How many steps the check has taken: a value on a way of values, a
    /// value read as written, a named number or an item checked. Each is
    /// taken once, which the tests count.
    steps: std::cell::Cell<usize>,
}

/// The kind of a type, and the module its parts are found in.
type KindAt<'a> = (Kind<'a>, usize);

/// A value assignment as a value of its own type, with the type, as
/// `Values::assigned()` gives it.
type Assigned<'a> = Result<(Typed, Rc<Chain<'a>>, String), Problem>;

/// How many values, in braces or by reference, are resolved in one
/// another at most: deeper values are not checked, and that is told.
pub(crate) const VALUE_DEPTH: usize = 256;

/// The dummy parameters of a parameterized assignment, which are not
/// followed: the module it is in, and their names.
pub(crate) type Dummies<'d> = Option<(usize, &'d [String])>;

/// What a warning was told once for, by its kind and the assignment or
/// the module not given: the warning, and how many more there are.
type ToldOnce = HashMap<(&'static str, String), (usize, usize)>;

impl<'a> Values<'a> {
    pub(crate) fn new(modules: &'a [Module]) -> Values<'a> {
        Values {
            modules,
            lookup: Lookup::new(modules),
            chains: RefCell::new(HashMap::new()),
            following: RefCell::new(HashSet::new()),
            preparing: std::cell::Cell::new(false),
            chain_depth: std::cell::Cell::new((0, 0)),
            member_indexes: RefCell::new(HashMap::new()),
            named_components: RefCell::new(HashMap::new()),
            required_components: RefCell::new(HashMap::new()),
            kinds: RefCell::new(HashMap::new()),
            assigned: RefCell::new(HashMap::new()),
            resolving: RefCell::new(HashSet::new()),
            depth: std::cell::Cell::new(0),
            walks: RefCell::new(HashMap::new()),
            arcs: RefCell::new(HashMap::new()),
            steps: std::cell::Cell::new(0),
            told: RefCell::new(Vec::new()),
            told_once: RefCell::new(HashMap::new()),
            limits: RefCell::new((0, String::new())),
            reals: RefCell::new(Vec::new()),
        }
    }

    fn is_dummy(dummies: Dummies, module: usize, name: &str) -> bool {
        dummies.is_some_and(|(at, names)| at == module && names.iter().any(|n| n == name))
    }

    /// The module the names of a type are looked up in: the one it names,
    /// as `Module.Type`, or the one it is written in.
    fn context(&self, type_: &Type, module: usize) -> Result<usize, Problem> {
        match &type_.common.module_name {
            Some(name) => self.lookup.module(name).ok_or_else(|| {
                Problem::Imported(
                    format!("its type is of module '{name}', which is not given"),
                    name.clone(),
                )
            }),
            None => Ok(module),
        }
    }

    /// The step from a type, written in `module`, to the type it refers
    /// to, or to the kind it is.
    fn step(&self, type_: &'a Type, module: usize, dummies: Dummies) -> Result<Step<'a>, Problem> {
        if type_.common.actual_parameters.is_some() {
            return Err(Problem::Unfollowed(
                "its type is given actual parameters, which the compiler does not follow here"
                    .to_string(),
            ));
        }

        Ok(Step::End(match &type_.body {
            Body::Builtin(name) | Body::Referenced(name) if is_builtin_type_name(name) => {
                match builtin_kind(name) {
                    Some(kind) => kind,
                    None => {
                        return Err(Problem::Unresolved(format!(
                            "its type, {name}, is not followed"
                        )));
                    }
                }
            }
            Body::Builtin(name) | Body::Referenced(name) if name.contains('&') => {
                return self.field_step(name, module);
            }
            Body::Builtin(name) | Body::Referenced(name) => {
                if Self::is_dummy(dummies, module, name) {
                    return Err(Problem::Unfollowed(format!(
                        "its type, '{name}', is a dummy parameter"
                    )));
                }

                return match self.lookup.find(module, Section::Type, name) {
                    Found::At(m, t) => {
                        let target = &self.modules[m].types[t].type_;

                        if target.common.parameters.is_some() {
                            return Err(Problem::Unfollowed(format!(
                                "its type, '{name}', is parameterized"
                            )));
                        }

                        Ok(Step::Next(target, m))
                    }
                    Found::Elsewhere(from) => Err(Problem::Imported(
                        format!(
                            "type '{name}' is imported from module '{from}', which is not given"
                        ),
                        from,
                    )),
                    Found::Nowhere => Err(Problem::Unfollowed(format!(
                        "its type, '{name}', is not found"
                    ))),
                };
            }
            Body::Integer(named) => Kind::Integer(named.as_deref().unwrap_or(&[])),
            Body::BitString(named) => Kind::BitString(named.as_deref().unwrap_or(&[])),
            Body::Enumerated(items) => Kind::Enumerated(items),
            Body::Sequence(members) => Kind::Sequence(members),
            Body::Set(members) => Kind::Set(members),
            Body::Choice(members) => Kind::Choice(members),
            Body::SequenceOf(element, name) => Kind::SequenceOf(element, name.as_deref()),
            Body::SetOf(element, name) => Kind::SetOf(element, name.as_deref()),
            Body::AnyDefinedBy(..) => Kind::Open(true),
        }))
    }

    /// The step from the type of a field of a class, `CLASS.&field`.
    fn field_step(&self, name: &str, module: usize) -> Result<Step<'a>, Problem> {
        let unread = || {
            Problem::Unresolved(format!(
                "its type, {name}, is information from objects, which the compiler does not \
                 follow here"
            ))
        };
        let Some((class, field)) = name.split_once(".&") else {
            return Err(unread());
        };

        if class.contains('.') || !class.starts_with(|c: char| c.is_ascii_uppercase()) {
            return Err(unread());
        }

        match self.lookup.find(module, Section::Class, class) {
            Found::At(m, c) => {
                let class = &self.modules[m].object_classes[c];

                if class.parameters.is_some() {
                    return Err(Problem::Unresolved(format!(
                        "its type, {name}, is of a parameterized class"
                    )));
                }

                match class.fields.iter().find(|f| f.name[1..] == *field) {
                    Some(field) if field.kind() == ast::FieldKind::Value => {
                        Ok(Step::Next(&field.type_, m))
                    }
                    Some(field) if field.kind() == ast::FieldKind::Type => {
                        Ok(Step::End(Kind::Open(false)))
                    }
                    _ => Err(Problem::Unfollowed(format!(
                        "its type, {name}, is not a field of values"
                    ))),
                }
            }
            Found::Elsewhere(from) => Err(Problem::Imported(
                format!("class '{class}' is imported from module '{from}', which is not given"),
                from,
            )),
            Found::Nowhere => Err(Problem::Unfollowed(format!(
                "its type, {name}, is not found"
            ))),
        }
    }

    /// A type, written in `module`, followed to what it is, however many
    /// references it takes, each type followed once. The chains of the
    /// types its constraints have as contained subtypes, and theirs, are
    /// worked out first, one after the other (`prepare()`), so that one is
    /// not followed in another however long a way of them is.
    pub(crate) fn chain(
        &self,
        type_: &'a Type,
        module: usize,
        dummies: Dummies,
    ) -> Result<Rc<Chain<'a>>, Problem> {
        if !self.preparing.get() {
            self.preparing.set(true);
            self.prepare(type_, module, dummies);
            self.preparing.set(false);
        }

        self.chain_here(type_, module, dummies)
    }

    /// Works out the chains of the contained subtypes of the constraints
    /// of a type and of the types it refers to, and theirs, those that
    /// others are contained subtypes of after them, with a stack of its
    /// own: each is then found worked out when a constraint names it. The
    /// first type has `dummies`, as `chain()` gives them to it alone.
    fn prepare(&self, type_: &'a Type, module: usize, dummies: Dummies) {
        let key = |type_: &Type, module: usize| (type_ as *const Type as usize, module);
        // Each type, its module, its dummies and if what it needs is on
        // the stack above it.
        let mut stack: Vec<(&'a Type, usize, Dummies, bool)> =
            vec![(type_, module, dummies, false)];
        let mut on_stack: HashSet<(usize, usize)> = HashSet::new();

        while let Some((type_, module, dummies, ready)) = stack.pop() {
            let Ok(context) = self.context(type_, module) else {
                continue;
            };
            let at = key(type_, context);

            if self.chains.borrow().contains_key(&at) {
                continue;
            }

            if ready {
                // The first is worked out by the caller.
                if stack.is_empty() {
                    break;
                }

                let _ = self.chain_here(type_, module, dummies);
                on_stack.remove(&at);

                continue;
            }

            if !on_stack.insert(at) {
                continue;
            }

            stack.push((type_, module, dummies, true));

            for (contained, in_module, first) in self.contained_subtypes(type_, module, dummies) {
                stack.push((
                    contained,
                    in_module,
                    if first { dummies } else { None },
                    false,
                ));
            }
        }
    }

    /// The types that the constraints of a type and of the types it refers
    /// to have as contained subtypes, with the module each is written in,
    /// and if it is in the constraints of the type itself.
    fn contained_subtypes(
        &self,
        type_: &'a Type,
        module: usize,
        dummies: Dummies,
    ) -> Vec<(&'a Type, usize, bool)> {
        fn of_set<'t>(set: &'t ElementSet, found: &mut Vec<&'t Type>) {
            match set {
                ElementSet::Union(sets) | ElementSet::Intersection(sets) => {
                    for set in sets {
                        of_set(set, found);
                    }
                }
                ElementSet::Except(set, exclusions) => {
                    of_set(set, found);
                    of_set(exclusions, found);
                }
                ElementSet::All(exclusions) => of_set(exclusions, found),
                ElementSet::Element(Element::ContainedSubtype { type_, .. }) => found.push(type_),
                ElementSet::Element(
                    Element::Size(constraint) | Element::PermittedAlphabet(constraint),
                ) => of_constraint(constraint, found),
                ElementSet::Element(_) => {}
            }
        }

        fn of_constraint<'t>(constraint: &'t Constraint, found: &mut Vec<&'t Type>) {
            if let Constraint::ElementSetSpecs {
                root, additions, ..
            } = constraint
            {
                of_set(root, found);

                if let Some(additions) = additions {
                    of_set(additions, found);
                }
            }
        }

        let mut found = Vec::new();
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        let (mut current, mut current_module) = (type_, module);

        // A type worked out already has those of what it refers to worked
        // out too.
        while let Ok(context) = self.context(current, current_module) {
            let at = (current as *const Type as usize, context);

            if !seen.insert(at) || self.chains.borrow().contains_key(&at) {
                break;
            }

            let mut types = Vec::new();

            for constraint in current.common.constraints.iter().flatten() {
                of_constraint(constraint, &mut types);
            }

            let first = std::ptr::eq(current, type_);

            found.extend(types.into_iter().map(|t| (t, context, first)));

            let dummies = if first { dummies } else { None };

            match self.step(current, context, dummies) {
                Ok(Step::Next(next, m)) => (current, current_module) = (next, m),
                _ => break,
            }
        }

        found
    }

    /// `chain()`, of which the contained subtypes are worked out.
    fn chain_here(
        &self,
        type_: &'a Type,
        module: usize,
        dummies: Dummies,
    ) -> Result<Rc<Chain<'a>>, Problem> {
        let (depth, deepest) = self.chain_depth.get();

        self.chain_depth.set((depth + 1, deepest.max(depth + 1)));

        let chain = self.chain_followed(type_, module, dummies);
        let (depth, deepest) = self.chain_depth.get();

        self.chain_depth.set((depth - 1, deepest));

        chain
    }

    fn chain_followed(
        &self,
        type_: &'a Type,
        module: usize,
        dummies: Dummies,
    ) -> Result<Rc<Chain<'a>>, Problem> {
        let key = |type_: &Type, module: usize| (type_ as *const Type as usize, module);
        let mut hops: Vec<(&'a Type, usize)> = Vec::new();
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        let (mut current, mut current_module) = (type_, module);
        // What is being followed is not kept, as it is told as not
        // followed only for what is in it.
        let mut keep = true;

        let end: Result<Rc<Chain<'a>>, Problem> = loop {
            let module = match self.context(current, current_module) {
                Ok(module) => module,
                Err(problem) => break Err(problem),
            };
            let at = key(current, module);

            if let Some(found) = self.chains.borrow().get(&at) {
                break found.clone();
            }

            if !seen.insert(at) || self.following.borrow().contains(&at) {
                keep = false;

                break Err(Problem::Unfollowed(
                    "its type is defined by itself".to_string(),
                ));
            }

            hops.push((current, module));

            // Dummy parameters are names of the assignment they are
            // written in, which is the first type.
            let dummies = if hops.len() == 1 { dummies } else { None };

            match self.step(current, module, dummies) {
                Ok(Step::Next(next, m)) => (current, current_module) = (next, m),
                Ok(Step::End(kind)) => {
                    break Ok(Rc::new(Chain {
                        kind,
                        module,
                        sure: Sure::default(),
                        inner: Vec::new(),
                    }));
                }
                Err(problem) => break Err(problem),
            }
        };

        let mut result = end;

        for &(hop, module) in hops.iter().rev() {
            let at = key(hop, module);

            result = match result {
                Ok(chain) => {
                    self.following.borrow_mut().insert(at);

                    // Dummy parameters are names of the first type alone.
                    let dummies = match std::ptr::eq(hop, type_) {
                        true => dummies,
                        false => None,
                    };
                    let constrained = self.constrained(&chain, hop, module, dummies);

                    self.following.borrow_mut().remove(&at);

                    Ok(constrained)
                }
                Err(problem) => Err(problem),
            };

            if keep {
                self.chains.borrow_mut().insert(at, result.clone());
            }
        }

        result
    }

    /// A chain with the constraints of `type_`, written in `module`,
    /// applied to it.
    fn constrained(
        &self,
        chain: &Rc<Chain<'a>>,
        type_: &'a Type,
        module: usize,
        dummies: Dummies,
    ) -> Rc<Chain<'a>> {
        let Some(constraints) = &type_.common.constraints else {
            return chain.clone();
        };

        self.narrowed(chain, constraints, module, dummies)
    }

    /// A chain with `constraints`, written in `module`, applied to it.
    fn narrowed(
        &self,
        chain: &Rc<Chain<'a>>,
        constraints: &'a [Constraint],
        module: usize,
        dummies: Dummies,
    ) -> Rc<Chain<'a>> {
        let mut sure = chain.sure.clone();
        let mut inner = chain.inner.clone();

        for constraint in constraints {
            // Of an extensible constraint, a value outside its root may
            // be one of its type.
            let Constraint::ElementSetSpecs {
                root,
                extensible: false,
                ..
            } = constraint
            else {
                continue;
            };

            if let Kind::Integer(named) = chain.kind {
                sure.ints = intersect(sure.ints, self.ints_of_set(root, named, module, dummies));
            }

            // Of a bit string with named bits too, of which trailing zero
            // bits may be added or taken away (X.680 22.6).
            if chain.kind.is_sized() || matches!(chain.kind, Kind::BitString(_)) {
                sure.sizes = intersect(sure.sizes, self.sizes_of_set(root, module, dummies));
            }

            // The size of a CHARACTER STRING is a number of characters
            // of its character abstract syntax (X.680 51.5.4), which the
            // compiler does not know.
            if matches!(chain.kind, Kind::Structured("CHARACTER STRING"))
                && self.sizes_of_set(root, module, dummies).is_some()
                && !sure.unchecked.contains(&"SIZE")
            {
                sure.unchecked.push("SIZE");
            }

            if matches!(chain.kind, Kind::Real)
                && let Some(reals) = reals_of_set(root)
            {
                sure.reals.push(reals);
            }

            if matches!(
                chain.kind,
                Kind::Boolean | Kind::Text(_) | Kind::Enumerated(_)
            ) && let Some(singles) = self.singles_of_set(root, &chain.kind, module)
            {
                sure.singles = Some(match sure.singles {
                    Some(before) => {
                        let singles: HashSet<Single> = singles.into_iter().collect();

                        before.into_iter().filter(|s| singles.contains(s)).collect()
                    }
                    None => singles,
                });
            }

            if matches!(chain.kind, Kind::Text(_))
                && let Some(alphabet) = alphabet_of_set(root)
            {
                let alphabet = merged(alphabet);

                sure.alphabet = Some(match sure.alphabet {
                    Some(before) => both(&before, &alphabet),
                    None => alphabet,
                });
            }

            // Inner subtyping that each value satisfies, and what is not
            // checked.
            inner_of_set(root, false, module, &mut inner, &mut sure.unchecked);
        }

        Rc::new(Chain {
            sure,
            inner,
            ..(**chain).clone()
        })
    }

    /// The integers a set of a constraint surely has all those of, or
    /// `None` if that is not told.
    fn ints_of_set(
        &self,
        set: &'a ElementSet,
        named: &[NamedNumber],
        module: usize,
        dummies: Dummies,
    ) -> Option<Ints> {
        match set {
            ElementSet::Union(sets) => {
                let mut ranges = Vec::new();

                for set in sets {
                    ranges.extend(self.ints_of_set(set, named, module, dummies)?.0);
                }

                Some(Ints::normalised(ranges))
            }
            // Of an intersection, what each has is a part of.
            ElementSet::Intersection(sets) => sets
                .iter()
                .filter_map(|set| self.ints_of_set(set, named, module, dummies))
                .reduce(|a, b| a.intersection(&b)),
            // Of those of a set, those that its exclusions surely do not
            // all leave out (X.680 51.10).
            ElementSet::Except(set, exclusions) => {
                let all = self.ints_of_set(set, named, module, dummies)?;

                Some(
                    match self.ints_exactly(exclusions, named, module, dummies) {
                        Some(left_out) => all.difference(&left_out),
                        None => all,
                    },
                )
            }
            ElementSet::All(exclusions) => {
                Some(all_ints().difference(&self.ints_exactly(exclusions, named, module, dummies)?))
            }
            ElementSet::Element(Element::Value(Value::Range(lower, upper))) => {
                let lower = self.bound(lower, true, named, module, dummies)?;
                let upper = self.bound(upper, false, named, module, dummies)?;

                Some(Ints::normalised(vec![(lower, upper)]))
            }
            ElementSet::Element(Element::Value(value)) => {
                Some(Ints::one(self.integer(value, named, module, dummies)?))
            }
            // Those that the constraints of the type permit (51.3).
            ElementSet::Element(Element::ContainedSubtype { type_, .. }) => {
                let chain = self.chain(type_, module, dummies).ok()?;

                match chain.kind {
                    Kind::Integer(_) => chain.sure.ints.clone(),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The integers of a set, if they are told in full: single values and
    /// ranges, and their unions, intersections and exclusions.
    fn ints_exactly(
        &self,
        set: &'a ElementSet,
        named: &[NamedNumber],
        module: usize,
        dummies: Dummies,
    ) -> Option<Ints> {
        let exactly = |set: &'a ElementSet| self.ints_exactly(set, named, module, dummies);

        match set {
            ElementSet::Union(sets) => {
                let mut ranges = Vec::new();

                for set in sets {
                    ranges.extend(exactly(set)?.0);
                }

                Some(Ints::normalised(ranges))
            }
            ElementSet::Intersection(sets) => {
                let mut all = all_ints();

                for set in sets {
                    all = all.intersection(&exactly(set)?);
                }

                Some(all)
            }
            ElementSet::Except(set, exclusions) => {
                Some(exactly(set)?.difference(&exactly(exclusions)?))
            }
            ElementSet::All(exclusions) => Some(all_ints().difference(&exactly(exclusions)?)),
            ElementSet::Element(Element::Value(_)) => self.ints_of_set(set, named, module, dummies),
            _ => None,
        }
    }

    fn bound(
        &self,
        value: &Value,
        is_lower: bool,
        named: &[NamedNumber],
        module: usize,
        dummies: Dummies,
    ) -> Option<Option<BigInt>> {
        match value {
            Value::Min | Value::Max => Some(None),
            Value::Excluded(inner) => {
                let bound = self.bound(inner, is_lower, named, module, dummies)?;

                Some(bound.map(|bound| match is_lower {
                    true => bound + 1,
                    false => bound - 1,
                }))
            }
            other => self.integer(other, named, module, dummies).map(Some),
        }
    }

    /// An integer of a constraint or of a named number: a number, a named
    /// number or a value by reference of an INTEGER, followed however long
    /// the way, each value once. Only the kind of the type of each value
    /// on the way is looked at, and not its constraints, which may name
    /// other values in turn: that each value is of its type is checked
    /// with the value itself.
    fn integer(
        &self,
        value: &Value,
        named: &[NamedNumber],
        module: usize,
        dummies: Dummies,
    ) -> Option<BigInt> {
        match self.integer_walk(value, named, module, dummies) {
            Walk::Number(number) => Some(number),
            Walk::Cycle(_) | Walk::Unknown => None,
        }
    }

    /// `integer()`, which tells a way that comes back to a value or a
    /// named number passed on it, with the names on it.
    fn integer_walk(
        &self,
        value: &Value,
        named: &[NamedNumber],
        module: usize,
        dummies: Dummies,
    ) -> Walk {
        let mut way: Vec<String> = Vec::new();
        let mut numbers_passed: HashSet<usize> = HashSet::new();
        let mut passed: HashSet<(usize, usize)> = HashSet::new();
        // The value assignments passed, in order, where the way from each
        // ends as it ends from here.
        let mut on: Vec<(usize, usize)> = Vec::new();
        let (mut value, mut named, mut module, mut dummies) =
            (value.clone(), named, module, dummies);
        let ends = |walk: Walk, on: &[(usize, usize)]| {
            if !matches!(walk, Walk::Cycle(_)) {
                let mut walks = self.walks.borrow_mut();

                for at in on {
                    walks.insert(*at, walk.clone());
                }
            }

            walk
        };

        loop {
            let name = match &value {
                Value::Number(number) => {
                    return ends(integer_of(number).map_or(Walk::Unknown, Walk::Number), &on);
                }
                Value::Identifier(name) => name.clone(),
                _ => return ends(Walk::Unknown, &on),
            };

            if let Some(number) = named.iter().find(|n| n.name == name) {
                // A named number is written where its type is, which is
                // passed once.
                way.push(name.clone());

                if !numbers_passed.insert(number as *const NamedNumber as usize) {
                    return Walk::Cycle(way);
                }

                (value, named) = (number.number.clone(), &[]);

                continue;
            }

            if Self::is_dummy(dummies, module, &name) {
                return ends(Walk::Unknown, &on);
            }

            let Some((m, v)) = self.lookup.at(module, Section::Value, &name) else {
                return ends(Walk::Unknown, &on);
            };

            way.push(name.clone());

            if !passed.insert((m, v)) {
                return Walk::Cycle(way);
            }

            let found = self.walks.borrow().get(&(m, v)).cloned();

            if let Some(walk) = found {
                return ends(walk, &on);
            }

            self.count_step();
            on.push((m, v));

            let assignment = &self.modules[m].values[v];
            let Some(type_) = self.type_of_value(m, v) else {
                return ends(Walk::Unknown, &on);
            };
            let Some((Kind::Integer(numbers), _)) = self.kind_of(type_, m) else {
                return ends(Walk::Unknown, &on);
            };

            (value, named, module, dummies) = (assignment.value.clone(), numbers, m, None);
        }
    }

    /// The kind of a type, written in `module`, and the module its parts
    /// are found in, past references, each followed once, without its
    /// constraints.
    pub(crate) fn kind_of(&self, type_: &'a Type, module: usize) -> Option<(Kind<'a>, usize)> {
        let key = |type_: &Type, module: usize| (type_ as *const Type as usize, module);
        let mut way: Vec<(usize, usize)> = Vec::new();
        let (mut current, mut current_module) = (type_, module);

        let found = loop {
            let Ok(module) = self.context(current, current_module) else {
                break None;
            };
            let at = key(current, module);

            if let Some(found) = self.kinds.borrow().get(&at) {
                break *found;
            }

            if way.contains(&at) {
                break None;
            }

            way.push(at);

            match self.step(current, module, None) {
                Ok(Step::Next(next, m)) => (current, current_module) = (next, m),
                Ok(Step::End(kind)) => break Some((kind, module)),
                Err(_) => break None,
            }
        };
        let mut kinds = self.kinds.borrow_mut();

        for at in way {
            kinds.insert(at, found);
        }

        found
    }

    /// The sizes a set of a constraint surely has all values of within.
    fn sizes_of_set(&self, set: &'a ElementSet, module: usize, dummies: Dummies) -> Option<Ints> {
        match set {
            ElementSet::Union(sets) => {
                let mut ranges = Vec::new();

                for set in sets {
                    ranges.extend(self.sizes_of_set(set, module, dummies)?.0);
                }

                Some(Ints::normalised(ranges))
            }
            ElementSet::Intersection(sets) => sets
                .iter()
                .filter_map(|set| self.sizes_of_set(set, module, dummies))
                .reduce(|a, b| a.intersection(&b)),
            ElementSet::Except(set, exclusions) => {
                let all = self.sizes_of_set(set, module, dummies)?;

                Some(match self.sizes_exactly(exclusions, module, dummies) {
                    Some(left_out) => all.difference(&left_out),
                    None => all,
                })
            }
            ElementSet::All(exclusions) => Some(
                Ints(vec![(Some(BigInt::ZERO), None)])
                    .difference(&self.sizes_exactly(exclusions, module, dummies)?),
            ),
            ElementSet::Element(Element::Size(constraint)) => match constraint.as_ref() {
                Constraint::ElementSetSpecs {
                    root,
                    extensible: false,
                    ..
                } => self.ints_of_set(root, &[], module, dummies),
                _ => None,
            },
            ElementSet::Element(Element::ContainedSubtype { type_, .. }) => self
                .chain(type_, module, dummies)
                .ok()
                .and_then(|chain| chain.sure.sizes.clone()),
            _ => None,
        }
    }

    /// The sizes of a set, if it is `SIZE` told in full, or unions of them.
    fn sizes_exactly(&self, set: &'a ElementSet, module: usize, dummies: Dummies) -> Option<Ints> {
        match set {
            ElementSet::Union(sets) => {
                let mut ranges = Vec::new();

                for set in sets {
                    ranges.extend(self.sizes_exactly(set, module, dummies)?.0);
                }

                Some(Ints::normalised(ranges))
            }
            ElementSet::Element(Element::Size(constraint)) => match constraint.as_ref() {
                Constraint::ElementSetSpecs {
                    root,
                    extensible: false,
                    ..
                } => self.ints_exactly(root, &[], module, dummies),
                _ => None,
            },
            _ => None,
        }
    }

    /// The single values a set of a constraint has, if it is only single
    /// values that are told in full.
    fn singles_of_set(
        &self,
        set: &'a ElementSet,
        kind: &Kind,
        module: usize,
    ) -> Option<Vec<Single>> {
        match set {
            ElementSet::Union(sets) => {
                let mut singles = Vec::new();

                for set in sets {
                    singles.extend(self.singles_of_set(set, kind, module)?);
                }

                Some(singles)
            }
            ElementSet::Intersection(sets) => sets
                .iter()
                .find_map(|set| self.singles_of_set(set, kind, module)),
            ElementSet::Except(set, exclusions) => {
                let all = self.singles_of_set(set, kind, module)?;

                // Those of the exclusions, if they are single values.
                Some(match self.singles_of_set(exclusions, kind, module) {
                    Some(left_out) => all.into_iter().filter(|s| !left_out.contains(s)).collect(),
                    None => all,
                })
            }
            ElementSet::Element(Element::ContainedSubtype { type_, .. }) => {
                let chain = self.chain(type_, module, None).ok()?;

                (std::mem::discriminant(&chain.kind) == std::mem::discriminant(kind))
                    .then(|| chain.sure.singles.clone())
                    .flatten()
            }
            ElementSet::Element(Element::Value(value)) => match (kind, value) {
                (Kind::Boolean, Value::Bool(value)) => Some(vec![Single::Boolean(*value)]),
                (Kind::Text(_), Value::Str(text)) => Some(vec![Single::Text(text.clone())]),
                (Kind::Enumerated(items), Value::Identifier(name)) if has_item(items, name) => {
                    Some(vec![Single::Item(name.clone())])
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The value a value reference, seen from `module`, names, as a value
    /// of its own type.
    pub(crate) fn referred(
        &self,
        name: &str,
        module: usize,
        dummies: Dummies,
    ) -> Result<Typed, Problem> {
        let value = Value::Identifier(name.to_string());

        self.follow(&value, module, None, dummies)
            .map(|(typed, _, _)| typed)
    }

    /// A value written in `module` for `type_`, written in `type_module`,
    /// as a value of it, or why it is not one.
    pub(crate) fn typed(
        &self,
        value: &Value,
        module: usize,
        type_: &'a Type,
        type_module: usize,
        dummies: Dummies,
    ) -> Result<Typed, Problem> {
        let chain = self.chain(type_, type_module, dummies)?;
        let what = type_description(type_, &chain.kind);

        self.follow(value, module, Some((&chain, what.as_str())), dummies)
            .map(|(typed, _, _)| typed)
    }

    /// A value, written in `module`, as a value of `governing`, or, if
    /// it is not given, as a value of the type of the value it refers to:
    /// gives the value, and the type and the description of the type it
    /// is a value of. A value by reference is the value of its assignment,
    /// which is resolved once (`assigned()`), and then a value of
    /// `governing`.
    fn follow(
        &self,
        value: &Value,
        module: usize,
        governing: Option<(&Rc<Chain<'a>>, &str)>,
        dummies: Dummies,
    ) -> Result<(Typed, Option<Rc<Chain<'a>>>, String), Problem> {
        // A name the type has for one of its values.
        let named = |name: &str| match governing.map(|(chain, _)| chain.kind) {
            Some(Kind::Enumerated(items)) => has_item(items, name),
            Some(Kind::Integer(named)) => named.iter().any(|n| n.name == name),
            Some(Kind::Open(_)) => true,
            _ => false,
        };

        let Value::Identifier(name) = value else {
            let Some((chain, what)) = governing else {
                return Err(Problem::Unfollowed("its type is not told".to_string()));
            };

            return self
                .literal(value, module, chain, what, dummies)
                .map(|typed| (typed, Some(chain.clone()), what.to_string()));
        };

        if named(name) {
            let (chain, what) = governing.unwrap();

            return self
                .literal(value, module, chain, what, dummies)
                .map(|typed| (typed, Some(chain.clone()), what.to_string()));
        }

        let (m, v) = self.find_value(name, module, governing, dummies)?;
        let (typed, chain, what) = self
            .assigned(m, v)
            .map_err(|problem| as_written(problem, Some(name)))?;

        match governing {
            None => Ok((typed, Some(chain), what)),
            Some((to, to_what)) => self
                .converted(typed, &chain, &what, to, to_what)
                .map(|typed| (typed, Some(to.clone()), to_what.to_string()))
                .map_err(|problem| as_written(problem, Some(name))),
        }
    }

    /// Resolves each value assignment, after those it names, each once:
    /// a value that names another, in braces or by reference, is resolved
    /// in the one that names it, and a long way of them would meet the
    /// limit of how deep values are followed (`VALUE_DEPTH`), and the
    /// stack, where the values on it are each shallow. In this order, each
    /// is resolved with those it names resolved already, and is checked on
    /// its own, whatever names it. A name that is not of a value, as an
    /// item of an enumeration, is followed if a value has that name, which
    /// only resolves that value before its time.
    fn resolve_in_order(&self) {
        fn names<'v>(value: &'v Value, found: &mut Vec<&'v str>) {
            match value {
                Value::Identifier(name) => found.push(name),
                Value::List(items) => items.iter().for_each(|item| names(item, found)),
                Value::NamedValue(_, inner) => names(inner, found),
                Value::SequenceValue(members) => {
                    members.iter().for_each(|(_, inner)| names(inner, found))
                }
                _ => {}
            }
        }

        let named = |(m, v): (usize, usize)| -> Vec<(usize, usize)> {
            let assignment = &self.modules[m].values[v];
            let value = written_value(&assignment.value, assignment.source.written.as_deref());
            let mut found = Vec::new();

            names(&value, &mut found);
            found
                .into_iter()
                .filter_map(|name| self.lookup.at(m, Section::Value, name))
                .collect()
        };
        let mut seen: HashSet<(usize, usize)> = HashSet::new();

        for (m, module) in self.modules.iter().enumerate() {
            for v in 0..module.values.len() {
                if !seen.insert((m, v)) {
                    continue;
                }

                // Depth first, each after those it names, without the
                // stack of the machine.
                let mut stack = vec![((m, v), named((m, v)), 0)];

                while let Some((at, next, index)) = stack.last_mut() {
                    if let Some(&child) = next.get(*index) {
                        *index += 1;

                        if seen.insert(child) {
                            stack.push((child, named(child), 0));
                        }

                        continue;
                    }

                    let at = *at;

                    stack.pop();

                    if self.type_of_value(at.0, at.1).is_some() {
                        let _ = self.assigned(at.0, at.1);
                    }
                }
            }
        }
    }

    /// The value assignment a value reference, written in `module`, names,
    /// or why it names none.
    fn find_value(
        &self,
        name: &str,
        module: usize,
        governing: Option<(&Rc<Chain<'a>>, &str)>,
        dummies: Dummies,
    ) -> Result<(usize, usize), Problem> {
        if Self::is_dummy(dummies, module, name) {
            return Err(Problem::Unfollowed(format!(
                "'{name}' is a dummy parameter"
            )));
        }

        match self.lookup.find(module, Section::Value, name) {
            Found::At(m, v) => Ok((m, v)),
            Found::Elsewhere(from) => Err(Problem::Imported(
                format!("value '{name}' is imported from module '{from}', which is not given"),
                from,
            )),
            Found::Nowhere => {
                let elsewhere = [Section::Object, Section::ObjectSet, Section::Type]
                    .into_iter()
                    .any(|section| self.lookup.at(module, section, name).is_some());

                if elsewhere {
                    return Err(Problem::Unfollowed(format!(
                        "'{name}' names no value, but something else"
                    )));
                }

                Err(match governing {
                    Some((chain, what)) => match chain.kind {
                        Kind::Enumerated(_) => Problem::NotOfType(
                            format!("'{name}'"),
                            format!("is not an item of {what}, and names no value"),
                        ),
                        Kind::Integer(named) if !named.is_empty() => Problem::NotOfType(
                            format!("'{name}'"),
                            format!("is not a named number of {what}, and names no value"),
                        ),
                        _ => Problem::NotOfType(
                            format!("'{name}'"),
                            format!("names no value, of {what} or any other type"),
                        ),
                    },
                    None => Problem::NotOfType(format!("'{name}'"), "names no value".to_string()),
                })
            }
        }
    }

    /// Value assignment `v` of module `m` as a value of its own type, with
    /// the type, resolved once. A way of values that each name the next
    /// is followed without going deeper, however long, and each value on
    /// it is kept; a value met again while it is being resolved, in it or
    /// in a value in it, is defined by itself. The problem of a value is
    /// told of what is written in it.
    fn assigned(&self, m: usize, v: usize) -> Assigned<'a> {
        if let Some(found) = self.assigned.borrow().get(&(m, v)) {
            return found.clone();
        }

        // The assignments on the way, each with its type, the first first.
        let mut way: Vec<((usize, usize), Rc<Chain<'a>>, String)> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut current = (m, v);
        // Where on the way a value is met again, which those from it on
        // are each defined by.
        let mut cycle: Option<usize> = None;
        // What the way ends at: a value resolved already, or the value of
        // its last assignment, written as it is.
        let end: Result<Option<(Typed, Rc<Chain<'a>>, String)>, Problem> = loop {
            self.count_step();

            let assignment = &self.modules[current.0].values[current.1];

            if let Some(found) = self.assigned.borrow().get(&current) {
                names.push(assignment.name.clone());

                break found.clone().map(Some);
            }

            if let Some(at) = way.iter().position(|(at, ..)| *at == current) {
                cycle = Some(at);

                break Err(cycle_problem(&names[at..], 0));
            }

            names.push(assignment.name.clone());

            if self.resolving.borrow().contains(&current) {
                break Err(defined_by_itself(&names[names.len() - 1..]));
            }

            let Some(type_) = self.type_of_value(current.0, current.1) else {
                break Err(Problem::Unresolved(format!(
                    "the type of '{}' is not read, or it is parameterized",
                    assignment.name
                )));
            };
            let chain = match self.chain(type_, current.0, None) {
                Ok(chain) => chain,
                Err(problem) => break Err(problem),
            };
            let what = type_description(type_, &chain.kind);
            let governing = Some((&chain, what.as_str()));

            way.push((current, chain.clone(), what.clone()));

            // A value that names another, but for a name of its type.
            if let Value::Identifier(name) = &assignment.value
                && !matches!(chain.kind, Kind::Open(_))
                && !matches!(chain.kind, Kind::Enumerated(items) if has_item(items, name))
                && !matches!(chain.kind, Kind::Integer(named) if named.iter().any(|n| &n.name == name))
            {
                match self.find_value(name, current.0, governing, None) {
                    Ok(next) => {
                        current = next;
                        continue;
                    }
                    Err(problem) => break Err(problem),
                }
            }

            break Ok(None);
        };

        // The value of the last, which may name those on the way in it.
        let mut result = match end {
            Ok(Some(found)) => Ok(found),
            Ok(None) => {
                let ((lm, lv), chain, what) = way.last().cloned().unwrap();
                let entered: Vec<(usize, usize)> = way.iter().map(|(at, ..)| *at).collect();

                self.resolving.borrow_mut().extend(entered.iter().copied());

                let assignment = &self.modules[lm].values[lv];
                let value = written_value(&assignment.value, assignment.source.written.as_deref());
                let typed = self.deeper(|| self.literal(&value, lm, &chain, &what, None));

                let mut resolving = self.resolving.borrow_mut();

                for at in &entered {
                    resolving.remove(at);
                }

                drop(resolving);
                way.pop();

                let result = typed.map(|typed| (typed, chain, what));

                self.assigned.borrow_mut().insert((lm, lv), result.clone());

                result
            }
            Err(problem) => Err(problem),
        };

        // Each on the way back, of which the value is one of its type too.
        while let Some((at, to, to_what)) = way.pop() {
            let name = names.get(way.len() + 1).cloned();

            // Each of a cycle is defined by itself, through the others.
            if let Some(start) = cycle
                && way.len() >= start
            {
                result = Err(cycle_problem(&names[start..], way.len() - start));
                self.assigned.borrow_mut().insert(at, result.clone());

                continue;
            }

            result = match result {
                Ok((typed, from, from_what)) => self
                    .converted(typed, &from, &from_what, &to, &to_what)
                    .map(|typed| (typed, to, to_what))
                    .map_err(|problem| as_written(problem, name.as_deref())),
                Err(problem) => Err(as_written(problem, name.as_deref())),
            };

            self.assigned.borrow_mut().insert(at, result.clone());
        }

        result
    }

    fn count_step(&self) {
        self.steps.set(self.steps.get() + 1);
    }

    /// Runs `resolve` one level deeper in values, if the limit of depth
    /// is not met.
    fn deeper<T>(&self, resolve: impl FnOnce() -> Result<T, Problem>) -> Result<T, Problem> {
        if self.depth.get() >= VALUE_DEPTH {
            return Err(Problem::Limit(format!(
                "values in values, in braces and by reference, are followed {VALUE_DEPTH} \
                 levels deep at most"
            )));
        }

        self.depth.set(self.depth.get() + 1);

        let result = resolve();

        self.depth.set(self.depth.get() - 1);

        result
    }

    /// A value of the type of `from` as a value of that of `to`.
    fn converted(
        &self,
        typed: Typed,
        from: &Chain<'a>,
        from_what: &str,
        to: &Chain<'a>,
        to_what: &str,
    ) -> Result<Typed, Problem> {
        let describe = || describe_typed(&typed);

        match (from.kind.family(), to.kind.family()) {
            (_, None) => return Ok(typed),
            (None, _) => {}
            (Some(a), Some(b)) if a != b => {
                return Err(Problem::NotOfType(
                    describe(),
                    format!("is a value of {from_what}, not of {to_what}"),
                ));
            }
            _ => {}
        }

        if let (Typed::Enumerated(name), Kind::Enumerated(items)) = (&typed, to.kind)
            && !has_item(items, name)
        {
            return Err(Problem::NotOfType(
                describe(),
                format!("is not an item of {to_what}"),
            ));
        }

        // A value of an enumeration is one of another only if they are
        // the same enumeration, of the same items of the same numbers
        // (X.680 C.4.1).
        if let (Kind::Enumerated(from_items), Kind::Enumerated(to_items)) = (from.kind, to.kind)
            && !std::ptr::eq(from_items, to_items)
            && from_items != to_items
        {
            return Err(Problem::NotOfType(
                describe(),
                format!(
                    "is a value of {from_what}, not of {to_what}, another enumeration (X.680 C.4.1)"
                ),
            ));
        }

        self.permitted(typed, to, to_what)
    }

    /// A value as written, that is not a value by reference but for a
    /// name the type has, as a value of `chain`.
    fn literal(
        &self,
        value: &Value,
        module: usize,
        chain: &Chain<'a>,
        what: &str,
        dummies: Dummies,
    ) -> Result<Typed, Problem> {
        self.count_step();

        let not_of_type = || {
            Err(Problem::NotOfType(
                notation(value),
                format!("is not a value of {what}"),
            ))
        };

        // A value of CHARACTER STRING is one of its associated type
        // (X.680 44.7).
        let associated;
        let chain = match chain.kind {
            Kind::Structured("CHARACTER STRING") => {
                associated = associated_chain(chain);

                &associated
            }
            _ => chain,
        };
        let typed = match (chain.kind, value) {
            // What the runtimes make of it is not told either: of an ANY,
            // a value is an encoding.
            // Of an ANY, a value is an encoding, of which the runtimes do
            // not take one written so, and which is not read: it is told.
            (Kind::Open(true), _) => {
                return Err(Problem::Unresolved(
                    "it is a value of ANY, which the compiler does not read, and of which the \
                     runtimes may not take it for one"
                        .to_string(),
                ));
            }
            (Kind::Open(false), _) => return Ok(Typed::Other(value.clone())),
            (Kind::Null, Value::UnsupportedValue | Value::Null) => Typed::Null,
            (
                _,
                Value::UnsupportedValue
                | Value::Object(_)
                | Value::ObjectSet(_)
                | Value::UnresolvedObject(_)
                | Value::Type(_),
            ) => {
                return Err(Problem::Unresolved(
                    "it is in a form the compiler does not read: information from objects or a \
                     name given actual parameters"
                        .to_string(),
                ));
            }
            (Kind::Boolean, Value::Bool(value)) => Typed::Boolean(*value),
            (Kind::Integer(_), Value::Number(number)) => match integer_of(number) {
                Some(number) => Typed::Integer(number),
                None => return not_of_type(),
            },
            (Kind::Integer(named), Value::Identifier(name)) => {
                let walk = match named.iter().find(|n| &n.name == name) {
                    Some(number) => self.integer_walk(&number.number, &[], chain.module, None),
                    None => Walk::Unknown,
                };

                match walk {
                    Walk::Number(number) => Typed::Integer(number),
                    // The named number is the value it is written in.
                    Walk::Cycle(way) => return Err(defined_by_itself(&way)),
                    Walk::Unknown => {
                        return Err(Problem::Unfollowed(format!(
                            "the number of '{name}' is not followed"
                        )));
                    }
                }
            }
            (Kind::Enumerated(_), Value::Identifier(name)) => Typed::Enumerated(name.clone()),
            (Kind::Real, Value::Number(number)) => {
                self.whole_real(number, chain.module)?;

                Typed::Other(value.clone())
            }
            (Kind::Real, Value::PlusInfinity | Value::MinusInfinity | Value::NotANumber) => {
                Typed::Other(value.clone())
            }
            (Kind::Real, Value::SequenceValue(members)) => {
                self.real_components(value, members, module, dummies)?;

                Typed::Other(value.clone())
            }
            (Kind::BitString(named), Value::List(items)) => {
                for item in items {
                    let is_named = matches!(item, Value::Identifier(name)
                        if named.iter().any(|n| &n.name == name));

                    if !is_named {
                        return Err(Problem::NotOfType(
                            notation(value),
                            format!("has {}, which is not a named bit of {what}", notation(item)),
                        ));
                    }
                }

                Typed::Other(value.clone())
            }
            (
                Kind::BitString(_) | Kind::OctetString,
                Value::BinaryString(_) | Value::HexString(_),
            ) => Typed::Other(value.clone()),
            // `CONTAINING value`, which the parser reads as a word.
            (Kind::BitString(_) | Kind::OctetString, Value::Str(word)) if word == "CONTAINING" => {
                Typed::Other(value.clone())
            }
            (Kind::Null, _) => return not_of_type(),
            // Of two components, the first a name, in a value in braces,
            // which is read as a member and its value (X.680 32.3).
            (Kind::ObjectIdentifier | Kind::RelativeOid, Value::SequenceValue(members))
                if members.len() == 1 =>
            {
                let (name, component) = &members[0];
                let components =
                    Value::List(vec![Value::Identifier(name.clone()), component.clone()]);

                self.literal(&components, module, chain, what, dummies)?;

                Typed::Other(value.clone())
            }
            (Kind::ObjectIdentifier | Kind::RelativeOid, Value::List(components)) => {
                let relative = matches!(chain.kind, Kind::RelativeOid);

                self.arcs_are_numbers(value, components, module, what, relative, dummies)?;

                Typed::Other(value.clone())
            }
            (Kind::Text(_), Value::Str(text)) => Typed::Text(text.clone()),
            // A quadruple, a tuple or a list of characters (X.680 41.8).
            (Kind::Text(name), Value::List(items)) => {
                // The string it is, where it is known, is checked as one.
                match self.characters(value, items, name, module, what, dummies)? {
                    Some(text) => Typed::Text(text),
                    None => Typed::Other(value.clone()),
                }
            }
            (Kind::Time(name), Value::Str(text)) => {
                if let Some(why) = time_written_wrong(name, text) {
                    return Err(Problem::NotOfType(
                        notation(value),
                        format!("is not a value of {what}: {why}"),
                    ));
                }

                Typed::Other(value.clone())
            }
            // The useful time types and ObjectDescriptor are character
            // strings (X.680 46.3, 47.3, 48.3), of which a list in braces
            // is not looked into.
            (Kind::Time("UTCTime" | "GeneralizedTime" | "ObjectDescriptor"), Value::List(_)) => {
                Typed::Other(value.clone())
            }
            (Kind::Structured(_), Value::SequenceValue(_) | Value::List(_) | Value::Str(_)) => {
                Typed::Other(value.clone())
            }
            (Kind::Sequence(items) | Kind::Set(items), Value::SequenceValue(given)) => {
                let in_order = matches!(chain.kind, Kind::Sequence(_));

                self.components(
                    value,
                    given,
                    items,
                    (chain.module, module),
                    what,
                    in_order,
                    dummies,
                )?;

                Typed::Other(value.clone())
            }
            (Kind::Sequence(items) | Kind::Set(items), Value::List(given)) if given.is_empty() => {
                self.components(
                    value,
                    &[],
                    items,
                    (chain.module, module),
                    what,
                    false,
                    dummies,
                )?;

                Typed::Other(value.clone())
            }
            (Kind::Choice(items), Value::NamedValue(name, inner)) => {
                let Some(members) = self.members(items, chain.module) else {
                    return Err(Problem::Unfollowed(
                        "its type has COMPONENTS OF a type that is not followed".to_string(),
                    ));
                };
                let Some((member, _, member_module)) =
                    members.iter().find(|(member, ..)| &member.name == name)
                else {
                    return Err(Problem::NotOfType(
                        notation(value),
                        format!("names '{name}', which is not an alternative of {what}"),
                    ));
                };

                self.inner(
                    value,
                    (name, inner),
                    module,
                    (&member.type_, *member_module),
                    dummies,
                )?;

                Typed::Other(value.clone())
            }
            (
                Kind::SequenceOf(element, identifier) | Kind::SetOf(element, identifier),
                Value::List(items),
            ) => {
                // Of named elements, each is given with its name (X.680
                // 26.12, 28.5).
                if let (Some(identifier), Some(_)) = (identifier, items.first()) {
                    return Err(Problem::NotOfType(
                        notation(value),
                        format!(
                            "has elements without their name, where those of {what} are named \
                             '{identifier}' (X.680 26.12, 28.5)"
                        ),
                    ));
                }

                for item in items {
                    self.element(value, item, module, (element, chain.module), dummies)?;
                }

                Typed::Other(value.clone())
            }
            // `{ name value, ... }` of elements that are named.
            (
                Kind::SequenceOf(element, identifier) | Kind::SetOf(element, identifier),
                Value::SequenceValue(items),
            ) => {
                // Each named by the identifier of the element, if it has
                // one (X.680 26.12, 28.5).
                for (name, _) in items {
                    if identifier != Some(name.as_str()) {
                        return Err(Problem::NotOfType(
                            notation(value),
                            match identifier {
                                Some(identifier) => format!(
                                    "names an element '{name}', where the elements of {what} are \
                                     named '{identifier}' (X.680 26.12, 28.5)"
                                ),
                                None => format!(
                                    "names an element '{name}', where the elements of {what} have \
                                     no name (X.680 26.11, 28.4)"
                                ),
                            },
                        ));
                    }
                }

                for (_, item) in items {
                    self.element(value, item, module, (element, chain.module), dummies)?;
                }

                Typed::Other(value.clone())
            }
            _ => return not_of_type(),
        };

        self.inner_subtyping(value, module, chain, what, dummies)?;
        self.permitted(typed, chain, what)
    }

    /// Notes a whole number given as a value of a REAL, written in
    /// `module`, that is not its double of IEEE 754, as which asnkit holds
    /// a REAL, to be told once; one that has no finite double is not of
    /// the REAL that asnkit holds. A real number written with a point or
    /// an exponent is told of as it is read (`source::imprecise_reals()`).
    fn whole_real(&self, number: &serde_json::Number, module: usize) -> Result<(), Problem> {
        let text = number.to_string();
        let written = text.trim_start_matches('-');

        if !written.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(());
        }

        let double = crate::source::double_of(written).map_err(|_| {
            Problem::NotOfType(
                text.clone(),
                "has no finite double of IEEE 754, as which asnkit holds a REAL, a limit of asnkit"
                    .to_string(),
            )
        })?;

        if crate::source::is_imprecise(written, double) {
            let module = self.modules[module].name.clone();
            let mut reals = self.reals.borrow_mut();

            if !reals.iter().any(|(m, w, _)| *m == module && w == written) {
                reals.push((module, written.to_string(), double));
            }
        }

        Ok(())
    }

    /// Checks the components of a REAL given as a SEQUENCE (X.680 21.5).
    fn real_components(
        &self,
        value: &Value,
        members: &[(String, Value)],
        module: usize,
        dummies: Dummies,
    ) -> Result<(), Problem> {
        let wrong = |why: String| Err(Problem::NotOfType(notation(value), why));

        for name in ["mantissa", "base", "exponent"] {
            if !members.iter().any(|(given, _)| given == name) {
                return wrong(format!("has no {name}, which a value of REAL has"));
            }
        }

        for (name, component) in members {
            if !["mantissa", "base", "exponent"].contains(&name.as_str()) {
                return wrong(format!("has '{name}', which a value of REAL does not have"));
            }

            let number = match component {
                Value::Number(number) => match integer_of(number) {
                    Some(number) => number,
                    None => {
                        return wrong(format!(
                            "has {} for '{name}', which is not an INTEGER",
                            notation(component)
                        ));
                    }
                },
                Value::Identifier(reference) => match self.referred(reference, module, dummies) {
                    Ok(Typed::Integer(number)) => number,
                    Ok(_) => {
                        return wrong(format!(
                            "has '{reference}' for '{name}', which is not an INTEGER"
                        ));
                    }
                    Err(Problem::NotOfType(inner, why)) => {
                        return wrong(format!("has {inner} for '{name}', which {why}"));
                    }
                    Err(problem) => return Err(problem),
                },
                other => {
                    return wrong(format!(
                        "has {} for '{name}', which is not an INTEGER",
                        notation(other)
                    ));
                }
            };

            if name == "base" && number != BigInt::from(2) && number != BigInt::from(10) {
                return wrong(format!("has the base {number}, which is neither 2 nor 10"));
            }
        }

        Ok(())
    }

    /// Checks the components of a value of an OBJECT IDENTIFIER or, if
    /// `relative`, of a RELATIVE-OID (X.680 32.3 to 32.7): there is one at
    /// least, a number is not negative, a name given a number has one, by
    /// reference to an INTEGER that is not negative, and a name alone is a
    /// name that X.660 lets name the arc it is (32.7), or names a value: of
    /// an OBJECT IDENTIFIER first, which is checked as a value of its own
    /// and is in this one, as in itself it is not, of a RELATIVE-OID, or of
    /// an INTEGER that is not negative. A name of X.660 is that arc before
    /// a value of the same name (32.8). Where the arcs are known, there are
    /// two at least, the first is 0 to 2 and the second, under 0 and 1, 0 to
    /// 39 (X.660 7.6, X.680 32.11).
    fn arcs_are_numbers(
        &self,
        value: &Value,
        components: &[Value],
        module: usize,
        what: &str,
        relative: bool,
        dummies: Dummies,
    ) -> Result<(), Problem> {
        let wrong = |why: String| Err(Problem::NotOfType(notation(value), why));

        if components.is_empty() {
            return wrong(format!("has no component, which a value of {what} has"));
        }

        // The arcs from the root, as far as they are known. Those of a
        // RELATIVE-OID are not from the root.
        let mut arcs: Option<Arcs> = (!relative).then(Arcs::default);

        for (at, component) in components.iter().enumerate() {
            let (number, named) = match component {
                Value::NamedValue(_, number) => (number.as_ref(), true),
                other => (other, false),
            };

            match number {
                Value::Number(arc) => match integer_of(arc) {
                    Some(arc) if arc >= BigInt::ZERO => {
                        if let Some(arcs) = arcs.as_mut() {
                            arcs.push(arc);
                        }
                    }
                    _ => {
                        return wrong(format!(
                            "has {}, which is not the number of an arc, of {what}",
                            notation(number)
                        ));
                    }
                },
                // A name X.660 gives the arc, before a value of that name.
                Value::Identifier(name)
                    if !named
                        && let Some(known) = arcs.as_ref().and_then(Arcs::path)
                        && let Some(arc) = x660_arc(known, name) =>
                {
                    arcs.as_mut().unwrap().push(BigInt::from(arc));
                }
                Value::Identifier(name) => {
                    let found = match self.find_value(name, module, None, dummies) {
                        Ok(found) => found,
                        Err(Problem::NotOfType(..)) if !named => {
                            let Some(known) = arcs.as_ref() else {
                                return Err(Problem::Unresolved(format!(
                                    "'{name}' names no value, and the arcs before it are not \
                                     known, to tell whether X.660 names an arc so there"
                                )));
                            };

                            return wrong(format!(
                                "has '{name}', which names no value, and is not a name that \
                                 X.660 gives an arc {} (X.680 32.7), of {what}",
                                under(known)
                            ));
                        }
                        Err(Problem::NotOfType(..)) => {
                            return wrong(format!("has '{name}', which names no value, of {what}"));
                        }
                        Err(problem) => return Err(problem),
                    };
                    let Some(type_) = self.type_of_value(found.0, found.1) else {
                        arcs = None;
                        continue;
                    };
                    let Some((kind, _)) = self.kind_of(type_, found.0) else {
                        arcs = None;
                        continue;
                    };

                    match kind {
                        Kind::Integer(_) => match self.integer_walk(number, &[], module, dummies) {
                            Walk::Number(arc) if arc < BigInt::ZERO => {
                                return wrong(format!(
                                    "has '{name}' ({arc}), which is not the number of an arc, of \
                                     {what}"
                                ));
                            }
                            Walk::Number(arc) => {
                                if let Some(arcs) = arcs.as_mut() {
                                    arcs.push(arc);
                                }
                            }
                            _ => arcs = None,
                        },
                        // The arcs of the value it names come first: it is
                        // checked as a value of its own, and is in itself
                        // through this one as it would be through a name.
                        Kind::ObjectIdentifier if at == 0 && !named && !relative => {
                            // What is wrong with it is told of it, but that it
                            // is in itself through this one.
                            match self
                                .prefixes(found)
                                .and_then(|()| self.deeper(|| self.assigned(found.0, found.1)))
                            {
                                Err(Problem::NotOfType(_, why))
                                    if !why.starts_with(DEFINED_BY_ITSELF) => {}
                                Err(problem) => return Err(as_written(problem, Some(name))),
                                Ok(_) => {}
                            }

                            arcs = self
                                .arcs_of(found.0, found.1)
                                .map(|arcs| arcs.as_ref().clone());
                        }
                        Kind::RelativeOid if !named => arcs = None,
                        Kind::Open(_) => arcs = None,
                        other => {
                            return wrong(format!(
                                "has '{name}', which is a value of {}, not the number of an arc, of \
                                 {what}",
                                other.name()
                            ));
                        }
                    }
                }
                _ => {
                    return wrong(format!(
                        "has {}, which is not the number of an arc, of {what}",
                        notation(number)
                    ));
                }
            }
        }

        let Some(Arcs { head: arcs, count }) = arcs else {
            return Ok(());
        };

        if count < 2 {
            return wrong(format!(
                "has one arc, where a value of {what} has two at least (X.680 32.11, X.660)"
            ));
        }

        if arcs[0] > BigInt::from(2) {
            return wrong(format!(
                "has {} for its first arc, where X.660 has three arcs at the root, 0 to 2 (X.660 \
                 7.6)",
                arcs[0]
            ));
        }

        if arcs[0] < BigInt::from(2) && arcs[1] > BigInt::from(39) {
            return wrong(format!(
                "has {} for its second arc, where X.660 has forty arcs under {}, 0 to 39 (X.660 \
                 7.6)",
                arcs[1], arcs[0]
            ));
        }

        Ok(())
    }

    /// The value of an OBJECT IDENTIFIER whose arcs come first in the
    /// value assignment at `(m, v)`, as `p` in `{ p 5 }`, if it has one.
    fn prefix_of(&self, m: usize, v: usize) -> Option<(usize, usize)> {
        let assignment = &self.modules[m].values[v];
        let value = written_value(&assignment.value, assignment.source.written.as_deref());
        let first = match value.as_ref() {
            Value::List(components) => match components.first()? {
                Value::Identifier(name) => name.clone(),
                _ => return None,
            },
            Value::SequenceValue(members) if members.len() == 1 => members[0].0.clone(),
            _ => return None,
        };

        // A name of X.660 is an arc, before a value of that name (32.8).
        if x660_arc(&[], &first).is_some() {
            return None;
        }

        let (pm, pv) = self.lookup.at(m, Section::Value, &first)?;
        let type_ = self.type_of_value(pm, pv)?;

        matches!(self.kind_of(type_, pm), Some((Kind::ObjectIdentifier, _))).then_some((pm, pv))
    }

    /// Resolves the values of OBJECT IDENTIFIER that each comes first in
    /// the one before, from `(m, v)`, from the last on, each once, so that
    /// a long way of them is not resolved one in another; a way that comes
    /// back to one on it is of values defined by themselves. What is wrong
    /// with each is told of it.
    fn prefixes(&self, (m, v): (usize, usize)) -> Result<(), Problem> {
        let mut way: Vec<(usize, usize)> = Vec::new();
        let mut current = (m, v);

        let name = |(m, v): &(usize, usize)| self.modules[*m].values[*v].name.clone();

        loop {
            // Back to the value being resolved, which is defined by itself
            // through those on the way.
            if self.resolving.borrow().contains(&current) {
                let cycle: Vec<String> = std::iter::once(name(&current))
                    .chain(way.iter().map(name))
                    .collect();

                return Err(cycle_problem(&cycle, 0));
            }

            if self.assigned.borrow().contains_key(&current) {
                break;
            }

            if let Some(at) = way.iter().position(|on| *on == current) {
                let cycle: Vec<String> = way[at..].iter().map(name).collect();

                return Err(cycle_problem(&cycle, 0));
            }

            way.push(current);

            match self.prefix_of(current.0, current.1) {
                Some(next) => current = next,
                None => break,
            }
        }

        for at in way.into_iter().skip(1).rev() {
            let _ = self.deeper(|| self.assigned(at.0, at.1));
        }

        Ok(())
    }

    /// The arcs of the value assignment of an OBJECT IDENTIFIER at `(m,
    /// v)`, from the root, if they are known: each found once, and none of
    /// a value in itself or deeper than values are followed.
    fn arcs_of(&self, m: usize, v: usize) -> Option<Rc<Arcs>> {
        if let Some(found) = self.arcs.borrow().get(&(m, v)) {
            return found.clone();
        }

        // Not known while it is found, as in itself.
        self.arcs.borrow_mut().insert((m, v), None);

        let found = (|| {
            let assignment = &self.modules[m].values[v];
            let value = written_value(&assignment.value, assignment.source.written.as_deref());
            let components = match value.as_ref() {
                Value::List(components) => components.clone(),
                Value::SequenceValue(members) if members.len() == 1 => {
                    let (name, component) = &members[0];

                    vec![Value::Identifier(name.clone()), component.clone()]
                }
                _ => return None,
            };
            let mut arcs = Arcs::default();

            for (at, component) in components.iter().enumerate() {
                let arc = match component {
                    Value::Number(arc) => integer_of(arc)?,
                    Value::NamedValue(_, number) => match self.integer_walk(number, &[], m, None) {
                        Walk::Number(arc) => arc,
                        _ => return None,
                    },
                    Value::Identifier(name) => {
                        if let Some(arc) = arcs.path().and_then(|path| x660_arc(path, name)) {
                            BigInt::from(arc)
                        } else if at == 0
                            && let Some((pm, pv)) = self.prefix_of(m, v)
                        {
                            if self.depth.get() >= VALUE_DEPTH {
                                return None;
                            }

                            self.depth.set(self.depth.get() + 1);
                            let prefix = self.arcs_of(pm, pv);
                            self.depth.set(self.depth.get() - 1);

                            arcs.extend(prefix?.as_ref());

                            continue;
                        } else {
                            match self.integer_walk(component, &[], m, None) {
                                Walk::Number(arc) => arc,
                                _ => return None,
                            }
                        }
                    }
                    _ => return None,
                };

                arcs.push(arc);
            }

            Some(Rc::new(arcs))
        })();

        self.arcs.borrow_mut().insert((m, v), found.clone());

        found
    }

    /// Checks a value of a restricted character string type given in
    /// braces (X.680 41.8): a quadruple of a group less than 128 and of a
    /// plane, a row and a cell less than 256 (41.12), a tuple, of an
    /// IA5String only, of a column of 0 to 7 and a row of 0 to 15 (41.14),
    /// or a list of strings, quadruples, tuples and values of the type by
    /// reference (41.11).
    fn characters(
        &self,
        value: &Value,
        items: &[Value],
        name: &str,
        module: usize,
        what: &str,
        dummies: Dummies,
    ) -> Result<Option<String>, Problem> {
        let wrong = |why: String| Err(Problem::NotOfType(notation(value), why));
        // The character of a quadruple or a tuple (X.680 41.12, 41.14).
        let character = |numbers: &[BigInt]| -> Option<char> {
            let code = match numbers {
                [group, plane, row, cell] => {
                    let [group, plane, row, cell] =
                        [group, plane, row, cell].map(|n| u32::try_from(n).unwrap_or(0));

                    (group << 24) | (plane << 16) | (row << 8) | cell
                }
                [column, row] => u32::try_from(column).ok()? * 16 + u32::try_from(row).ok()?,
                _ => return None,
            };

            char::from_u32(code)
        };
        let numbers = |items: &[Value]| -> Option<Vec<BigInt>> {
            items
                .iter()
                .map(|item| match item {
                    Value::Number(number) => integer_of(number),
                    _ => None,
                })
                .collect()
        };
        // Whether `numbers` are a quadruple or a tuple, or else why not.
        let cell = |numbers: &[BigInt]| -> Result<(), String> {
            let within = |number: &BigInt, below: u32| {
                *number >= BigInt::ZERO && *number < BigInt::from(below)
            };

            match numbers {
                [group, plane, row, cell] => {
                    match within(group, 128) && [plane, row, cell].iter().all(|n| within(n, 256)) {
                        true => Ok(()),
                        false => Err(
                            "a quadruple of a group less than 128 and of a plane, a row and \
                                  a cell less than 256"
                                .to_string(),
                        ),
                    }
                }
                [column, row] if name != "IA5String" => {
                    let _ = (column, row);

                    Err(format!("a tuple, which only an IA5String has, not {what}"))
                }
                [column, row] => match within(column, 8) && within(row, 16) {
                    true => Ok(()),
                    false => Err("a tuple of a column of 0 to 7 and a row of 0 to 15".to_string()),
                },
                _ => Err(format!("is not a quadruple or a tuple of {what}")),
            }
        };

        // Of numbers alone, a quadruple or a tuple itself.
        if let Some(numbers) = numbers(items) {
            return match cell(&numbers) {
                Ok(()) => Ok(character(&numbers).map(String::from)),
                Err(why) => wrong(format!("is not {why}")),
            };
        }

        // The string, as long as each item is known.
        let mut text = Some(String::new());

        for item in items {
            match item {
                Value::Str(part) => {
                    if let Some(text) = text.as_mut() {
                        text.push_str(part);
                    }
                }
                Value::List(inner) => match numbers(inner) {
                    Some(numbers) => {
                        if let Err(why) = cell(&numbers) {
                            return wrong(format!("has {}, which is not {why}", notation(item)));
                        }

                        match (text.as_mut(), character(&numbers)) {
                            (Some(text), Some(c)) => text.push(c),
                            _ => text = None,
                        }
                    }
                    None => {
                        return wrong(format!(
                            "has {}, which is not a quadruple or a tuple",
                            notation(item)
                        ));
                    }
                },
                Value::Identifier(reference) => {
                    text = None;

                    let found = match self.find_value(reference, module, None, dummies) {
                        Ok(found) => found,
                        Err(Problem::NotOfType(..)) => {
                            return wrong(format!("has '{reference}', which names no value"));
                        }
                        Err(problem) => return Err(problem),
                    };
                    let kind = self
                        .type_of_value(found.0, found.1)
                        .and_then(|type_| self.kind_of(type_, found.0));

                    if let Some((kind, _)) = kind
                        && !matches!(kind, Kind::Text(_) | Kind::Time(_) | Kind::Open(_))
                    {
                        return wrong(format!(
                            "has '{reference}', which is a value of {}, not of {what}",
                            kind.name()
                        ));
                    }
                }
                other => {
                    return wrong(format!(
                        "has {}, which is not a string, a quadruple, a tuple or a value of {what}",
                        notation(other)
                    ));
                }
            }
        }

        Ok(text)
    }

    /// The members of a SEQUENCE, a SET or a CHOICE, with each whether it
    /// is an extension addition, or `None` if one is `COMPONENTS OF` a
    /// type that is not followed.
    /// The members of a SEQUENCE, a SET or a CHOICE, as `members()`, with
    /// the place of each by its name, worked out once for each type.
    fn member_index(&self, items: &'a [MemberItem], module: usize) -> Option<Rc<MemberIndex<'a>>> {
        let key = (items.as_ptr() as usize, module);

        if let Some(index) = self.member_indexes.borrow().get(&key) {
            return index.clone();
        }

        let index = self.members(items, module).map(|members| {
            let places = members
                .iter()
                .enumerate()
                .map(|(at, (member, _, _))| (member.name.as_str(), at))
                .collect();

            Rc::new((members, places))
        });

        self.member_indexes.borrow_mut().insert(key, index.clone());

        index
    }

    /// The components of a `WITH COMPONENTS`, by their names, worked out
    /// once for each.
    fn named_components(
        &self,
        element: &'a Element,
        components: &'a [ast::NamedConstraint],
    ) -> NamedComponents<'a> {
        let key = element as *const Element as usize;

        self.named_components
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                Rc::new(
                    components
                        .iter()
                        .map(|component| (component.name.as_str(), component))
                        .collect(),
                )
            })
            .clone()
    }

    fn members(&self, items: &'a [MemberItem], module: usize) -> Option<Members<'a>> {
        let mut members = Vec::new();
        let mut seen = HashSet::new();

        self.add_members(items, module, &mut members, &mut seen)?;

        Some(members)
    }

    fn add_members(
        &self,
        items: &'a [MemberItem],
        module: usize,
        members: &mut Members<'a>,
        seen: &mut HashSet<(usize, usize)>,
    ) -> Option<()> {
        let mut addition = false;

        for item in items {
            match item {
                MemberItem::Member(member) => members.push((member, addition, module)),
                MemberItem::Group(group) => {
                    for inner in group {
                        if let MemberItem::Member(member) = inner {
                            members.push((member, true, module));
                        }
                    }
                }
                MemberItem::ExtensionMarker => addition = !addition,
                // Of a type given actual parameters, what it takes in is
                // checked once it is given them (`check_instances()`).
                MemberItem::ComponentsOf(type_) if type_.common.actual_parameters.is_some() => {
                    return None;
                }
                MemberItem::ComponentsOf(type_) => {
                    let (mut m, mut t) =
                        self.lookup.at(module, Section::Type, &type_.type_name())?;

                    if !seen.insert((m, t)) {
                        return None;
                    }

                    // A sequence type by reference is the type it refers
                    // to (X.680 25.5).
                    while let Body::Referenced(name) = &self.modules[m].types[t].type_.body {
                        let referring = &self.modules[m].types[t].type_;

                        if referring.common.actual_parameters.is_some()
                            || referring.common.module_name.is_some()
                        {
                            return None;
                        }

                        (m, t) = self.lookup.at(m, Section::Type, name)?;

                        if !seen.insert((m, t)) {
                            return None;
                        }
                    }

                    let type_ = &self.modules[m].types[t].type_;

                    match &type_.body {
                        Body::Sequence(inner) | Body::Set(inner)
                            if type_.common.module_name.is_none() =>
                        {
                            // Of the type, only its root (X.680 25.5).
                            let root: Vec<&MemberItem> = inner
                                .iter()
                                .take_while(|item| !matches!(item, MemberItem::ExtensionMarker))
                                .collect();

                            for item in root {
                                match item {
                                    MemberItem::Member(member) => {
                                        members.push((member, addition, m))
                                    }
                                    MemberItem::ComponentsOf(_) => {
                                        self.add_members(
                                            std::slice::from_ref(item),
                                            m,
                                            members,
                                            seen,
                                        )?;
                                    }
                                    _ => {}
                                }
                            }
                        }
                        _ => return None,
                    }
                }
            }
        }

        Some(())
    }

    /// Checks the components of a value of a SEQUENCE or a SET.
    #[allow(clippy::too_many_arguments)]
    fn components(
        &self,
        value: &Value,
        given: &[(String, Value)],
        items: &'a [MemberItem],
        (type_module, module): (usize, usize),
        what: &str,
        in_order: bool,
        dummies: Dummies,
    ) -> Result<(), Problem> {
        let Some(members) = self.members(items, type_module) else {
            return Err(Problem::Unfollowed(
                "its type has COMPONENTS OF a type that is not followed".to_string(),
            ));
        };
        let wrong = |why: String| Err(Problem::NotOfType(notation(value), why));
        let places: HashMap<&str, usize> = members
            .iter()
            .enumerate()
            .map(|(at, (member, ..))| (member.name.as_str(), at))
            .collect();
        let mut seen: HashSet<&str> = HashSet::new();
        // The member given last, and its place among those of the type.
        let mut last: Option<(&str, usize)> = None;

        // The associated type of a CHARACTER STRING has a
        // `data-value-descriptor`, which is always absent (X.680 44.5).
        let of_character_string = matches!(
            &CHARACTER_STRING.body,
            Body::Sequence(members) if std::ptr::eq(members.as_ptr(), items.as_ptr())
        );

        for (name, inner) in given {
            let Some(&at) = places.get(name.as_str()) else {
                return wrong(format!("has '{name}', which is not a member of {what}"));
            };

            if of_character_string && name == "data-value-descriptor" {
                return wrong(format!(
                    "has '{name}', which a CHARACTER STRING does not have (X.680 44.5)"
                ));
            }

            // Each member at most once, and of a SEQUENCE in the order of
            // its type (X.680 25.20, 27.9).
            if !seen.insert(name) {
                return wrong(format!("has '{name}' twice"));
            }

            if in_order
                && let Some((before, before_at)) = last
                && at < before_at
            {
                return wrong(format!(
                    "has '{name}' after '{before}', and {what} has '{name}' before '{before}'"
                ));
            }

            last = Some((name, at));

            let (member, _, member_module) = members[at];

            self.inner(
                value,
                (name, inner),
                module,
                (&member.type_, member_module),
                dummies,
            )?;
        }

        for (member, addition, _) in &members {
            if !addition
                && !member.optional
                && member.default.is_none()
                && !seen.contains(member.name.as_str())
            {
                return wrong(format!(
                    "has no value of '{}', which {what} has",
                    member.name
                ));
            }
        }

        // The extension additions of the type itself, as `COMPONENTS OF`
        // takes in the root alone (25.5), in order: each the members of a
        // group, or one alone.
        let mut additions: Vec<(Vec<&ast::Member>, bool)> = Vec::new();
        let mut markers = 0;

        for item in items {
            match item {
                MemberItem::ExtensionMarker => markers += 1,
                MemberItem::Member(member) if markers == 1 => additions.push((vec![member], false)),
                MemberItem::Group(group) => additions.push((
                    group
                        .iter()
                        .filter_map(|inner| match inner {
                            MemberItem::Member(member) => Some(member),
                            _ => None,
                        })
                        .collect(),
                    true,
                )),
                _ => {}
            }
        }

        let needed = |member: &ast::Member| !member.optional && member.default.is_none();
        for (at, (group, is_group)) in additions.iter().enumerate() {
            let Some(present) = group
                .iter()
                .find(|member| seen.contains(member.name.as_str()))
            else {
                continue;
            };

            // Of a group given in part, those it needs (25.13, 27.4).
            if *is_group
                && let Some(missing) = group
                    .iter()
                    .find(|member| needed(member) && !seen.contains(member.name.as_str()))
            {
                return wrong(format!(
                    "has '{}' of an extension addition group, and not '{}' of it, which is \
                     neither OPTIONAL nor DEFAULT (X.680 25.13)",
                    present.name, missing.name
                ));
            }

            // Of a SEQUENCE, the extension additions before one given that
            // are neither OPTIONAL nor DEFAULT (25.15); a group as a whole
            // is optional (25.13).
            if in_order
                && let Some((missing, _)) = additions[..at].iter().find(|(before, is_group)| {
                    !is_group && needed(before[0]) && !seen.contains(before[0].name.as_str())
                })
            {
                return wrong(format!(
                    "has '{}', an extension addition, and not '{}' before it, which is neither \
                     OPTIONAL nor DEFAULT (X.680 25.15)",
                    present.name, missing[0].name
                ));
            }
        }

        Ok(())
    }

    /// Checks a value of a member or an alternative, in the value of a
    /// SEQUENCE, a SET or a CHOICE.
    fn inner(
        &self,
        value: &Value,
        (name, inner): (&str, &Value),
        module: usize,
        (type_, type_module): (&'a Type, usize),
        dummies: Dummies,
    ) -> Result<(), Problem> {
        match self.deeper(|| self.typed(inner, module, type_, type_module, dummies)) {
            Err(Problem::NotOfType(inner, why)) => Err(Problem::NotOfType(
                notation(value),
                elided(format!("has {inner} for '{name}', which {why}")),
            )),
            Err(problem) => Err(problem),
            Ok(_) => Ok(()),
        }
    }

    /// Checks an element of a value of a SEQUENCE OF or a SET OF.
    fn element(
        &self,
        value: &Value,
        item: &Value,
        module: usize,
        (type_, type_module): (&'a Type, usize),
        dummies: Dummies,
    ) -> Result<(), Problem> {
        match self.deeper(|| self.typed(item, module, type_, type_module, dummies)) {
            Err(Problem::NotOfType(inner, why)) => Err(Problem::NotOfType(
                notation(value),
                elided(format!("has {inner}, which {why}")),
            )),
            Err(problem) => Err(problem),
            Ok(_) => Ok(()),
        }
    }

    /// A value of the kind of `chain`, if its constraints permit it, as
    /// far as they surely tell, and if its characters are of its type.
    fn permitted(&self, typed: Typed, chain: &Chain<'a>, what: &str) -> Result<Typed, Problem> {
        let sure = &chain.sure;
        let refused = |typed: &Typed| {
            Err(Problem::NotOfType(
                describe_typed(typed),
                format!("the constraints of its type, {what}, do not permit"),
            ))
        };
        let size = match (&typed, chain.kind) {
            (Typed::Text(text), Kind::Text(name)) => {
                if let Some(c) = text
                    .chars()
                    .find(|c| is_character_of(name, *c) == Some(false))
                {
                    return Err(Problem::NotOfType(
                        describe_typed(&typed),
                        format!("has '{c}', which is not a character of {what}"),
                    ));
                }

                counts_characters(name).then(|| BigInt::from(text.chars().count()))
            }
            (Typed::Other(Value::BinaryString(bits)), Kind::BitString(_)) => {
                Some(BigInt::from(bits.len()))
            }
            (Typed::Other(Value::HexString(digits)), Kind::BitString(_)) => {
                Some(BigInt::from(digits.len() * 4))
            }
            (Typed::Other(Value::BinaryString(bits)), Kind::OctetString) => {
                Some(BigInt::from(bits.len().div_ceil(8)))
            }
            (Typed::Other(Value::HexString(digits)), Kind::OctetString) => {
                Some(BigInt::from(digits.len().div_ceil(2)))
            }
            (Typed::Other(Value::List(items)), Kind::SequenceOf(..) | Kind::SetOf(..)) => {
                Some(BigInt::from(items.len()))
            }
            (Typed::Other(Value::SequenceValue(items)), Kind::SequenceOf(..) | Kind::SetOf(..)) => {
                Some(BigInt::from(items.len()))
            }
            _ => None,
        };

        if let (Some(size), Some(sizes)) = (&size, &sure.sizes)
            && chain.kind.is_sized()
            && !sizes.contains(size)
        {
            return Err(Problem::NotOfType(
                describe_typed(&typed),
                format!(
                    "has a size of {size}, which the constraints of its type, {what}, do not permit"
                ),
            ));
        }

        if let (Typed::Integer(number), Some(ints)) = (&typed, &sure.ints)
            && !ints.contains(number)
        {
            return refused(&typed);
        }

        if let (Typed::Other(value), Kind::Real) = (&typed, chain.kind)
            && let Some(real) = real_of(value)
        {
            for reals in &sure.reals {
                match in_reals(&real, reals) {
                    Some(true) => {}
                    Some(false) => return refused(&typed),
                    None => {
                        return Err(Problem::Limit(format!(
                            "a REAL is compared with the bounds of a constraint exactly, worked \
                             out to {REAL_BITS} bits at most"
                        )));
                    }
                }
            }
        }

        if let Some(singles) = &sure.singles {
            let single = match &typed {
                Typed::Boolean(value) => Some(Single::Boolean(*value)),
                Typed::Text(text) => Some(Single::Text(text.clone())),
                Typed::Enumerated(name) => Some(Single::Item(name.clone())),
                _ => None,
            };

            if single.is_some_and(|single| !singles.contains(&single)) {
                return refused(&typed);
            }
        }

        // The characters of its FROM (X.680 51.7), of ranges in order.
        if let (Typed::Text(text), Some(alphabet)) = (&typed, &sure.alphabet)
            && let Some(c) = text.chars().find(|c| {
                let code = *c as u32;
                let at = alphabet.partition_point(|(_, upper)| *upper < code);

                alphabet.get(at).is_none_or(|(lower, _)| *lower > code)
            })
        {
            return Err(Problem::NotOfType(
                describe_typed(&typed),
                format!(
                    "has '{c}', which the FROM of the constraints of its type, {what}, does not permit"
                ),
            ));
        }

        // A bit string of a type with named bits has a size of one past
        // its last bit that is one at least, and may have more, of zero
        // bits, to have a size its constraints permit (X.680 22.6).
        if let (Kind::BitString(named), Some(sizes)) = (chain.kind, &sure.sizes)
            && !named.is_empty()
        {
            let least = match &typed {
                Typed::Other(Value::List(names)) => names
                    .iter()
                    .filter_map(|name| match name {
                        Value::Identifier(name) => named.iter().find(|bit| &bit.name == name),
                        _ => None,
                    })
                    .filter_map(|bit| match &bit.number {
                        Value::Number(number) => integer_of(number),
                        _ => None,
                    })
                    .max()
                    .map(|last| last + 1),
                Typed::Other(Value::BinaryString(bits)) => {
                    Some(BigInt::from(bits.rfind('1').map_or(0, |last| last + 1)))
                }
                Typed::Other(Value::HexString(digits)) => {
                    let bits: String = digits
                        .chars()
                        .filter_map(|digit| digit.to_digit(16))
                        .map(|digit| format!("{digit:04b}"))
                        .collect();

                    Some(BigInt::from(bits.rfind('1').map_or(0, |last| last + 1)))
                }
                _ => None,
            };

            if let Some(least) = least {
                let fits = sizes
                    .0
                    .iter()
                    .any(|(_, upper)| upper.as_ref().is_none_or(|upper| *upper >= least));

                if !fits {
                    return Err(Problem::NotOfType(
                        describe_typed(&typed),
                        format!(
                            "has a size of {least} at least, to its last bit that is one, which \
                             the constraints of its type, {what}, do not permit"
                        ),
                    ));
                }
            }
        }

        // What it is not checked against.
        if !sure.unchecked.is_empty() {
            return Err(Problem::Unresolved(format!(
                "it is not checked against the {} of the constraints of its type, which the \
                 compiler does not read",
                sure.unchecked.join(" and ")
            )));
        }

        Ok(typed)
    }

    /// Checks the elements of a value of a SEQUENCE OF or a SET OF, or the
    /// components of a value of a SEQUENCE, a SET or a CHOICE, against the
    /// inner subtyping of the constraints of its type, `chain` (X.680
    /// 51.8): each element against `WITH COMPONENT`; each component given
    /// against its constraint in `WITH COMPONENTS`, and each given or not
    /// as its presence says, which is `ABSENT` for one that may be absent
    /// and is not named in a full specification, and `PRESENT` for one
    /// that is named there with none (51.8.7, 51.8.10).
    fn inner_subtyping(
        &self,
        value: &Value,
        module: usize,
        chain: &Chain<'a>,
        what: &str,
        dummies: Dummies,
    ) -> Result<(), Problem> {
        let wrong = |why: String| Err(Problem::NotOfType(notation(value), why));

        for (element, at) in &chain.inner {
            match (element, chain.kind, value) {
                (
                    Element::InnerType(constraint),
                    Kind::SequenceOf(type_, _) | Kind::SetOf(type_, _),
                    Value::List(_) | Value::SequenceValue(_),
                ) => {
                    let items: Vec<&Value> = match value {
                        Value::List(items) => items.iter().collect(),
                        Value::SequenceValue(items) => items.iter().map(|(_, item)| item).collect(),
                        _ => Vec::new(),
                    };
                    let base = self.chain(type_, chain.module, dummies)?;
                    let narrowed =
                        self.narrowed(&base, std::slice::from_ref(constraint), *at, dummies);
                    let of = type_description(type_, &base.kind);

                    for item in items {
                        if let Err(Problem::NotOfType(inner, why)) = self
                            .deeper(|| self.follow(item, module, Some((&narrowed, &of)), dummies))
                        {
                            return wrong(elided(format!(
                                "has {inner}, which {why} by WITH COMPONENT"
                            )));
                        }
                    }
                }
                (
                    Element::InnerTypes {
                        partial,
                        components,
                    },
                    Kind::Sequence(items) | Kind::Set(items) | Kind::Choice(items),
                    Value::SequenceValue(_) | Value::NamedValue(..) | Value::List(_),
                ) => {
                    let Some(index) = self.member_index(items, chain.module) else {
                        return Ok(());
                    };
                    let named = self.named_components(element, components);
                    let given: Vec<(&str, &Value)> = match value {
                        Value::SequenceValue(given) => given
                            .iter()
                            .map(|(name, item)| (name.as_str(), item))
                            .collect(),
                        Value::NamedValue(name, item) => vec![(name.as_str(), item.as_ref())],
                        _ => Vec::new(),
                    };
                    let is_choice = matches!(chain.kind, Kind::Choice(_));
                    // The presence a member has by WITH COMPONENTS, of a
                    // full specification `ABSENT` for one that may be
                    // absent and is not named, and `PRESENT` for one named
                    // with none (51.8.7, 51.8.10).
                    let presence = |member: &ast::Member, named: Option<&ast::NamedConstraint>| {
                        let may_be_absent = member.optional || is_choice;

                        match named.and_then(|c| c.presence.as_deref()) {
                            Some("PRESENT") => Some("PRESENT"),
                            Some("ABSENT") => Some("ABSENT"),
                            Some(_) => None,
                            None if !*partial && named.is_some() && member.optional => {
                                Some("PRESENT")
                            }
                            None if !*partial && named.is_none() && may_be_absent => Some("ABSENT"),
                            None => None,
                        }
                    };
                    let absent = |name: &str| {
                        wrong(format!(
                            "has '{name}', which WITH COMPONENTS of the constraints of its type, \
                             {what}, makes absent"
                        ))
                    };
                    let mut found: HashSet<&str> = HashSet::with_capacity(given.len());

                    // Each member given, against its constraint, in the
                    // order of the value.
                    for (name, item) in &given {
                        self.count_step();
                        found.insert(name);

                        let Some(&slot) = index.1.get(name) else {
                            continue;
                        };
                        let (member, _, member_module) = index.0[slot];
                        let named = named.get(name).copied();

                        if presence(member, named) == Some("ABSENT") {
                            return absent(name);
                        }

                        let Some(constraints) = named.and_then(|c| c.constraints.as_ref()) else {
                            continue;
                        };
                        let base = self.chain(&member.type_, member_module, dummies)?;
                        let narrowed = self.narrowed(&base, constraints, *at, dummies);
                        let of = type_description(&member.type_, &base.kind);

                        if let Err(Problem::NotOfType(inner, why)) = self
                            .deeper(|| self.follow(item, module, Some((&narrowed, &of)), dummies))
                        {
                            return wrong(elided(format!(
                                "has {inner} for '{name}', which {why} by WITH COMPONENTS"
                            )));
                        }
                    }

                    // Each member that a component makes present, which is
                    // not given.
                    let required = self
                        .required_components
                        .borrow_mut()
                        .entry((*element as *const Element as usize, items.as_ptr() as usize))
                        .or_insert_with(|| {
                            Rc::new(
                                components
                                    .iter()
                                    .filter_map(|component| {
                                        let &slot = index.1.get(component.name.as_str())?;

                                        (presence(index.0[slot].0, Some(component))
                                            == Some("PRESENT"))
                                        .then_some(component.name.as_str())
                                    })
                                    .collect::<Vec<&'a str>>(),
                            )
                        })
                        .clone();

                    for name in required.iter() {
                        self.count_step();

                        if !found.contains(name) {
                            return wrong(format!(
                                "has no '{name}', which WITH COMPONENTS of the constraints of its \
                                 type, {what}, makes present"
                            ));
                        }
                    }
                }
                _ => {}
            }
        }

        Ok(())
    }

    /// The type of a value assignment, of an assignment that is not
    /// parameterized and of which the type is read.
    pub(crate) fn type_of_value(&self, m: usize, v: usize) -> Option<&'a Type> {
        let assignment = &self.modules[m].values[v];

        match assignment.source.parameterized {
            true => None,
            false => assignment.source.type_.as_deref(),
        }
    }
}

/// Whether a single value of a constraint is one the parser does not
/// read: one in braces, or of a CHOICE, of which it has the alternative.
fn is_unread(value: &Value) -> bool {
    match value {
        Value::UnsupportedValue => true,
        Value::NamedValue(_, inner) => matches!(inner.as_ref(), Value::UnsupportedValue),
        _ => false,
    }
}

/// The constraint of the associated type of CHARACTER STRING (X.680
/// 44.5), which has no `data-value-descriptor`.
static NO_DESCRIPTOR: std::sync::LazyLock<Element> =
    std::sync::LazyLock::new(|| Element::InnerTypes {
        partial: true,
        components: vec![ast::NamedConstraint {
            name: "data-value-descriptor".to_string(),
            constraints: None,
            presence: Some("ABSENT".to_string()),
        }],
    });

/// A chain of CHARACTER STRING as one of its associated type, with the
/// constraints of both (X.680 44.5).
fn associated_chain<'a>(chain: &Chain<'a>) -> Chain<'a> {
    let Body::Sequence(members) = &CHARACTER_STRING.body else {
        return chain.clone();
    };
    let mut inner = chain.inner.clone();

    inner.push((&*NO_DESCRIPTOR, chain.module));

    Chain {
        kind: Kind::Sequence(members),
        inner,
        ..chain.clone()
    }
}

/// A value as the syntax tree has it, or, if the parser did not read it,
/// as it is written, where that can be told: `NULL`, which the tree has
/// as an `UnsupportedValue` but of a NULL, and the components of an
/// OBJECT IDENTIFIER the parser did not read, as `{ 1 -2 }`, so that what
/// is surely not a value of its type is told.
pub(crate) fn written_value<'v>(
    value: &'v Value,
    written: Option<&str>,
) -> std::borrow::Cow<'v, Value> {
    use std::borrow::Cow;

    if !matches!(value, Value::UnsupportedValue) {
        return Cow::Borrowed(value);
    }

    let Some(written) = written.map(str::trim) else {
        return Cow::Borrowed(value);
    };

    if written == "NULL" {
        return Cow::Owned(Value::Null);
    }

    let inner = written
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'));

    match inner.and_then(components_written) {
        Some(components) => Cow::Owned(Value::List(components)),
        None => Cow::Borrowed(value),
    }
}

/// The components of an OBJECT IDENTIFIER as written in its braces: a
/// number, written with a sign or a fraction, a name, or a name and a
/// number or a name in parentheses, and a text, which is surely none; or
/// `None` if what is written is not only those.
fn components_written(text: &str) -> Option<Vec<Value>> {
    let mut components = Vec::new();
    let mut chars = text.chars().peekable();
    let word = |chars: &mut std::iter::Peekable<std::str::Chars>, first: char| {
        let mut word = String::from(first);

        while let Some(&c) = chars.peek() {
            if !(c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '+')) {
                break;
            }

            word.push(c);
            chars.next();
        }

        word
    };
    let atom = |word: &str| -> Option<Value> {
        if crate::data::is_identifier(word) {
            return Some(Value::Identifier(word.to_string()));
        }

        word.parse::<serde_json::Number>().ok().map(Value::Number)
    };

    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }

        // A text, which is no component, but is surely not one.
        if c == '"' {
            let text: String = chars.by_ref().take_while(|c| *c != '"').collect();

            components.push(Value::Str(text));

            continue;
        }

        let first = atom(&word(&mut chars, c))?;

        // A name and its number, `name(1)`.
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }

        if chars.peek() == Some(&'(') {
            let Value::Identifier(name) = first else {
                return None;
            };

            chars.next();

            let mut inside = String::new();

            for c in chars.by_ref() {
                if c == ')' {
                    break;
                }

                inside.push(c);
            }

            components.push(Value::NamedValue(name, Box::new(atom(inside.trim())?)));
        } else {
            components.push(first);
        }
    }

    Some(components)
}

/// The real numbers a set of a constraint of a REAL surely has all those
/// of, as ranges, if it tells them in numbers.
fn reals_of_set(set: &ElementSet) -> Option<Reals> {
    let bound = |value: &Value| -> Option<Option<(Real, bool)>> {
        match value {
            Value::Min | Value::Max => Some(None),
            Value::Excluded(inner) => real_of(inner).map(|real| Some((real, true))),
            other => real_of(other).map(|real| Some((real, false))),
        }
    };

    match set {
        ElementSet::Union(sets) => {
            let mut reals = Vec::new();

            for set in sets {
                reals.extend(reals_of_set(set)?);
            }

            Some(reals)
        }
        // Of an intersection, what each has is a part of.
        ElementSet::Intersection(sets) => sets.iter().find_map(reals_of_set),
        ElementSet::Except(set, _) => reals_of_set(set),
        ElementSet::Element(Element::Value(Value::Range(lower, upper))) => {
            Some(vec![(bound(lower)?, bound(upper)?)])
        }
        ElementSet::Element(Element::Value(value)) => {
            let real = real_of(value)?;

            Some(vec![(Some((real.clone(), false)), Some((real, false)))])
        }
        // A WITH COMPONENTS constrains the associated type, which has the
        // numbers but the zeros, and not the special values (X.680 21.5
        // NOTE 2): some of them, which it is not checked against.
        ElementSet::Element(Element::InnerTypes { .. }) => {
            let zero = || Real::Finite {
                mantissa: BigInt::ZERO,
                twos: BigInt::ZERO,
                fives: BigInt::ZERO,
            };

            Some(vec![
                (
                    Some((Real::MinusInfinity, true)),
                    Some((Real::MinusZero, true)),
                ),
                (Some((zero(), true)), Some((Real::PlusInfinity, true))),
            ])
        }
        _ => None,
    }
}

/// Ranges of code points in order, none of which overlap or touch.
fn merged(mut ranges: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    ranges.sort_unstable();

    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());

    for (lower, upper) in ranges {
        match merged.last_mut() {
            Some((_, last)) if lower <= last.saturating_add(1) => *last = (*last).max(upper),
            _ => merged.push((lower, upper)),
        }
    }

    merged
}

/// The code points of both, of ranges in order, in a pass over each.
fn both(a: &[(u32, u32)], b: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut ranges = Vec::new();
    let (mut i, mut j) = (0, 0);

    while i < a.len() && j < b.len() {
        let (lower, upper) = (a[i].0.max(b[j].0), a[i].1.min(b[j].1));

        if lower <= upper {
            ranges.push((lower, upper));
        }

        if a[i].1 < b[j].1 {
            i += 1;
        } else {
            j += 1;
        }
    }

    ranges
}

/// The characters the `FROM` of a set of a constraint surely permits all
/// those of, as ranges of code points, if it tells them: of a `FROM` of
/// strings and ranges of characters, alone or with others it is in an
/// intersection with (X.680 51.7).
fn alphabet_of_set(set: &ElementSet) -> Option<Vec<(u32, u32)>> {
    fn characters(set: &ElementSet) -> Option<Vec<(u32, u32)>> {
        match set {
            ElementSet::Union(sets) => {
                let mut all = Vec::new();

                for set in sets {
                    all.extend(characters(set)?);
                }

                Some(all)
            }
            ElementSet::Intersection(sets) => sets.iter().find_map(characters),
            ElementSet::Except(set, _) => characters(set),
            ElementSet::Element(Element::Value(Value::Str(text))) => {
                Some(text.chars().map(|c| (c as u32, c as u32)).collect())
            }
            ElementSet::Element(Element::Value(Value::Range(lower, upper))) => {
                let one = |value: &Value| match value {
                    Value::Str(text) if text.chars().count() == 1 => {
                        text.chars().next().map(|c| c as u32)
                    }
                    _ => None,
                };

                Some(vec![(one(lower)?, one(upper)?)])
            }
            _ => None,
        }
    }

    match set {
        ElementSet::Union(sets) => {
            let mut all = Vec::new();

            for set in sets {
                all.extend(alphabet_of_set(set)?);
            }

            Some(all)
        }
        ElementSet::Intersection(sets) => sets.iter().find_map(alphabet_of_set),
        ElementSet::Except(set, _) => alphabet_of_set(set),
        ElementSet::Element(Element::PermittedAlphabet(constraint)) => match constraint.as_ref() {
            Constraint::ElementSetSpecs {
                root,
                extensible: false,
                ..
            } => characters(root),
            _ => None,
        },
        _ => None,
    }
}

/// Of a set of a constraint, the inner subtyping each value surely
/// satisfies, `WITH COMPONENT` and `WITH COMPONENTS` alone or in an
/// intersection, into `inner`, with the module `module` its names are
/// found in; and into `unchecked` the forms a value is not checked
/// against: such subtyping in a union or an exclusion, of which a value
/// satisfies one or another, and `PATTERN`.
fn inner_of_set<'a>(
    set: &'a ElementSet,
    in_union: bool,
    module: usize,
    inner: &mut Vec<(&'a Element, usize)>,
    unchecked: &mut Vec<&'static str>,
) {
    let mut note = |form: &'static str| {
        if !unchecked.contains(&form) {
            unchecked.push(form);
        }
    };

    match set {
        ElementSet::Union(sets) => {
            for set in sets {
                inner_of_set(set, true, module, inner, unchecked);
            }
        }
        ElementSet::Intersection(sets) => {
            for set in sets {
                inner_of_set(set, in_union, module, inner, unchecked);
            }
        }
        ElementSet::Except(set, exclusions) => {
            inner_of_set(set, in_union, module, inner, unchecked);
            inner_of_set(exclusions, true, module, inner, unchecked);
        }
        ElementSet::All(exclusions) => inner_of_set(exclusions, true, module, inner, unchecked),
        ElementSet::Element(element) => match element {
            Element::InnerType(_) if in_union => note("WITH COMPONENT"),
            Element::InnerTypes { .. } if in_union => note("WITH COMPONENTS"),
            Element::InnerType(_) | Element::InnerTypes { .. } => inner.push((element, module)),
            Element::Pattern(_) => note("PATTERN"),
            _ => {}
        },
    }
}

/// Why a text is surely not a value of the time type `name`, or `None`
/// if it may be one: of UTCTime, `YYMMDDhhmm`, seconds or none, and `Z`
/// or an offset of `hhmm` (X.680 47.3); of GeneralizedTime, a date of
/// `YYYYMMDD`, an hour, and minutes and seconds or none, a fraction or
/// none, and `Z`, an offset or none (46.3, ISO 8601); of DATE,
/// TIME-OF-DAY and DATE-TIME, `YYYY-MM-DD`, `hh:mm:ss` and both with a
/// `T` between (38.4.1); of DURATION, `P` and the numbers of its parts
/// (38.4.4). Of TIME, which has many forms, and of ObjectDescriptor,
/// none is told.
fn time_written_wrong(name: &str, text: &str) -> Option<&'static str> {
    fn number(digits: &str, low: u32, high: u32) -> bool {
        digits.len() == 2 && digits.bytes().all(|b| b.is_ascii_digit()) && {
            let value: u32 = digits.parse().unwrap_or(u32::MAX);

            (low..=high).contains(&value)
        }
    }

    fn date(text: &str) -> bool {
        text.len() == 8
            && text[..4].bytes().all(|b| b.is_ascii_digit())
            && number(&text[4..6], 1, 12)
            && number(&text[6..8], 1, 31)
    }

    // Of an hour, minutes and seconds, as many pairs as there are, an hour
    // of 24 and a second of 60 too (ISO 8601).
    fn clock(text: &str) -> bool {
        text.len().is_multiple_of(2)
            && (2..=6).contains(&text.len())
            && text.is_char_boundary(text.len())
            && number(&text[..2], 0, 24)
            && (text.len() < 4 || number(&text[2..4], 0, 59))
            && (text.len() < 6 || number(&text[4..6], 0, 60))
    }

    // `Z`, or a sign and hh or hhmm.
    fn zone(text: &str) -> bool {
        text == "Z"
            || (text.starts_with(['+', '-'])
                && matches!(text.len(), 3 | 5)
                && text.is_ascii()
                && number(&text[1..3], 0, 23)
                && (text.len() == 3 || number(&text[3..5], 0, 59)))
    }

    if !text.is_ascii() {
        return Some("it has a character that is none of its notation");
    }

    let ok = match name {
        "UTCTime" => {
            let (body, offset) = match text.find(['Z', '+', '-']) {
                Some(at) => text.split_at(at),
                None => return Some("it has no Z or offset, which UTCTime has (X.680 47.3)"),
            };

            matches!(body.len(), 10 | 12)
                && number(&body[..2], 0, 99)
                && number(&body[2..4], 1, 12)
                && number(&body[4..6], 1, 31)
                && clock(&body[6..])
                && (offset == "Z" || (offset.len() == 5 && zone(offset)))
        }
        "GeneralizedTime" => {
            let (body, offset) = match text.find(['Z', '+', '-']) {
                Some(at) => text.split_at(at),
                None => (text, ""),
            };
            let (whole, fraction) = match body.find(['.', ',']) {
                Some(at) => (&body[..at], &body[at + 1..]),
                None => (body, "0"),
            };

            whole.len() >= 10
                && date(&whole[..8])
                && clock(&whole[8..])
                && !fraction.is_empty()
                && fraction.bytes().all(|b| b.is_ascii_digit())
                && (offset.is_empty() || zone(offset))
        }
        "DATE" => {
            text.len() == 10
                && &text[4..5] == "-"
                && &text[7..8] == "-"
                && date(&format!("{}{}{}", &text[..4], &text[5..7], &text[8..]))
        }
        "TIME-OF-DAY" => {
            text.len() == 8
                && &text[2..3] == ":"
                && &text[5..6] == ":"
                && clock(&format!("{}{}{}", &text[..2], &text[3..5], &text[6..]))
        }
        "DATE-TIME" => match text.split_once('T') {
            Some((day, time)) => {
                time_written_wrong("DATE", day).is_none()
                    && time_written_wrong("TIME-OF-DAY", time).is_none()
            }
            None => false,
        },
        "DURATION" => {
            text.len() > 1
                && text.starts_with('P')
                && text[1..]
                    .bytes()
                    .all(|b| b.is_ascii_digit() || b"YMWDTHS.,".contains(&b))
                && text[1..].bytes().any(|b| b.is_ascii_digit())
        }
        _ => true,
    };

    (!ok).then_some(match name {
        "UTCTime" => "it is not of the form YYMMDDhhmm[ss] and Z or an offset (X.680 47.3)",
        "GeneralizedTime" => {
            "it is not of the form YYYYMMDDhh[mm[ss]], a fraction or none, and Z, an offset or \
             none (X.680 46.3)"
        }
        "DATE" => "it is not a date of the form YYYY-MM-DD (X.680 38.4.1)",
        "TIME-OF-DAY" => "it is not a time of the form hh:mm:ss (X.680 38.4.1)",
        "DATE-TIME" => "it is not of the form YYYY-MM-DDThh:mm:ss (X.680 38.4.1)",
        _ => "it is not a duration of the form P and its parts (X.680 38.4.4)",
    })
}

/// Whether a real number is in one of the ranges, or `None` if it is too
/// near a bound to tell (`Real::compare()`).
fn in_reals(real: &Real, reals: &Reals) -> Option<bool> {
    use std::cmp::Ordering;

    for (lower, upper) in reals {
        let above = match lower {
            None => true,
            Some((bound, open)) => match real.compare(bound)? {
                Ordering::Greater => true,
                Ordering::Equal => !open,
                Ordering::Less => false,
            },
        };
        let below = match upper {
            None => true,
            Some((bound, open)) => match real.compare(bound)? {
                Ordering::Less => true,
                Ordering::Equal => !open,
                Ordering::Greater => false,
            },
        };

        if above && below {
            return Some(true);
        }
    }

    Some(false)
}

/// Of each type assignment of `modules` that gives a parameterized type
/// actual parameters, in it or in a type in it, what a message of a value
/// in what it is with them tells after its place: which types are given
/// them, and where.
pub(crate) fn instances(
    modules: &[Module],
    files: Option<&[String]>,
) -> HashMap<(usize, String), String> {
    fn given(type_: &Type, names: &mut Vec<String>) {
        if let (Body::Referenced(name), Some(_)) = (&type_.body, &type_.common.actual_parameters)
            && !names.contains(name)
        {
            names.push(name.clone());
        }

        match &type_.body {
            Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => {
                for item in items {
                    match item {
                        MemberItem::Member(member) => given(&member.type_, names),
                        MemberItem::Group(group) => {
                            for item in group {
                                if let MemberItem::Member(member) = item {
                                    given(&member.type_, names);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => given(element, names),
            _ => {}
        }
    }

    let mut notes = HashMap::new();

    for (m, module) in modules.iter().enumerate() {
        for assignment in &module.types {
            if assignment.type_.common.parameters.is_some() {
                continue;
            }

            let mut names = Vec::new();

            given(&assignment.type_, &mut names);

            if names.is_empty() {
                continue;
            }

            notes.insert(
                (m, assignment.name.clone()),
                format!(
                    ", of {} given actual parameters in '{}'{}",
                    listed(&names),
                    assignment.name,
                    Values::place(files, assignment.location)
                ),
            );
        }

        for assignment in &module.values {
            let mut names = Vec::new();

            if let Some(type_) = &assignment.source.type_ {
                given(type_, &mut names);
            }

            if !names.is_empty() {
                notes.insert(
                    (m, format!("value {}", assignment.name)),
                    format!(", of {} given actual parameters", listed(&names)),
                );
            }
        }
    }

    notes
}

/// The number X.660 gives the arc beneath the arcs `above` that `name`
/// names, of the names it lets name an arc alone, as a "NameForm" (X.680
/// 32.7): those of the root (X.660 A.2.3, A.2.4), of the arcs beneath
/// `itu-t` but `r-recommendation` and `data` (A.3.2), of the letters
/// beneath `itu-t recommendation` (A.3.3.1), of the arcs beneath `iso`
/// (A.4.2), and those Annex A gives beneath `joint-iso-itu-t`, `country`
/// (A.5.5) and `registration-procedures` with the arcs beneath it (A.5.4),
/// of which it does not say whether they may name an arc alone.
pub(crate) fn x660_arc(above: &[BigInt], name: &str) -> Option<u32> {
    let above: Vec<u32> = above
        .iter()
        .map(|arc| u32::try_from(arc).ok())
        .collect::<Option<_>>()?;

    Some(match (above.as_slice(), name) {
        ([], "itu-t" | "ccitt") => 0,
        ([], "iso") => 1,
        ([], "joint-iso-itu-t" | "joint-iso-ccitt") => 2,
        ([0], "recommendation") => 0,
        ([0], "question") => 1,
        ([0], "administration") => 2,
        ([0], "network-operator") => 3,
        ([0], "identified-organization") => 4,
        ([0, 0], letter) if letter.len() == 1 && letter.as_bytes()[0].is_ascii_lowercase() => {
            u32::from(letter.as_bytes()[0] - b'a' + 1)
        }
        ([1], "standard") => 0,
        ([1], "registration-authority") => 1,
        ([1], "member-body") => 2,
        ([1], "identified-organization") => 3,
        ([2], "country") => 16,
        ([2], "registration-procedures") => 17,
        ([2, 17], "module") => 1,
        ([2, 17], "document-types") => 2,
        ([2, 17], "asn-1") => 3,
        ([2, 17], "international-md") => 5,
        ([2, 17], "international-organization") => 6,
        _ => return None,
    })
}

/// Where an arc is beneath `arcs`, in a message.
fn under(arcs: &Arcs) -> String {
    if arcs.count == 0 {
        return "at the root".to_string();
    }

    let more = match arcs.count > arcs.head.len() {
        true => " ...",
        false => "",
    };

    format!(
        "beneath {{ {}{more} }}",
        arcs.head
            .iter()
            .map(BigInt::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    )
}

fn has_item(items: &[EnumItem], name: &str) -> bool {
    items
        .iter()
        .any(|item| matches!(item, EnumItem::Number(n) if n.name == name))
}

/// How a value of a type is told in a message.
fn describe_typed(typed: &Typed) -> String {
    match typed {
        Typed::Boolean(true) => "TRUE".to_string(),
        Typed::Boolean(false) => "FALSE".to_string(),
        Typed::Integer(number) => number.to_string(),
        Typed::Enumerated(name) => name.clone(),
        Typed::Text(text) => quoted_text(text),
        Typed::Null => "NULL".to_string(),
        Typed::Other(value) => notation(value),
    }
}

// ----------------------------------------------------------------------
// The check of a specification

/// The forms of the elements of a constraint (X.680 51.1), of which
/// each type may have some (Tables 11 and 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    SingleValue,
    ContainedSubtype,
    /// A value range, and, of the time types, a duration range, a time
    /// point range and a recurrence range, which are written as one
    /// (X.680 51.11 to 51.13).
    ValueRange,
    SizeConstraint,
    PermittedAlphabet,
    /// Inner subtyping of a type of one inner type, `WITH COMPONENT`
    /// (X.680 51.8.4).
    WithComponent,
    /// Inner subtyping of a type of several, `WITH COMPONENTS` (X.680
    /// 51.8.5).
    WithComponents,
    PatternConstraint,
}

impl Form {
    fn name(self) -> &'static str {
        match self {
            Form::SingleValue => "a single value",
            Form::ContainedSubtype => "a contained subtype",
            Form::ValueRange => "a range of values",
            Form::SizeConstraint => "SIZE",
            Form::PermittedAlphabet => "FROM",
            Form::WithComponent => "WITH COMPONENT",
            Form::WithComponents => "WITH COMPONENTS",
            Form::PatternConstraint => "PATTERN",
        }
    }
}

/// Whether a type of `kind` may have a constraint of `form`, as Tables 11
/// and 12 of X.680 51.1 tell, or `None` if the compiler can not tell, as
/// of an open type. A range of a restricted character string type is
/// only in its `FROM` (`permits_in_alphabet()`).
pub(crate) fn permits(kind: &Kind, form: Form) -> Option<bool> {
    use Form::*;

    // Of each type: single value, contained subtype, value range, size
    // constraint, permitted alphabet, inner subtyping and pattern
    // constraint.
    let (single, contained, range, size, alphabet, inner, pattern) = match kind {
        Kind::Boolean
        | Kind::Enumerated(_)
        | Kind::Null
        | Kind::ObjectIdentifier
        | Kind::RelativeOid => (true, true, false, false, false, false, false),
        Kind::Integer(_) => (true, true, true, false, false, false, false),
        Kind::Real => (true, true, true, false, false, true, false),
        Kind::BitString(_) | Kind::OctetString => (true, true, false, true, false, false, false),
        Kind::Text(_) => (true, true, false, true, true, false, true),
        Kind::Time("UTCTime" | "GeneralizedTime") => {
            (true, true, false, false, false, false, false)
        }
        Kind::Time("ObjectDescriptor") => (true, true, false, true, true, false, false),
        // The time type (Table 12), of which a duration range, a time
        // point range and a recurrence range are ranges of values, and
        // inner subtyping is of durations only (38.4.4): DURATION is
        // one, and a TIME may be.
        Kind::Time("DURATION") => (true, true, true, false, false, true, false),
        Kind::Time("TIME") if form == WithComponents => return None,
        Kind::Time(_) => (true, true, true, false, false, false, false),
        Kind::Sequence(_) | Kind::Set(_) | Kind::Choice(_) => {
            (true, true, false, false, false, true, false)
        }
        Kind::SequenceOf(..) | Kind::SetOf(..) => (true, true, false, true, false, true, false),
        Kind::Structured("CHARACTER STRING") => (true, false, false, true, false, true, false),
        // EXTERNAL and EMBEDDED PDV.
        Kind::Structured(_) => (true, false, false, false, false, true, false),
        // A type constraint alone (51.6), which is read as a contained
        // subtype.
        Kind::Open(_) => return None,
    };
    let of_one = matches!(kind, Kind::SequenceOf(..) | Kind::SetOf(..));

    Some(match form {
        SingleValue => single,
        ContainedSubtype => contained,
        ValueRange => range,
        SizeConstraint => size,
        PermittedAlphabet => alphabet,
        WithComponent => inner && of_one,
        WithComponents => inner && !of_one,
        PatternConstraint => pattern,
    })
}

/// Fails at a form of constraint in `set` that an open type can not have:
/// any but a type constraint, a type alone (X.680 51.6, Table 11).
fn open_type_forms(set: &ElementSet) -> Result<(), String> {
    let form = match set {
        ElementSet::Union(sets) | ElementSet::Intersection(sets) => {
            return sets.iter().try_for_each(open_type_forms);
        }
        ElementSet::Except(set, exclusions) => {
            open_type_forms(set)?;

            return open_type_forms(exclusions);
        }
        ElementSet::All(exclusions) => return open_type_forms(exclusions),
        ElementSet::Element(element) => match element {
            Element::ContainedSubtype {
                includes: false, ..
            } => return Ok(()),
            Element::ContainedSubtype { .. } => Form::ContainedSubtype,
            Element::Value(Value::Range(..)) => Form::ValueRange,
            Element::Value(_) => Form::SingleValue,
            Element::Size(_) => Form::SizeConstraint,
            Element::PermittedAlphabet(_) => Form::PermittedAlphabet,
            Element::Pattern(_) => Form::PatternConstraint,
            Element::InnerType(_) => Form::WithComponent,
            Element::InnerTypes { .. } => Form::WithComponents,
        },
    };

    Err(format!(
        "has {}, which a constraint of an open type can not have, but a type alone (X.680 51.6, \
         Table 11)",
        form.name()
    ))
}

/// Whether a range may be in the `FROM` of a restricted character string
/// type (X.680 51.4.2, Table 11 a).
pub(crate) fn permits_in_alphabet(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Text(
            "BMPString"
                | "IA5String"
                | "NumericString"
                | "PrintableString"
                | "VisibleString"
                | "ISO646String"
                | "UTF8String"
                | "UniversalString"
        )
    )
}

/// Where something checked is: its path from the assignment, as
/// `T.member[]` for the elements of a member, its module and its place.
struct At<'p> {
    /// The assignment it is in, as `type 'T' in module 'M'`.
    root: String,
    /// What a message tells after its place: of a type given actual
    /// parameters, which and where.
    note: String,
    /// The module the names in it are looked up in: that of the type, as
    /// of one a parameterized type of another module is with its actual
    /// parameters.
    scope: usize,
    path: &'p str,
    module: usize,
    location: Option<ast::Location>,
}

impl<'a> Values<'a> {
    /// Where something is, as a message tells it after what it is.
    fn place(files: Option<&[String]>, location: Option<ast::Location>) -> String {
        let Some((source, line, column)) = location else {
            return String::new();
        };
        let file = files
            .and_then(|files| files.get(source))
            .map(|name| format!("in '{name}' "))
            .unwrap_or_default();

        format!(", {file}at line {line}, column {column}")
    }

    /// Fails at the first value, in the order of the modules and of
    /// their assignments, that is surely not of its type: a default of a
    /// member, a value assignment, a number of a named number, a named
    /// bit or an item of an enumeration, or a single value of a
    /// constraint; at two named numbers, named bits or items with the
    /// same name, or two named numbers or named bits with the same
    /// number; and at a constraint of a form its type can not have. What
    /// it tells is kept, to be told with what `check_instances()` tells.
    pub(crate) fn check_written(&self, files: Option<&[String]>) -> Result<(), String> {
        self.resolve_in_order();

        for (m, module) in self.modules.iter().enumerate() {
            for assignment in &module.types {
                let names: Vec<String> = assignment
                    .type_
                    .common
                    .parameters
                    .iter()
                    .flatten()
                    .map(|p| p.name.clone())
                    .collect();
                let dummies = assignment
                    .type_
                    .common
                    .parameters
                    .as_ref()
                    .map(|_| (m, &names[..]));
                let at = At {
                    note: String::new(),
                    root: format!("type '{}' in module '{}'", assignment.name, module.name),
                    path: &assignment.name,
                    module: m,
                    scope: m,
                    location: assignment.location,
                };

                self.check_type(&assignment.type_, &at, dummies, files)?;
            }

            for (v, assignment) in module.values.iter().enumerate() {
                if self.type_of_value(m, v).is_none() {
                    continue;
                }

                let place = Self::place(files, assignment.location);
                let subject = format!("Value '{}' in module '{}'", assignment.name, module.name);
                let (value, why) = match self.assigned(m, v) {
                    Ok(_) => continue,
                    Err(Problem::NotOfType(value, why)) => (value, why),
                    Err(problem) => {
                        self.tell(&problem, &subject, &subject, &place);
                        continue;
                    }
                };

                // A value defined by itself is told from itself.
                if why.starts_with(DEFINED_BY_ITSELF) && value == format!("'{}'", assignment.name) {
                    return Err(format!(
                        "Value {value} in module '{}' {why}{place}.",
                        module.name
                    ));
                }

                return Err(format!(
                    "Value '{}' in module '{}' is {value}, which {why}{place}.",
                    assignment.name, module.name
                ));
            }

            for class in &module.object_classes {
                let names: Vec<String> = class
                    .parameters
                    .iter()
                    .flatten()
                    .map(|p| p.name.clone())
                    .collect();
                let dummies = class.parameters.as_ref().map(|_| (m, &names[..]));

                for field in &class.fields {
                    if field.kind() != ast::FieldKind::Value {
                        continue;
                    }

                    let path = format!("{}.{}", class.name, field.name);
                    let at = At {
                        note: String::new(),
                        root: format!("class '{}' in module '{}'", class.name, module.name),
                        path: &path,
                        module: m,
                        scope: m,
                        location: field.location.or(class.location),
                    };

                    self.check_type(&field.type_, &at, dummies, files)?;
                }
            }
        }

        Ok(())
    }

    /// Fails at the first value of a type, of the modules once their
    /// parameterized types are given their actual parameters, that is
    /// surely not of its type, as `check()` fails, with what `notes` tells
    /// of the type assignment it is in after its place. What is not read
    /// is told with what `written` told of the modules as written
    /// (`check_written()`), once for each assignment and each module not
    /// given, as `check()` tells it: what is not read only once a type is
    /// given its actual parameters, as a value in braces given for a
    /// dummy value, is not left untold.
    pub(crate) fn check_instances(
        &self,
        files: Option<&[String]>,
        notes: &HashMap<(usize, String), String>,
        written: &Values,
    ) -> Result<Vec<Warning>, String> {
        self.told.replace(written.told.take());
        self.told_once.replace(written.told_once.take());
        self.limits.replace(written.limits.take());
        self.reals.replace(written.reals.take());
        self.resolve_in_order();

        for (m, module) in self.modules.iter().enumerate() {
            for assignment in &module.types {
                let at = At {
                    note: notes
                        .get(&(m, assignment.name.clone()))
                        .cloned()
                        .unwrap_or_default(),
                    root: format!("type '{}' in module '{}'", assignment.name, module.name),
                    path: &assignment.name,
                    module: m,
                    scope: m,
                    location: assignment.location,
                };

                self.check_type(&assignment.type_, &at, None, files)?;
            }
        }

        for (m, module) in self.modules.iter().enumerate() {
            for (v, assignment) in module.values.iter().enumerate() {
                // What was checked as written is told already; what was not
                // is of a type given actual parameters.
                if self.type_of_value(m, v).is_none() {
                    continue;
                }

                if let Err(Problem::NotOfType(value, why)) = self.assigned(m, v) {
                    let note = notes
                        .get(&(m, format!("value {}", assignment.name)))
                        .cloned()
                        .unwrap_or_default();

                    return Err(format!(
                        "Value '{}' in module '{}' is {value}, which {why}{}{note}.",
                        assignment.name,
                        module.name,
                        Self::place(files, assignment.location)
                    ));
                }
            }
        }

        Ok(self.told())
    }

    /// Tells, as a warning, a problem that is not that a value is not of
    /// its type, of `subject` in the assignment `root`, at `place`: what
    /// the compiler does not read, or is imported from a module that is
    /// not given, as a `NotRead`, once for each assignment and once for
    /// each module not given, with how many more there are; a constraint
    /// no runtime checks, as a `NotRead` too, once for each member, with
    /// how many more it has; and what meets a limit of the compiler, once
    /// for each assignment, the first five. What is not followed here, as
    /// a dummy parameter, is not told.
    fn tell(&self, problem: &Problem, subject: &str, root: &str, place: &str) {
        let not_read = crate::information::NOT_READ;
        let (kind, once, message) = match problem {
            Problem::Unresolved(why) => (
                not_read,
                root.to_string(),
                format!("{subject} is not read: {why}; it is not checked{place}."),
            ),
            Problem::Imported(why, from) => (
                not_read,
                format!("module {from}"),
                format!(
                    "{subject} is not read: {why}; it is not checked, nor is what else is of \
                     that module{place}."
                ),
            ),
            Problem::Limit(why) => (
                crate::information::LIMIT_REACHED,
                root.to_string(),
                format!(
                    "{subject} meets a limit of the compiler: {why}; it is not checked further{place}."
                ),
            ),
            Problem::NotEnforced(why) => (
                crate::information::LIMIT_REACHED,
                format!("enforced {root}"),
                format!("{subject} is not enforced: {why}; no runtime checks it{place}."),
            ),
            Problem::Unchecked(why, Carried::Nothing) => (
                not_read,
                format!("{UNCHECKED}{root}: {subject}"),
                format!("{subject} is not read: {why}; it is not checked{place}."),
            ),
            Problem::Unchecked(why, Carried::SingleValues) => (
                not_read,
                format!("{UNCHECKED}{root}: {subject}"),
                format!(
                    "{subject} is not enforced: {why}; the JSON Schema and the XML Schema of \
                     asnkitcc schema have it if the constraints of the type permit single \
                     values alone, and are not extensible{place}."
                ),
            ),
            Problem::Unchecked(why, Carried::RealValues) => (
                not_read,
                format!("{UNCHECKED}{root}: {subject}"),
                format!(
                    "{subject} is not enforced: {why}; the schemas of asnkitcc schema have what \
                     they can of it, and tell what they do not{place}."
                ),
            ),
            // Told apart from the values of the same constraint.
            Problem::Unchecked(why, Carried::RealComponents) => (
                not_read,
                format!("{UNCHECKED}{root}: {subject} WITH COMPONENTS"),
                format!(
                    "{subject} is not enforced: {why}; the schemas of asnkitcc schema have what \
                     they can of it, and tell what they do not{place}."
                ),
            ),
            Problem::NotOfType(..) | Problem::Unfollowed(_) => return,
        };

        if let Some((_, more)) = self.told_once.borrow_mut().get_mut(&(kind, once.clone())) {
            *more += 1;

            return;
        }

        // Of the warnings of a limit, the first are told, and then how
        // many more there are.
        if let Problem::Limit(_) = problem {
            let (count, why) = &mut *self.limits.borrow_mut();

            *count += 1;
            *why = match problem {
                Problem::Limit(limit) => limit.clone(),
                _ => why.clone(),
            };

            if *count > SHOWN {
                return;
            }
        }

        let at = self.told.borrow().len();

        self.told_once.borrow_mut().insert((kind, once), (at, 0));
        self.told.borrow_mut().push(Warning {
            kind: kind.to_string(),
            message,
        });
    }

    /// The warnings told, with how many more values met a limit than were
    /// told.
    pub(crate) fn told(&self) -> Vec<Warning> {
        let mut told = self.told.take();

        // How many more each `NotRead` stands for.
        for ((kind, once), (at, more)) in self.told_once.borrow().iter() {
            if *kind != crate::information::NOT_READ || *more == 0 {
                continue;
            }

            let more = match (once.strip_prefix("module "), *more) {
                _ if once.starts_with(UNCHECKED) => match *more {
                    1 => " One more value or PATTERN in it is not checked by any runtime either."
                        .to_string(),
                    more => format!(
                        " {more} more values or PATTERNs in it are not checked by any runtime \
                         either."
                    ),
                },
                (None, 1) => " One more thing in it is not read, which is not told.".to_string(),
                (None, more) => {
                    format!(" {more} more things in it are not read, which are not told.")
                }
                (Some(module), 1) => format!(
                    " One more name imported from module '{module}' is not read, which is not told."
                ),
                (Some(module), more) => format!(
                    " {more} more names imported from module '{module}' are not read, which are not \
                     told."
                ),
            };

            told[*at].message.push_str(&more);
        }
        told.extend(crate::limited_reals(
            self.reals
                .borrow()
                .iter()
                .map(|(module, written, double)| {
                    let written = crate::source::shown_number(written);

                    format!(
                        "The number {written}, a value of a REAL in module '{module}', is held \
                         as {double:e}, the double of IEEE 754 nearest it, which is not it: asnkit \
                         holds a REAL as such a double, a limit of asnkit."
                    )
                })
                .collect(),
        ));

        let (count, why) = &*self.limits.borrow();

        if *count > SHOWN {
            told.push(Warning {
                kind: crate::information::LIMIT_REACHED.to_string(),
                message: format!(
                    "{} more values meet a limit of the compiler, which are not told: {why}.",
                    count - SHOWN
                ),
            });
        }

        told
    }

    /// Checks a type written as the setting of a type field of an object,
    /// or as the default of a type field of a class, as the type of a type
    /// assignment is checked: the values in it, and the names of the
    /// members of each list in it (X.680 25.14, 27.4, 29.10). `path` names
    /// it, as `c.&T`, in the assignment `root`, written in `module`.
    pub(crate) fn check_type_setting(
        &self,
        type_: &'a Type,
        module: usize,
        root: &str,
        path: &str,
        location: Option<ast::Location>,
        files: Option<&[String]>,
    ) -> Result<(), String> {
        let at = At {
            note: String::new(),
            root: root.to_string(),
            path,
            module,
            scope: module,
            location,
        };

        self.check_type(type_, &at, None, files)?;
        self.member_names_of(type_, path, module, location, files)
    }

    /// Fails at the first list of members in `type_`, or in a type in it,
    /// with two of the same name, of those written in it.
    fn member_names_of(
        &self,
        type_: &Type,
        path: &str,
        module: usize,
        location: Option<ast::Location>,
        files: Option<&[String]>,
    ) -> Result<(), String> {
        let (items, what, clause) = match &type_.body {
            Body::Sequence(items) => (items, "SEQUENCE", "X.680 25.14"),
            Body::Set(items) => (items, "SET", "X.680 25.14 and 27.4"),
            Body::Choice(items) => (items, "CHOICE", "X.680 29.10"),
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
                return self.member_names_of(
                    element,
                    &format!("{path}[]"),
                    module,
                    location,
                    files,
                );
            }
            _ => return Ok(()),
        };
        let members: Vec<&ast::Member> = items
            .iter()
            .flat_map(|item| match item {
                MemberItem::Member(member) => vec![member],
                MemberItem::Group(group) => group
                    .iter()
                    .filter_map(|item| match item {
                        MemberItem::Member(member) => Some(member),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            })
            .collect();
        let mut seen = HashSet::new();

        for member in &members {
            if !seen.insert(member.name.as_str()) {
                let named = match what {
                    "CHOICE" => "alternatives",
                    _ => "members",
                };

                return Err(format!(
                    "Type '{path}' in module '{}' has two {named} named '{}', which a {what} may \
                     not have ({clause}){}.",
                    self.modules[module].name,
                    member.name,
                    Self::place(files, member.location.or(location))
                ));
            }
        }

        for member in members {
            let path = format!("{path}.{}", member.name);

            self.member_names_of(
                &member.type_,
                &path,
                module,
                member.location.or(location),
                files,
            )?;
        }

        Ok(())
    }

    /// Checks a type and the types in it.
    fn check_type(
        &self,
        type_: &'a Type,
        at: &At,
        dummies: Dummies,
        files: Option<&[String]>,
    ) -> Result<(), String> {
        let module_name = &self.modules[at.module].name;
        let place = Self::place(files, at.location);
        // The names in it are those of the module of the type.
        let at = &At {
            root: at.root.clone(),
            note: at.note.clone(),
            scope: self.context(type_, at.scope).unwrap_or(at.scope),
            path: at.path,
            module: at.module,
            location: at.location,
        };

        // Told at the named number, the named bit or the item at fault.
        self.check_numbers(type_, at, dummies, &place, files)
            .map_err(|(message, location)| {
                let place = Self::place(files, location.or(at.location));

                format!("{message}{place}{}.", at.note)
            })?;
        self.check_actual_values(type_, at, dummies, &place)
            .map_err(|message| format!("{message}{place}{}.", at.note))?;

        if let Some(constraints) = &type_.common.constraints {
            self.check_constraints(type_, constraints, at, dummies, &place)
                .map_err(|message| {
                    format!(
                        "The constraint of '{}' in module '{module_name}' {message}{place}{}.",
                        at.path, at.note
                    )
                })?;
        }

        match &type_.body {
            Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => {
                for item in items {
                    let members: Vec<&ast::Member> = match item {
                        MemberItem::Member(member) => vec![member],
                        MemberItem::Group(group) => group
                            .iter()
                            .filter_map(|item| match item {
                                MemberItem::Member(member) => Some(member),
                                _ => None,
                            })
                            .collect(),
                        _ => Vec::new(),
                    };

                    for member in members {
                        let path = format!("{}.{}", at.path, member.name);
                        let inner = At {
                            root: at.root.clone(),
                            note: at.note.clone(),
                            path: &path,
                            module: at.module,
                            scope: at.scope,
                            location: member.location.or(at.location),
                        };

                        if let Some(default) = &member.default {
                            let place = Self::place(files, inner.location);

                            let default = written_value(default, member.source.written.as_deref());

                            match self.typed(&default, at.scope, &member.type_, at.scope, dummies) {
                                Err(Problem::NotOfType(value, why)) => {
                                    return Err(format!(
                                        "The default of '{path}' in module '{module_name}' is \
                                         {value}, which {why}{place}{}.",
                                        at.note
                                    ));
                                }
                                Err(problem) => self.tell(
                                    &problem,
                                    &format!("The default of '{path}' in module '{module_name}'"),
                                    &at.root,
                                    &format!("{place}{}", at.note),
                                ),
                                Ok(_) => {}
                            }
                        }

                        self.check_type(&member.type_, &inner, dummies, files)?;
                    }
                }
            }
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
                let path = format!("{}[]", at.path);
                let inner = At {
                    root: at.root.clone(),
                    note: at.note.clone(),
                    path: &path,
                    module: at.module,
                    scope: at.scope,
                    location: at.location,
                };

                self.check_type(element, &inner, dummies, files)?;
            }
            _ => {}
        }

        Ok(())
    }

    /// Checks the named numbers of an INTEGER, the named bits of a BIT
    /// STRING and the items of an ENUMERATED: a number by reference is
    /// one of an INTEGER (X.680 19.4, 20.2, 22.3), and of a bit is not
    /// negative (X.680 22.3); no two have the same name (X.680 19.6,
    /// 20.2, 22.5), nor two named numbers or named bits the same number
    /// (X.680 19.5, 22.4).
    fn check_numbers(
        &self,
        type_: &Type,
        at: &At,
        dummies: Dummies,
        place: &str,
        files: Option<&[String]>,
    ) -> Result<(), (String, Option<ast::Location>)> {
        let (what, numbers): (&str, Vec<&NamedNumber>) = match &type_.body {
            Body::Integer(Some(numbers)) => ("named number", numbers.iter().collect()),
            Body::BitString(Some(bits)) => ("named bit", bits.iter().collect()),
            Body::Enumerated(items) => (
                "item",
                items
                    .iter()
                    .filter_map(|item| match item {
                        EnumItem::Number(number) => Some(number),
                        EnumItem::ExtensionMarker => None,
                    })
                    .collect(),
            ),
            _ => return Ok(()),
        };
        let is_bit = matches!(type_.body, Body::BitString(_));
        let subject = format!("'{}' in module '{}'", at.path, self.modules[at.module].name);
        // Each number told, which is that of each item before it, but
        // those not known.
        let mut told: HashMap<BigInt, &NamedNumber> = HashMap::new();
        let mut names: HashMap<&str, &NamedNumber> = HashMap::new();
        // Where the first of two is, as a message tells it after the
        // place of the second.
        let first = |number: &NamedNumber| {
            Self::place(files, number.location.0)
                .strip_prefix(", ")
                .map(|place| format!(", the first {place}"))
                .unwrap_or_default()
        };
        // The greatest number after the extension marker so far, and of
        // which item.
        let mut greatest: Option<(BigInt, &str)> = None;
        // How many items are in the root of an enumeration.
        let root = match &type_.body {
            Body::Enumerated(items) => items
                .iter()
                .position(|item| matches!(item, EnumItem::ExtensionMarker))
                .unwrap_or(items.len()),
            _ => numbers.len(),
        };

        for (index, number) in numbers.iter().enumerate() {
            self.count_step();

            let here = number.location.0;
            let at_fault = |message: String| Err((message, here));

            if let Some(other) = names.insert(&number.name, number) {
                return at_fault(format!(
                    "Type {subject} has two {what}s '{}', where each has a name of its own{}, and \
                     the second",
                    number.name,
                    first(other)
                ));
            }

            let value = match &number.number {
                Value::Number(value) => match integer_of(value) {
                    Some(value) => value,
                    None => continue,
                },
                Value::Identifier(name) => match self.referred(name, at.scope, dummies) {
                    Ok(Typed::Integer(value)) => value,
                    Ok(other) => {
                        return at_fault(format!(
                            "The number of {what} '{}' of {subject} is '{name}' ({}), which is \
                             not a value of INTEGER",
                            number.name,
                            describe_typed(&other)
                        ));
                    }
                    Err(Problem::NotOfType(value, why)) => {
                        return at_fault(format!(
                            "The number of {what} '{}' of {subject} is {value}, which {why}",
                            number.name
                        ));
                    }
                    Err(problem) => {
                        self.tell(
                            &problem,
                            &format!("The number of {what} '{}' of {subject}", number.name),
                            &at.root,
                            place,
                        );

                        continue;
                    }
                },
                _ => continue,
            };

            if is_bit && value < BigInt::ZERO {
                return at_fault(format!(
                    "The number of {what} '{}' of {subject} is {value}, which is negative, and \
                     the number of a bit is not",
                    number.name
                ));
            }

            // What the runtimes hold the number in, which is a limit of
            // asnkit and not of ASN.1.
            let held = match &type_.body {
                Body::BitString(_) => u64::try_from(&value)
                    .is_ok()
                    .then_some(())
                    .ok_or("0 to 2^64 - 1"),
                Body::Enumerated(_) => i64::try_from(&value)
                    .is_ok()
                    .then_some(())
                    .ok_or("-2^63 to 2^63 - 1"),
                _ => Ok(()),
            };

            if let Err(range) = held {
                return at_fault(format!(
                    "The number of {what} '{}' of {subject} is {value}, beyond what asnkit holds \
                     the numbers of {what}s in, from {range}",
                    number.name
                ));
            }

            if let Some(other) = told.get(&value) {
                return at_fault(format!(
                    "Type {subject} has the number {value} for two {what}s, '{}' and '{}', \
                     where each has a number of its own{}, and the second",
                    other.name,
                    number.name,
                    first(other)
                ));
            }

            // After the extension marker, each is greater than those
            // before it there (X.680 20.4).
            if index >= root {
                if let Some((before, other)) = &greatest
                    && value < *before
                {
                    return at_fault(format!(
                        "Type {subject} has the number {value} for {what} '{}' after the \
                         extension marker, which is not greater than {before} of '{other}' \
                         before it there",
                        number.name
                    ));
                }

                greatest = Some((value.clone(), &number.name));
            }

            told.insert(value, number);
        }

        Ok(())
    }

    /// Checks each actual parameter that `type_` gives a dummy value of the
    /// parameterized type it names, which is a value of its governor (X.683
    /// 9.2, 9.3), with the type given for the governor if that is a dummy
    /// too. One that is not is an error, and what is not read is told.
    fn check_actual_values(
        &self,
        type_: &'a Type,
        at: &At,
        dummies: Dummies,
        place: &str,
    ) -> Result<(), String> {
        let (Body::Referenced(name), Some(actuals)) =
            (&type_.body, &type_.common.actual_parameters)
        else {
            return Ok(());
        };
        let Some((pm, pt)) = self.lookup.at(at.scope, Section::Type, name) else {
            return Ok(());
        };
        let Some(parameters) = &self.modules[pm].types[pt].type_.common.parameters else {
            return Ok(());
        };

        for (index, (parameter, actual)) in parameters.iter().zip(actuals).enumerate() {
            let Some(governor) = &parameter.governor else {
                continue;
            };
            // `TRUE`, `FALSE`, `NULL` and the special values of a REAL
            // given are read as types.
            let value = match actual {
                Value::Type(given) => match &given.body {
                    Body::Referenced(word) | Body::Builtin(word)
                        if given.common == ast::Common::default() =>
                    {
                        match word.as_str() {
                            "TRUE" => Value::Bool(true),
                            "FALSE" => Value::Bool(false),
                            "NULL" => Value::Null,
                            "PLUS-INFINITY" => Value::PlusInfinity,
                            "MINUS-INFINITY" => Value::MinusInfinity,
                            "NOT-A-NUMBER" => Value::NotANumber,
                            _ => continue,
                        }
                    }
                    _ => continue,
                },
                Value::Object(_) | Value::ObjectSet(_) | Value::UnresolvedObject(_) => continue,
                // What the parser did not read, which is no object.
                Value::UnsupportedValue => {
                    self.tell(
                        &Problem::Unresolved(
                            "it is written in a form the compiler does not read as an actual \
                             parameter"
                                .to_string(),
                        ),
                        &format!("Actual parameter {} of '{name}' in {}", index + 1, at.root),
                        &at.root,
                        place,
                    );

                    continue;
                }
                other => other.clone(),
            };
            // The governor, or the type given for it if it is a dummy.
            let (governor, module) = match &governor.body {
                Body::Referenced(dummy) if parameters.iter().any(|p| &p.name == dummy) => {
                    let given = parameters
                        .iter()
                        .position(|p| &p.name == dummy)
                        .and_then(|at| actuals.get(at));

                    match given {
                        Some(Value::Type(given)) => (given.as_ref(), at.scope),
                        _ => continue,
                    }
                }
                // Of a class, the parameter is an object or a set.
                Body::Referenced(class) if self.lookup.at(pm, Section::Class, class).is_some() => {
                    continue;
                }
                _ => (governor, pm),
            };

            match self.typed(&value, at.scope, governor, module, dummies) {
                Err(Problem::NotOfType(value, why)) => {
                    return Err(format!(
                        "Actual parameter {} of '{name}' in {} is {value}, which {why}",
                        index + 1,
                        at.root
                    ));
                }
                Err(problem) => self.tell(
                    &problem,
                    &format!("Actual parameter {} of '{name}' in {}", index + 1, at.root),
                    &at.root,
                    place,
                ),
                Ok(_) => {}
            }
        }

        Ok(())
    }

    /// Whether a type is the type of a field of a class, as `C.&T`, or
    /// refers to one, through references each followed once.
    fn is_of_class_field(&self, type_: &Type, module: usize) -> bool {
        let mut seen: HashSet<(usize, usize)> = HashSet::new();
        let (mut type_, mut module) = (type_, module);

        loop {
            let Body::Referenced(name) = &type_.body else {
                return false;
            };

            if name.contains('&') {
                return true;
            }

            let Some(found) = self.lookup.at(module, Section::Type, name) else {
                return false;
            };

            if !seen.insert(found) {
                return false;
            }

            (type_, module) = (&self.modules[found.0].types[found.1].type_, found.0);
        }
    }

    /// Checks the elements of the constraints of a type, as told after
    /// `The constraint of 'T' in module 'M'`.
    fn check_constraints(
        &self,
        type_: &'a Type,
        constraints: &[Constraint],
        at: &At,
        dummies: Dummies,
        place: &str,
    ) -> Result<(), String> {
        // The type of a field of a class is one of its own (Table 11),
        // of which a constraint is most often a table constraint. That of a
        // type field is an open type, which has a type constraint only
        // (51.6, Table 11); of one of values, the forms of the type of the
        // field are not held to the row of the object class field type.
        if self.is_of_class_field(type_, at.scope) {
            if let Ok(chain) = self.chain(type_, at.scope, dummies)
                && matches!(chain.kind, Kind::Open(_))
            {
                for constraint in constraints {
                    if let Constraint::ElementSetSpecs {
                        root, additions, ..
                    } = constraint
                    {
                        for set in std::iter::once(root).chain(additions) {
                            open_type_forms(set)?;
                        }
                    }
                }
            }

            // Only that of a field of values, written as such, is not
            // looked into.
            if matches!(&type_.body, Body::Referenced(name) if name.contains('&')) {
                return Ok(());
            }
        }

        let Ok(chain) = self.chain(type_, at.scope, dummies) else {
            return Ok(());
        };
        // The type the values of the constraint are of, without what the
        // constraints permit.
        let parent = Chain {
            kind: chain.kind,
            module: chain.module,
            sure: Sure::default(),
            inner: Vec::new(),
        };
        let what = type_description(type_, &chain.kind);

        for constraint in constraints {
            if let Constraint::ElementSetSpecs {
                root, additions, ..
            } = constraint
            {
                let told = |problem: &Problem| {
                    let subject = format!(
                        "The constraint of '{}' in module '{}'",
                        at.path, self.modules[at.module].name
                    );

                    self.tell(problem, &subject, &at.root, place);
                };

                for set in std::iter::once(root).chain(additions) {
                    self.check_set(set, &parent, &what, (at.scope, dummies), false, &told)?;
                    self.tell_unenforced(set, &parent, dummies, Some(at.scope), &told);
                }
            }
        }

        Ok(())
    }

    /// Tells what of a set of a constraint of a type of `parent` no
    /// runtime enforces, as a `NotRead`, in it and in the constraints of
    /// its `WITH COMPONENT` and `WITH COMPONENTS`, of which `scope` is
    /// `None`, and else the module the constraint is written in: a single
    /// value and a range of a type that is not an INTEGER (none is
    /// checked, as they are not visible to PER, X.691 10.3.14, 10.3.17,
    /// 10.3.18, and only a single value of a restricted character string
    /// type, in quotes or by reference, and the values of a REAL, of a
    /// type and not of an inner constraint, are written in a compiled
    /// specification, for the schemas), a `PATTERN` (10.3.8), a `WITH
    /// COMPONENTS` of a REAL, and in an inner constraint a value
    /// the parser does not read, which `check_set()` tells of the
    /// constraints of the type itself. A size is an INTEGER and an
    /// alphabet is enforced, which are not looked into, but a SIZE of a
    /// CHARACTER STRING, which is told.
    fn tell_unenforced(
        &self,
        set: &ElementSet,
        parent: &Chain<'a>,
        dummies: Dummies,
        scope: Option<usize>,
        told: &dyn Fn(&Problem),
    ) {
        let name = parent.kind.name();
        let enforced = matches!(parent.kind, Kind::Integer(_) | Kind::Null);
        let inner = scope.is_none();
        // The values of a REAL are written in a compiled specification,
        // for the schemas, of the type and not of an inner constraint.
        let real_values = match parent.kind {
            Kind::Real if !inner => Carried::RealValues,
            _ => Carried::Nothing,
        };

        match set {
            ElementSet::Union(sets) | ElementSet::Intersection(sets) => {
                for set in sets {
                    self.tell_unenforced(set, parent, dummies, scope, told);
                }
            }
            ElementSet::Except(set, exclusions) => {
                self.tell_unenforced(set, parent, dummies, scope, told);
                self.tell_unenforced(exclusions, parent, dummies, scope, told);
            }
            ElementSet::All(exclusions) => {
                self.tell_unenforced(exclusions, parent, dummies, scope, told)
            }
            ElementSet::Element(element) => match element {
                Element::Value(value) if is_unread(value) && inner => {
                    told(&Problem::Unresolved(
                        "it has a single value in braces, or of a CHOICE, which the compiler \
                         does not read in a constraint"
                            .to_string(),
                    ));
                }
                Element::Value(value) if is_unread(value) => {}
                Element::Value(Value::ExtensionMarker) => {}
                Element::Value(Value::Range(..)) if !enforced => {
                    told(&Problem::Unchecked(
                        format!("it has a range of {name}, which no runtime checks"),
                        real_values,
                    ));
                }
                Element::Value(value) if !enforced => {
                    let written = match parent.kind {
                        Kind::Text(_)
                            if scope
                                .is_some_and(|module| self.is_quoted(value, module, dummies)) =>
                        {
                            Carried::SingleValues
                        }
                        _ => real_values,
                    };

                    told(&Problem::Unchecked(
                        format!("it has a single value of {name}, which no runtime checks"),
                        written,
                    ));
                }
                Element::Pattern(_) => {
                    told(&Problem::Unchecked(
                        "it has a PATTERN, which no runtime checks".to_string(),
                        Carried::Nothing,
                    ));
                }
                // Of which OER looks at the parts, if it is of the type
                // itself, to write it as a double of IEEE 754 (X.696 12),
                // which it does not check; not in an inner constraint.
                Element::InnerTypes { .. } if matches!(parent.kind, Kind::Real) => {
                    told(&match inner {
                        true => Problem::Unchecked(
                            "it has a WITH COMPONENTS of REAL, which no runtime checks".to_string(),
                            Carried::Nothing,
                        ),
                        false => Problem::Unchecked(
                            "it has a WITH COMPONENTS of REAL, which no runtime checks: OER \
                             looks at it only to choose whether to write the REAL as a binary32 \
                             or a binary64 of IEEE 754 (X.696 12)"
                                .to_string(),
                            Carried::RealComponents,
                        ),
                    });
                }
                Element::Size(_)
                    if inner && matches!(parent.kind, Kind::Structured("CHARACTER STRING")) =>
                {
                    told(&Problem::NotEnforced(
                        "the SIZE of a CHARACTER STRING counts the characters of its character \
                         abstract syntax (X.680 51.5.4), which asnkit does not know"
                            .to_string(),
                    ));
                }
                Element::InnerType(constraint) => {
                    let (Kind::SequenceOf(type_, _) | Kind::SetOf(type_, _)) = parent.kind else {
                        return;
                    };

                    if let Ok(element) = self.chain(type_, parent.module, dummies) {
                        self.tell_unenforced_in(constraint, &element, dummies, told);
                    }
                }
                Element::InnerTypes { components, .. } => {
                    let associated;
                    let parent = match parent.kind {
                        Kind::Structured("CHARACTER STRING") => {
                            associated = associated_chain(parent);
                            &associated
                        }
                        _ => parent,
                    };
                    let (Kind::Sequence(items) | Kind::Set(items) | Kind::Choice(items)) =
                        parent.kind
                    else {
                        return;
                    };
                    let Some(index) = self.member_index(items, parent.module) else {
                        return;
                    };

                    for component in components {
                        let (Some(constraints), Some(&slot)) = (
                            component.constraints.as_ref(),
                            index.1.get(component.name.as_str()),
                        ) else {
                            continue;
                        };
                        let (member, _, module) = index.0[slot];

                        if let Ok(chain) = self.chain(&member.type_, module, dummies) {
                            for constraint in constraints {
                                self.tell_unenforced_in(constraint, &chain, dummies, told);
                            }
                        }
                    }
                }
                _ => {}
            },
        }
    }

    /// Whether a value, written in `module`, is a string in quotes, or a
    /// reference to one through any number of references, as the compiler
    /// writes the single values of a string (`effective.rs`).
    fn is_quoted(&self, value: &Value, module: usize, dummies: Dummies) -> bool {
        let (mut value, mut module) = (value, module);

        // As deep as `effective.rs` follows them.
        for _ in 0..200 {
            match value {
                Value::Str(_) => return true,
                Value::Identifier(name) => match self.find_value(name, module, None, dummies) {
                    Ok((m, v)) => {
                        value = &self.modules[m].values[v].value;
                        module = m;
                    }
                    Err(_) => return false,
                },
                _ => return false,
            }
        }

        false
    }

    /// `tell_unenforced()` of the sets of a constraint in a `WITH
    /// COMPONENT` or a `WITH COMPONENTS`.
    fn tell_unenforced_in(
        &self,
        constraint: &Constraint,
        parent: &Chain<'a>,
        dummies: Dummies,
        told: &dyn Fn(&Problem),
    ) {
        if let Constraint::ElementSetSpecs {
            root, additions, ..
        } = constraint
        {
            let parent = Chain {
                inner: Vec::new(),
                sure: Sure::default(),
                ..parent.clone()
            };

            for set in std::iter::once(root).chain(additions) {
                self.tell_unenforced(set, &parent, dummies, None, told);
            }
        }
    }

    fn check_set(
        &self,
        set: &ElementSet,
        parent: &Chain<'a>,
        what: &str,
        (module, dummies): (usize, Dummies),
        in_alphabet: bool,
        told: &dyn Fn(&Problem),
    ) -> Result<(), String> {
        let refused = |form: Form| -> Result<(), String> {
            let permitted = match in_alphabet {
                // In a FROM, the four forms of 51.7.3, and ranges of some.
                true => Some(match form {
                    Form::ValueRange => permits_in_alphabet(&parent.kind),
                    Form::SingleValue | Form::ContainedSubtype | Form::SizeConstraint => true,
                    _ => false,
                }),
                false => permits(&parent.kind, form),
            };

            match permitted {
                Some(false) if in_alphabet => Err(format!(
                    "has {} in FROM, which a constraint of {what} can not have",
                    form.name()
                )),
                Some(false) => Err(format!(
                    "has {}, which a constraint of {what} can not have",
                    form.name()
                )),
                _ => Ok(()),
            }
        };
        let value_of = |value: &Value| -> Result<(), String> {
            match self.follow(
                value,
                module,
                Some((&Rc::new(parent.clone()), what)),
                dummies,
            ) {
                Err(Problem::NotOfType(value, why)) => Err(format!("has {value}, which {why}")),
                Err(problem) => {
                    told(&problem);

                    Ok(())
                }
                Ok(_) => Ok(()),
            }
        };

        match set {
            ElementSet::Union(sets) | ElementSet::Intersection(sets) => {
                for set in sets {
                    self.check_set(set, parent, what, (module, dummies), in_alphabet, told)?;
                }
            }
            ElementSet::Except(set, exclusions) => {
                self.check_set(set, parent, what, (module, dummies), in_alphabet, told)?;
                self.check_set(
                    exclusions,
                    parent,
                    what,
                    (module, dummies),
                    in_alphabet,
                    told,
                )?;
            }
            ElementSet::All(exclusions) => {
                self.check_set(
                    exclusions,
                    parent,
                    what,
                    (module, dummies),
                    in_alphabet,
                    told,
                )?;
            }
            ElementSet::Element(element) => match element {
                Element::Value(Value::Range(lower, upper)) => {
                    refused(Form::ValueRange)?;

                    // The bounds of a range of characters are strings, and
                    // of a range of an INTEGER integers, a name of which
                    // is one of an INTEGER (X.680 51.4.2).
                    let names_only = matches!(parent.kind, Kind::Integer(_));
                    // Of a time type, the bounds are values of it (51.11 to
                    // 51.13), as `DATE ("2000-01-01".."2020-12-31")`, and of
                    // a REAL real numbers (51.4.2).
                    let of_time = matches!(parent.kind, Kind::Time(_) | Kind::Real) && !in_alphabet;

                    if in_alphabet || names_only || of_time {
                        for bound in [lower, upper] {
                            let bound = match bound.as_ref() {
                                Value::Excluded(inner) => inner.as_ref(),
                                other => other,
                            };

                            if !matches!(bound, Value::Min | Value::Max)
                                && (!names_only || matches!(bound, Value::Identifier(_)))
                            {
                                value_of(bound)?;
                            }
                        }
                    }
                }
                Element::Value(_) => refused(Form::SingleValue)?,
                Element::ContainedSubtype { .. } => refused(Form::ContainedSubtype)?,
                Element::Size(constraint) => {
                    refused(Form::SizeConstraint)?;

                    if !in_alphabet && matches!(parent.kind, Kind::Structured("CHARACTER STRING")) {
                        told(&Problem::NotEnforced(
                            "the SIZE of a CHARACTER STRING counts the characters of its \
                             character abstract syntax (X.680 51.5.4), which asnkit does not know"
                                .to_string(),
                        ));
                    }

                    // Of sizes, which are those of INTEGER (0..MAX) (51.5.3).
                    if let Constraint::ElementSetSpecs {
                        root, additions, ..
                    } = constraint.as_ref()
                    {
                        let sizes = Chain {
                            kind: Kind::Integer(&[]),
                            module: parent.module,
                            sure: Sure::default(),
                            inner: Vec::new(),
                        };

                        for set in std::iter::once(root).chain(additions) {
                            self.check_set(set, &sizes, "INTEGER", (module, dummies), false, told)?;
                        }
                    }
                }
                Element::PermittedAlphabet(constraint) => {
                    refused(Form::PermittedAlphabet)?;

                    if let Constraint::ElementSetSpecs {
                        root, additions, ..
                    } = constraint.as_ref()
                        && matches!(parent.kind, Kind::Text(_) | Kind::Time("ObjectDescriptor"))
                    {
                        for set in std::iter::once(root).chain(additions) {
                            self.check_set(set, parent, what, (module, dummies), true, told)?;
                        }
                    }
                }
                Element::Pattern(_) => refused(Form::PatternConstraint)?,
                Element::InnerType(_) => refused(Form::WithComponent)?,
                Element::InnerTypes { .. } => refused(Form::WithComponents)?,
            },
        }

        // A single value is one of the parent type (51.2.1); the numbers of
        // an INTEGER are checked as its constraints are worked out, and its
        // names here.
        if let ElementSet::Element(Element::Value(value)) = set
            && is_unread(value)
        {
            told(&Problem::Unresolved(
                "it has a single value in braces, or of a CHOICE, which the compiler does not \
                 read in a constraint"
                    .to_string(),
            ));
        } else if let ElementSet::Element(Element::Value(value)) = set
            && !matches!(value, Value::Range(..))
            && (!matches!(parent.kind, Kind::Integer(_)) || matches!(value, Value::Identifier(_)))
        {
            value_of(value)?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modules(body: &str) -> Vec<Module> {
        let text = format!("M DEFINITIONS ::= BEGIN\n{body}\nEND\n");

        crate::parse_tree(&crate::Input::String(text))
            .unwrap()
            .0
            .modules
    }

    /// The steps of the check of `body`, which compiles.
    fn steps(body: &str) -> usize {
        let modules = modules(body);
        let values = Values::new(&modules);

        values.check_written(None).unwrap();

        values.steps.get()
    }

    /// A value of a type at the end of a way of types that each have the
    /// one before as a contained subtype (X.680 51.3), of integers, of
    /// single values and of sizes, is checked with each chain of a type
    /// worked out one after the other, and not one in another: 30 000 of
    /// them overflowed the stack, which base compiled.
    #[test]
    fn chains_of_contained_subtypes_are_not_followed_in_one_another() {
        let count = 2_000;
        type Way = (&'static str, fn(usize) -> String, &'static str);

        let ways: [Way; 3] = [
            (
                "INTEGER (0..5)",
                |at| format!("A{at} ::= INTEGER (A{})\n", at - 1),
                "3",
            ),
            (
                "BOOLEAN (TRUE)",
                |at| format!("A{at} ::= BOOLEAN (A{})\n", at - 1),
                "TRUE",
            ),
            (
                "OCTET STRING (SIZE (1))",
                |at| format!("A{at} ::= OCTET STRING (A{})\n", at - 1),
                "'00'H",
            ),
        ];

        for (first, way, value) in ways {
            let mut body = format!("A0 ::= {first}\n");

            body.extend((1..count).map(way));
            body.push_str(&format!("x A{} ::= {value}", count - 1));

            let modules = modules(&body);
            let values = Values::new(&modules);

            values.check_written(None).unwrap();

            // That no runtime checks a single value of a BOOLEAN is told,
            // once for each assignment.
            let told = values.told();

            assert!(
                told.iter()
                    .all(|warning| warning.message.contains("which no runtime checks")),
                "{first}: {told:?}"
            );

            let deepest = values.chain_depth.get().1;

            assert!(deepest <= 4, "{first}: {deepest}");
        }
    }

    /// Values of a type with `WITH COMPONENTS` of many components are
    /// each checked in steps that grow with the value and the constraint:
    /// each member was looked for among the components and in the value,
    /// for each value, 19.7 seconds for 200 values of a type of 8000.
    #[test]
    fn with_components_of_many_components_is_checked_in_linear_steps() {
        let count = 1_000;
        let values = 50;
        let members: Vec<String> = (0..count)
            .map(|at| format!("m{at} INTEGER OPTIONAL"))
            .collect();
        let constraints: Vec<String> = (0..count)
            .map(|at| format!("m{at} (0..{})", at + 1))
            .collect();
        let assignments: Vec<String> = (0..count)
            .step_by(count / values)
            .map(|at| format!("u{at} T ::= {{ m{at} 0 }}"))
            .collect();
        let body = format!(
            "S ::= SEQUENCE {{ {} }}\nT ::= S (WITH COMPONENTS {{ ..., {} }})\n{}",
            members.join(", "),
            constraints.join(", "),
            assignments.join("\n")
        );
        let steps = steps(&body);

        assert!(steps <= 20 * (count + values), "{steps}");
    }

    /// Each value of a way of values that each name the next is resolved
    /// once: 20 000 took a step for each value on the way from each, 200
    /// million, and 48 seconds.
    #[test]
    fn each_value_is_resolved_once() {
        let count = 20_000;
        let mut body: String = (0..count)
            .map(|at| format!("v{at} INTEGER ::= v{}\n", at + 1))
            .collect();

        body.push_str(&format!("v{count} INTEGER ::= 1"));

        assert!(steps(&body) <= 3 * count, "{}", steps(&body));

        // Through constraints that name the next, as `v0 INTEGER (0..v1)`,
        // which were followed one in another until the stack ran out, with
        // a step for each value on the way of the integers of the bounds,
        // each once.
        let mut body: String = (0..count)
            .map(|at| format!("v{at} INTEGER (0..v{}) ::= 0\n", at + 1))
            .collect();

        body.push_str(&format!("v{count} INTEGER ::= 1"));

        assert!(steps(&body) <= 4 * count, "{}", steps(&body));
    }

    /// Of 100 000 named numbers, each is compared once with those before
    /// it, where each was compared with each, which took 34 seconds.
    #[test]
    fn named_numbers_are_checked_once_each() {
        let count = 100_000;
        let numbers: Vec<String> = (0..count).map(|at| format!("n{at}({at})")).collect();
        let body = format!("T ::= INTEGER {{ {} }}", numbers.join(", "));

        assert!(steps(&body) <= count + 10, "{}", steps(&body));
    }

    /// The ranges of a constraint are kept merged, so that a set has no
    /// more of them than bounds are written: 40 constraints of two ranges
    /// each, one after the other, made 2^40 ranges, which took all the
    /// memory.
    #[test]
    fn ranges_are_kept_merged() {
        let body = format!("T ::= INTEGER {}", "(MIN..MAX | MIN..MAX)".repeat(40));
        let modules = modules(&body);
        let values = Values::new(&modules);
        let chain = values.chain(&modules[0].types[0].type_, 0, None).unwrap();

        assert_eq!(chain.sure.ints, Some(Ints(vec![(None, None)])));

        let ranges = |pairs: &[(i64, i64)]| {
            Ints::normalised(
                pairs
                    .iter()
                    .map(|(a, b)| (Some(BigInt::from(*a)), Some(BigInt::from(*b))))
                    .collect(),
            )
        };

        // Ranges that overlap or touch are one; one that is empty is none.
        assert_eq!(
            ranges(&[(5, 9), (0, 3), (4, 4), (12, 11)]),
            ranges(&[(0, 9)])
        );
        assert_eq!(
            ranges(&[(0, 3), (5, 9)]).intersection(&ranges(&[(2, 6), (8, 20)])),
            ranges(&[(2, 3), (5, 6), (8, 9)])
        );
    }
}
