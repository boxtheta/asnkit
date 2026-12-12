// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The effective constraints of the types: what the constraints as they
//! are written come to, for the encodings and for checking values.
//!
//! A type has six of them, each a set of values that is a root and is
//! extensible or not: the range of an INTEGER, the size of a string, a
//! BIT STRING, an OCTET STRING, a SEQUENCE OF or a SET OF, the
//! permitted alphabet of a string, the single values of a restricted
//! character string type, the values of a REAL, and the inner type
//! constraint of a SEQUENCE, a SET, a CHOICE, a REAL, a SEQUENCE OF or a
//! SET OF. Each is worked out as X.691 10.3 and B.2.3 and X.696 8.2 say,
//! of the constraints of X.680 49 to 51:
//!
//! - A union or an intersection is that of the sets of each dimension,
//!   and is extensible if one of them is (X.680 50.2, 50.4, X.691
//!   B.2.3.8).
//! - What follows `EXCEPT` is left out (X.691 10.3.21).
//! - A constraint that is not visible, as a single value of a string, a
//!   pattern or a table constraint, is all values in each dimension but
//!   the single values.
//! - The single values are not PER-visible (X.691 10.3.17), and no codec
//!   or runtime uses them: they are for the schemas of `asnkitcc
//!   schema`. Those of a union are those of its parts, and none if a
//!   part permits more than single values, as a size. Those of an
//!   intersection, of `EXCEPT` and of the constraints applied after
//!   others are each value of a part that the whole constraint permits,
//!   with its sizes and its permitted alphabets, which may make them
//!   extensible (X.691 B.2.3.8). A value of which that can not be told,
//!   as one held to a pattern, is kept (`KEEP_UNTOLD`), so that those
//!   written are never fewer than the type permits.
//! - The values of a REAL are not visible either (X.691 10.3.18), and no
//!   codec or runtime checks them: they are for the schemas too. They are
//!   spans of values in the order of X.680 51.4.2 NOTE, in which minus
//!   zero is less than plus zero and NOT-A-NUMBER exceeds PLUS-INFINITY,
//!   so that MAX is NOT-A-NUMBER (51.4.4). A number but zero is of base 2
//!   or of base 10, which are other values (21.3), but JER and the schemas
//!   do not tell them apart: so two sets are kept, those it may have and
//!   those it surely has of either base, and a number written in a
//!   constraint, which is of base 10 (21.8), is one it may have, not one
//!   it surely has, and is not left out by `EXCEPT`. A `WITH COMPONENTS`
//!   may have the numbers but the zeros (21.5 NOTE 2), and what the
//!   compiler does not read, as a value in braces or a user-defined
//!   constraint, may have any value. So the values it may have are never
//!   fewer than the type permits, and are known to be more where they may
//!   be.
//! - `...` makes every dimension of its constraint extensible (X.691
//!   B.2.3.8), and a contained subtype gives the root of its type and not
//!   that it is extensible (X.680 51.3.3).
//! - A constraint applied to a type that has one is applied to its root,
//!   and that the result is extensible depends on it alone (X.680 50.11).
//!   A general constraint, as a table constraint, changes neither.
//! - A permitted alphabet that is extensible is not visible, and the
//!   constraint is as if it had none (X.691 10.3.11, 10.3.20). So the
//!   effective permitted alphabet is never extensible.
//! - An inner type constraint is not PER-visible, but is checked, and
//!   is kept as a union of alternatives, each of which constrains the
//!   presence and the values of components by name (X.680 51.8). An
//!   intersection is the alternatives of each made into one, and a
//!   `WITH COMPONENT` constrains each element with the union or the
//!   intersection of what each part does. What is not known, as a
//!   component that is not found, is all values, so that no value is
//!   rejected that should not be.
//!
//! What is written in a compiled specification is the root of each, as
//! values and ranges, followed by an extension marker if it is
//! extensible.

use std::collections::{BTreeSet, HashMap};

use num_bigint::BigInt;
use serde_json::Number;

use super::{CompileResult, Compiler, is_object_class_type_name};
use crate::ast::*;

/// A bound of a range of integers: no bound below, an integer of any
/// size, or no bound above, in that order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Bound {
    Min,
    Int(BigInt),
    Max,
}

impl Bound {
    fn int(value: i64) -> Bound {
        Bound::Int(BigInt::from(value))
    }

    /// The bound after this one, which is itself if it is no bound.
    fn next(&self) -> Bound {
        match self {
            Bound::Int(value) => Bound::Int(value + 1),
            other => other.clone(),
        }
    }

    /// The bound before this one, which is itself if it is no bound.
    fn previous(&self) -> Bound {
        match self {
            Bound::Int(value) => Bound::Int(value - 1),
            other => other.clone(),
        }
    }
}

/// A set of integers, as ranges in ascending order that neither overlap
/// nor touch.
#[derive(Debug, Clone, PartialEq)]
struct Ints(Vec<(Bound, Bound)>);

impl Ints {
    fn range(lower: Bound, upper: Bound) -> Ints {
        if lower > upper {
            Ints(Vec::new())
        } else {
            Ints(vec![(lower, upper)])
        }
    }

    fn normalized(mut ranges: Vec<(Bound, Bound)>) -> Ints {
        ranges.retain(|(lower, upper)| lower <= upper);
        ranges.sort();

        let mut merged: Vec<(Bound, Bound)> = Vec::new();

        for (lower, upper) in ranges {
            match merged.last_mut() {
                Some(last) if lower <= last.1.next() => {
                    if upper > last.1 {
                        last.1 = upper;
                    }
                }
                _ => merged.push((lower, upper)),
            }
        }

        Ints(merged)
    }

    fn union(&self, other: &Ints) -> Ints {
        Ints::normalized(self.0.iter().chain(&other.0).cloned().collect())
    }

    fn intersection(&self, other: &Ints) -> Ints {
        let mut ranges = Vec::new();

        for (a_lower, a_upper) in &self.0 {
            for (b_lower, b_upper) in &other.0 {
                ranges.push((a_lower.max(b_lower).clone(), a_upper.min(b_upper).clone()));
            }
        }

        Ints::normalized(ranges)
    }

    fn contains(&self, value: &BigInt) -> bool {
        let value = Bound::Int(value.clone());

        self.0
            .iter()
            .any(|(lower, upper)| *lower <= value && value <= *upper)
    }
}

/// A set of characters, by their code points, as `Ints` is.
#[derive(Debug, Clone, PartialEq)]
struct Chars(Vec<(u32, u32)>);

impl Chars {
    fn normalized(mut ranges: Vec<(u32, u32)>) -> Chars {
        ranges.retain(|(lower, upper)| lower <= upper);
        ranges.sort();

        let mut merged: Vec<(u32, u32)> = Vec::new();

        for (lower, upper) in ranges {
            match merged.last_mut() {
                Some(last) if lower <= last.1.saturating_add(1) => last.1 = last.1.max(upper),
                _ => merged.push((lower, upper)),
            }
        }

        Chars(merged)
    }

    fn union(&self, other: &Chars) -> Chars {
        Chars::normalized(self.0.iter().chain(&other.0).copied().collect())
    }

    fn intersection(&self, other: &Chars) -> Chars {
        let mut ranges = Vec::new();

        for (a_lower, a_upper) in &self.0 {
            for (b_lower, b_upper) in &other.0 {
                ranges.push((*a_lower.max(b_lower), *a_upper.min(b_upper)));
            }
        }

        Chars::normalized(ranges)
    }

    fn contains(&self, c: char) -> bool {
        let code = c as u32;

        self.0
            .iter()
            .any(|(lower, upper)| *lower <= code && code <= *upper)
    }
}

/// A value of a REAL, in the order of X.680 51.4.2 NOTE: MINUS-INFINITY,
/// the numbers, of which minus zero is less than plus zero,
/// PLUS-INFINITY, and NOT-A-NUMBER, which exceeds all the others. A
/// number is a double of IEEE 754, as asnkit holds a REAL, and is never
/// infinite nor NaN.
#[derive(Debug, Clone, Copy)]
enum Real {
    MinusInfinity,
    Number(f64),
    PlusInfinity,
    NotANumber,
}

const MINUS_ZERO: Real = Real::Number(-0.0);
const PLUS_ZERO: Real = Real::Number(0.0);

impl Real {
    fn of(number: f64) -> Real {
        if number.is_nan() {
            Real::NotANumber
        } else if number.is_infinite() {
            match number > 0.0 {
                true => Real::PlusInfinity,
                false => Real::MinusInfinity,
            }
        } else {
            Real::Number(number)
        }
    }

    fn rank(&self) -> u8 {
        match self {
            Real::MinusInfinity => 0,
            Real::Number(_) => 1,
            Real::PlusInfinity => 2,
            Real::NotANumber => 3,
        }
    }

    /// Whether `next` follows it with no value between them: plus zero
    /// minus zero, and NOT-A-NUMBER PLUS-INFINITY.
    fn is_next(&self, next: &Real) -> bool {
        (*self == MINUS_ZERO && *next == PLUS_ZERO)
            || (*self == Real::PlusInfinity && *next == Real::NotANumber)
    }
}

impl Ord for Real {
    fn cmp(&self, other: &Real) -> std::cmp::Ordering {
        self.rank()
            .cmp(&other.rank())
            .then_with(|| match (self, other) {
                // Of which -0.0 is less than 0.0.
                (Real::Number(a), Real::Number(b)) => a.total_cmp(b),
                _ => std::cmp::Ordering::Equal,
            })
    }
}

impl PartialOrd for Real {
    fn partial_cmp(&self, other: &Real) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Real {
    fn eq(&self, other: &Real) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Real {}

/// An end of a span of values of a REAL: a value, and if it is left out
/// (X.680 51.4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct End {
    at: Real,
    open: bool,
}

impl End {
    fn closed(at: Real) -> End {
        End { at, open: false }
    }

    /// The order of lower ends: one that has its value is before one
    /// that does not.
    fn lower_key(&self) -> (Real, bool) {
        (self.at, self.open)
    }

    /// The order of upper ends: one that has its value is after one that
    /// does not.
    fn upper_key(&self) -> (Real, bool) {
        (self.at, !self.open)
    }
}

/// The values of a REAL from one end to the other, of which there is at
/// least one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    lower: End,
    upper: End,
}

impl Span {
    /// The span of the ends, or `None` if it has no value. An open end
    /// next to a value with none between them is made the closed end of
    /// that value, as `-0<` is `0`, so that a span has one form only.
    fn new(lower: End, upper: End) -> Option<Span> {
        let lower = match lower {
            End { at, open: true } if at == MINUS_ZERO => End::closed(PLUS_ZERO),
            End {
                at: Real::PlusInfinity,
                open: true,
            } => End::closed(Real::NotANumber),
            End {
                at: Real::NotANumber,
                open: true,
            } => return None,
            lower => lower,
        };
        let upper = match upper {
            End { at, open: true } if at == PLUS_ZERO => End::closed(MINUS_ZERO),
            End {
                at: Real::NotANumber,
                open: true,
            } => End::closed(Real::PlusInfinity),
            End {
                at: Real::MinusInfinity,
                open: true,
            } => return None,
            upper => upper,
        };

        match lower.at.cmp(&upper.at) {
            std::cmp::Ordering::Greater => None,
            std::cmp::Ordering::Equal if lower.open || upper.open => None,
            _ => Some(Span { lower, upper }),
        }
    }

    /// Whether `next`, which does not begin before it, overlaps it or
    /// follows it with no value between them.
    fn joins(&self, next: &Span) -> bool {
        let (upper, lower) = (self.upper, next.lower);

        match lower.at.cmp(&upper.at) {
            std::cmp::Ordering::Less => true,
            std::cmp::Ordering::Equal => !(upper.open && lower.open),
            std::cmp::Ordering::Greater => {
                !upper.open && !lower.open && upper.at.is_next(&lower.at)
            }
        }
    }
}

/// Spans in ascending order that neither overlap nor join, of `spans`.
fn normalized(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_by_key(|span| span.lower.lower_key());

    let mut merged: Vec<Span> = Vec::new();

    for span in spans {
        match merged.last_mut() {
            Some(last) if last.joins(&span) => {
                if span.upper.upper_key() > last.upper.upper_key() {
                    last.upper = span.upper;
                }
            }
            _ => merged.push(span),
        }
    }

    merged
}

fn spans_union(a: &[Span], b: &[Span]) -> Vec<Span> {
    normalized(a.iter().chain(b).copied().collect())
}

fn spans_intersection(a: &[Span], b: &[Span]) -> Vec<Span> {
    let mut spans = Vec::new();

    for a in a {
        for b in b {
            let lower = match a.lower.lower_key() >= b.lower.lower_key() {
                true => a.lower,
                false => b.lower,
            };
            let upper = match a.upper.upper_key() <= b.upper.upper_key() {
                true => a.upper,
                false => b.upper,
            };

            spans.extend(Span::new(lower, upper));
        }
    }

    normalized(spans)
}

/// The values that are not in `spans`.
fn spans_complement(spans: &[Span]) -> Vec<Span> {
    let mut out = Vec::new();
    let mut from = End::closed(Real::MinusInfinity);

    for span in spans {
        out.extend(Span::new(
            from,
            End {
                at: span.lower.at,
                open: !span.lower.open,
            },
        ));
        from = End {
            at: span.upper.at,
            open: !span.upper.open,
        };
    }

    out.extend(Span::new(from, End::closed(Real::NotANumber)));

    normalized(out)
}

fn spans_difference(a: &[Span], b: &[Span]) -> Vec<Span> {
    spans_intersection(a, &spans_complement(b))
}

fn all_spans() -> Vec<Span> {
    Span::new(
        End::closed(Real::MinusInfinity),
        End::closed(Real::NotANumber),
    )
    .into_iter()
    .collect()
}

/// A set of values of a REAL, as JER and the schemas tell them, which do
/// not tell the base of a number (X.680 21.3): the values it may have,
/// which are never fewer than those of its constraint, and the values of
/// which it surely has every form, of base 2 and of base 10, which are
/// never more. A number written in a constraint is of base 10 (21.8), and
/// is one it may have only, as are those of a `WITH COMPONENTS`; the
/// zeros and the special values have no base. What follows `EXCEPT` is
/// left out of the values it may have only as far as they are surely
/// left out, so that `REAL (0..10 EXCEPT 5)` may still have 5, of base 2.
#[derive(Debug, Clone, PartialEq)]
struct Reals {
    may: Vec<Span>,
    sure: Vec<Span>,
    /// Whether `may` is exactly the values of its constraint, as told
    /// without their base.
    exact: bool,
}

impl Reals {
    fn all() -> Reals {
        Reals {
            may: all_spans(),
            sure: all_spans(),
            exact: true,
        }
    }

    /// Values the compiler does not know: any value it may have, none it
    /// surely has.
    fn unknown() -> Reals {
        Reals {
            may: all_spans(),
            sure: Vec::new(),
            exact: false,
        }
    }

    /// The values of the associated type (X.680 21.5), which a `WITH
    /// COMPONENTS` constrains: the numbers but the zeros (21.3, NOTE 2),
    /// some of which it may have.
    fn associated() -> Reals {
        let open = |at| End { at, open: true };

        Reals {
            may: [
                Span::new(open(Real::MinusInfinity), open(MINUS_ZERO)),
                Span::new(open(PLUS_ZERO), open(Real::PlusInfinity)),
            ]
            .into_iter()
            .flatten()
            .collect(),
            sure: Vec::new(),
            exact: false,
        }
    }

    /// A single value, that of a number written exactly or not as a
    /// double.
    fn value(at: Real, precise: bool) -> Reals {
        let span = Span::new(End::closed(at), End::closed(at))
            .into_iter()
            .collect::<Vec<_>>();

        match at {
            // Of base 10 only, or rounded.
            Real::Number(number) if number != 0.0 || !precise => Reals {
                may: span,
                sure: Vec::new(),
                exact: precise,
            },
            _ => Reals {
                may: span.clone(),
                sure: span,
                exact: true,
            },
        }
    }

    /// The values from one end to the other, of each base, each end with
    /// whether its number is the double it is written as. One that is not
    /// is a closed end of the values it may have, its double, which is
    /// that of the numbers next to it, and an open end of those it surely
    /// has: a number between the doubles of its ends is surely between
    /// them. So is an end that has the double of the other, as two numbers
    /// written apart may have one double. They are exactly the values of
    /// the range if each end is its double: a double is also that of the
    /// numbers near it, which may be outside the range.
    fn range((lower, lower_precise): (End, bool), (upper, upper_precise): (End, bool)) -> Reals {
        let one = lower.at == upper.at && !(lower_precise && upper_precise);
        let may = |end: End, precise: bool| match precise && !one {
            true => end,
            false => End::closed(end.at),
        };
        let sure = |end: End, precise: bool| match precise {
            true => end,
            false => End {
                at: end.at,
                open: true,
            },
        };
        let (may_lower, may_upper) = (may(lower, lower_precise), may(upper, upper_precise));

        Reals {
            may: Span::new(may_lower, may_upper).into_iter().collect(),
            sure: Span::new(sure(lower, lower_precise), sure(upper, upper_precise))
                .into_iter()
                .collect(),
            exact: lower_precise && upper_precise,
        }
    }

    /// Whether it is exactly every form of some values.
    fn saturated(&self) -> bool {
        self.exact && self.may == self.sure
    }

    fn union(&self, other: &Reals) -> Reals {
        Reals {
            may: spans_union(&self.may, &other.may),
            sure: spans_union(&self.sure, &other.sure),
            exact: self.exact && other.exact,
        }
    }

    /// Of which the values it may have are exactly those of the
    /// constraint if those of both are, and one of them has every form of
    /// each of its values.
    fn intersection(&self, other: &Reals) -> Reals {
        Reals {
            may: spans_intersection(&self.may, &other.may),
            sure: spans_intersection(&self.sure, &other.sure),
            exact: self.exact && other.exact && (self.saturated() || other.saturated()),
        }
    }

    /// Its values that are not in `other`: it may have those that `other`
    /// does not surely have, and surely has those `other` may not have.
    fn difference(&self, other: &Reals) -> Reals {
        Reals {
            may: spans_difference(&self.may, &other.sure),
            sure: spans_difference(&self.sure, &other.may),
            exact: self.exact && other.saturated(),
        }
    }
}

/// A set of strings, the single values of a restricted character string
/// type, in order.
#[derive(Debug, Clone, PartialEq)]
struct Strs(BTreeSet<String>);

trait Set: Clone {
    fn union(&self, other: &Self) -> Self;
    fn intersection(&self, other: &Self) -> Self;

    /// The union of all of them, which is made at once where it may be,
    /// so that a union of many values is not made again for each.
    fn union_all(sets: Vec<Self>) -> Option<Self> {
        sets.into_iter().reduce(|union, next| union.union(&next))
    }
}

impl Set for Ints {
    fn union(&self, other: &Self) -> Self {
        Ints::union(self, other)
    }

    fn intersection(&self, other: &Self) -> Self {
        Ints::intersection(self, other)
    }

    fn union_all(sets: Vec<Self>) -> Option<Self> {
        (!sets.is_empty())
            .then(|| Ints::normalized(sets.into_iter().flat_map(|set| set.0).collect()))
    }
}

impl Set for Chars {
    fn union(&self, other: &Self) -> Self {
        Chars::union(self, other)
    }

    fn intersection(&self, other: &Self) -> Self {
        Chars::intersection(self, other)
    }

    fn union_all(sets: Vec<Self>) -> Option<Self> {
        (!sets.is_empty())
            .then(|| Chars::normalized(sets.into_iter().flat_map(|set| set.0).collect()))
    }
}

impl Set for Reals {
    fn union(&self, other: &Self) -> Self {
        Reals::union(self, other)
    }

    fn intersection(&self, other: &Self) -> Self {
        Reals::intersection(self, other)
    }

    fn union_all(sets: Vec<Self>) -> Option<Self> {
        if sets.is_empty() {
            return None;
        }

        let exact = sets.iter().all(|set| set.exact);
        let (may, sure): (Vec<_>, Vec<_>) = sets.into_iter().map(|set| (set.may, set.sure)).unzip();

        Some(Reals {
            may: normalized(may.into_iter().flatten().collect()),
            sure: normalized(sure.into_iter().flatten().collect()),
            exact,
        })
    }
}

impl Set for Strs {
    fn union(&self, other: &Self) -> Self {
        Strs(self.0.union(&other.0).cloned().collect())
    }

    fn intersection(&self, other: &Self) -> Self {
        Strs(self.0.intersection(&other.0).cloned().collect())
    }

    fn union_all(sets: Vec<Self>) -> Option<Self> {
        (!sets.is_empty()).then(|| Strs(sets.into_iter().flat_map(|set| set.0).collect()))
    }
}

/// An effective constraint: its root, which is all values if `None`, and
/// if it is extensible.
#[derive(Debug, Clone, PartialEq)]
struct Dim<S> {
    root: Option<S>,
    extensible: bool,
}

impl<S: Set> Dim<S> {
    fn all() -> Dim<S> {
        Dim {
            root: None,
            extensible: false,
        }
    }

    fn of(set: S) -> Dim<S> {
        Dim {
            root: Some(set),
            extensible: false,
        }
    }

    fn union(&self, other: &Dim<S>) -> Dim<S> {
        Dim {
            root: match (&self.root, &other.root) {
                (Some(a), Some(b)) => Some(a.union(b)),
                _ => None,
            },
            extensible: self.extensible || other.extensible,
        }
    }

    fn intersection(&self, other: &Dim<S>) -> Dim<S> {
        Dim {
            root: intersect_roots(&self.root, &other.root),
            extensible: self.extensible || other.extensible,
        }
    }

    /// The union of all of them, as `union()` of each.
    fn union_all(dims: Vec<Dim<S>>) -> Dim<S> {
        let extensible = dims.iter().any(|dim| dim.extensible);
        let roots: Option<Vec<S>> = dims.into_iter().map(|dim| dim.root).collect();

        Dim {
            root: roots.and_then(S::union_all),
            extensible,
        }
    }

    /// `next` applied to this one, as a constraint of a type that has one
    /// already (X.680 50.11).
    fn serial(&self, next: &Dim<S>) -> Dim<S> {
        Dim {
            root: intersect_roots(&self.root, &next.root),
            extensible: next.extensible,
        }
    }

    /// The root alone, as a contained subtype gives it (X.680 51.3.3).
    fn root_only(&self) -> Dim<S> {
        Dim {
            root: self.root.clone(),
            extensible: false,
        }
    }
}

fn intersect_roots<S: Set>(a: &Option<S>, b: &Option<S>) -> Option<S> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.intersection(b)),
        (Some(a), None) => Some(a.clone()),
        (None, b) => b.clone(),
    }
}

/// The constraint of a component in an alternative of `WITH COMPONENTS`.
#[derive(Debug, Clone, PartialEq)]
struct Component {
    name: String,
    /// `Some(true)` if it has to be present, `Some(false)` if absent.
    presence: Option<bool>,
    effective: Effective,
    /// What the constraints of the component can constrain.
    kind: Kind,
}

/// More alternatives than this are all values, as too many to check.
const MAX_ALTERNATIVES: usize = 64;

/// An inner type constraint.
#[derive(Debug, Clone, PartialEq)]
enum Inner {
    /// `WITH COMPONENTS`: the values that satisfy any of the alternatives,
    /// each of which has the constraints of components with different
    /// names, all of which hold.
    Components(Vec<Vec<Component>>),
    /// `WITH COMPONENT`: the values of which each element has the
    /// constraints of any of the alternatives, the same for all.
    Element(Vec<Effective>, Kind),
}

impl Inner {
    /// No constraint, which is the alternative that constrains nothing.
    fn none() -> Inner {
        Inner::Components(vec![Vec::new()])
    }

    fn components(mut alternatives: Vec<Vec<Component>>) -> Inner {
        let mut unique: Vec<Vec<Component>> = Vec::new();

        for alternative in alternatives.drain(..) {
            if !unique.contains(&alternative) {
                unique.push(alternative);
            }
        }

        if unique.len() > MAX_ALTERNATIVES || unique.iter().any(Vec::is_empty) {
            Inner::none()
        } else {
            Inner::Components(unique)
        }
    }

    fn elements(mut alternatives: Vec<Effective>, kind: Kind) -> Inner {
        let mut unique: Vec<Effective> = Vec::new();

        for alternative in alternatives.drain(..) {
            if !unique.contains(&alternative) {
                unique.push(alternative);
            }
        }

        if unique.len() > MAX_ALTERNATIVES || unique.contains(&Effective::all()) {
            Inner::Element(vec![Effective::all()], kind)
        } else {
            Inner::Element(unique, kind)
        }
    }
}

/// The constraints of the components of two alternatives made into one,
/// or `None` if no value satisfies both.
fn merge(a: &[Component], b: &[Component]) -> Option<Vec<Component>> {
    let mut merged = a.to_vec();

    for component in b {
        match merged.iter_mut().find(|other| other.name == component.name) {
            Some(other) => {
                match (other.presence, component.presence) {
                    (Some(x), Some(y)) if x != y => return None,
                    (None, presence) => other.presence = presence,
                    _ => {}
                }

                other.effective = other.effective.intersection(&component.effective);
            }
            None => merged.push(component.clone()),
        }
    }

    Some(merged)
}

impl Set for Inner {
    fn union(&self, other: &Self) -> Self {
        match (self, other) {
            (Inner::Components(a), Inner::Components(b)) => {
                Inner::components(a.iter().chain(b).cloned().collect())
            }
            // All the elements of a value have the constraints of one
            // alternative or all those of another, which is not the
            // elements having those of either.
            (Inner::Element(a, kind), Inner::Element(b, _)) => {
                Inner::elements(a.iter().chain(b).cloned().collect(), *kind)
            }
            _ => Inner::none(),
        }
    }

    fn intersection(&self, other: &Self) -> Self {
        match (self, other) {
            (Inner::Components(a), Inner::Components(b)) => {
                if a.len() * b.len() > MAX_ALTERNATIVES {
                    return Inner::none();
                }

                Inner::components(
                    a.iter()
                        .flat_map(|a| b.iter().filter_map(move |b| merge(a, b)))
                        .collect(),
                )
            }
            (Inner::Element(a, kind), Inner::Element(b, _)) => {
                if a.len() * b.len() > MAX_ALTERNATIVES {
                    return Inner::Element(vec![Effective::all()], *kind);
                }

                Inner::elements(
                    a.iter()
                        .flat_map(|a| b.iter().map(move |b| a.intersection(b)))
                        .collect(),
                    *kind,
                )
            }
            _ => self.clone(),
        }
    }
}

/// The effective constraints of a type.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Effective {
    range: Dim<Ints>,
    size: Dim<Ints>,
    alphabet: Dim<Chars>,
    inner: Dim<Inner>,
    /// The single values of a restricted character string type.
    values: Dim<Strs>,
    /// The values of a REAL.
    real: Dim<Reals>,
    /// Of a REAL that is extensible, the values it may have at all, of
    /// the root of the type its last constraint is applied to (X.680
    /// 50.11, I.4.2.3), or `None` if any.
    real_limit: Option<Reals>,
}

impl Effective {
    fn all() -> Effective {
        Effective {
            range: Dim::all(),
            size: Dim::all(),
            alphabet: Dim::all(),
            inner: Dim::all(),
            values: Dim::all(),
            real: Dim::all(),
            real_limit: None,
        }
    }

    /// The values of a REAL it may have at all: those of its root if it
    /// is not extensible, and else its `real_limit`; `None` if any.
    fn real_may(&self) -> Option<&Reals> {
        match self.real.extensible {
            false => self.real.root.as_ref(),
            true => self.real_limit.as_ref(),
        }
    }

    /// The union of all of them, of each dimension, made at once.
    fn union_all(parts: Vec<Effective>) -> Effective {
        let mut range = Vec::new();
        let mut size = Vec::new();
        let mut alphabet = Vec::new();
        let mut inner = Vec::new();
        let mut values = Vec::new();
        let mut real = Vec::new();
        let limits: Option<Vec<Reals>> =
            parts.iter().map(|part| part.real_may().cloned()).collect();

        for part in parts {
            range.push(part.range);
            size.push(part.size);
            alphabet.push(part.alphabet);
            inner.push(part.inner);
            values.push(part.values);
            real.push(part.real);
        }

        Effective {
            range: Dim::union_all(range),
            size: Dim::union_all(size),
            alphabet: Dim::union_all(alphabet),
            inner: Dim::union_all(inner),
            values: Dim::union_all(values),
            real: Dim::union_all(real),
            real_limit: limits.and_then(Reals::union_all),
        }
    }

    fn intersection(&self, other: &Effective) -> Effective {
        Effective {
            range: self.range.intersection(&other.range),
            size: self.size.intersection(&other.size),
            alphabet: self.alphabet.intersection(&other.alphabet),
            inner: self.inner.intersection(&other.inner),
            values: self.values.intersection(&other.values),
            real: self.real.intersection(&other.real),
            real_limit: intersect_roots(&self.real_may().cloned(), &other.real_may().cloned()),
        }
    }

    fn serial(&self, next: &Effective) -> Effective {
        Effective {
            range: self.range.serial(&next.range),
            size: self.size.serial(&next.size),
            alphabet: self.alphabet.serial(&next.alphabet),
            inner: self.inner.serial(&next.inner),
            values: self.values.serial(&next.values),
            real: self.real.serial(&next.real),
            // The values of the root and of the additions of a type are
            // of the root of its parent, whatever an extensible constraint
            // applied to it permits (X.680 50.11, I.4.2.3).
            real_limit: match next.real.extensible {
                true => intersect_roots(&self.real.root, &next.real_may().cloned()),
                false => None,
            },
        }
    }

    fn root_only(&self) -> Effective {
        Effective {
            range: self.range.root_only(),
            size: self.size.root_only(),
            alphabet: self.alphabet.root_only(),
            inner: self.inner.root_only(),
            values: self.values.root_only(),
            real: self.real.root_only(),
            real_limit: None,
        }
    }

    fn extensible(mut self) -> Effective {
        self.range.extensible = true;
        self.size.extensible = true;
        self.alphabet.extensible = true;
        self.inner.extensible = true;
        self.values.extensible = true;
        self.real.extensible = true;
        // A constraint with an extension marker may permit any value of
        // the type it is applied to.
        self.real_limit = None;

        self
    }

    /// Its values of a REAL that are not in those of `exclusions`, as far
    /// as they are surely left out, and of the other dimensions all its
    /// own (X.691 10.3.21). Exclusions that constrain no REAL, as they
    /// are not of one, leave out none.
    fn except(mut self, exclusions: &Effective) -> Effective {
        let out = exclusions.real.root.clone().unwrap_or_else(Reals::unknown);
        let root = self.real.root.take().unwrap_or_else(Reals::all);

        self.real.root = Some(root.difference(&out));

        self
    }
}

/// Whether a value is permitted by two constraints, or by a constraint
/// and a type, as each tells: surely, surely not, or `None` if it can not
/// be told.
fn both(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

/// Whether a value is permitted by either of two constraints, as `both()`.
fn either(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

/// Whether a single value of a string that the compiler can not tell is
/// permitted or not, as one of a set intersected with a `PATTERN` or a
/// value it does not read, is kept. If it is, the values written are all
/// those permitted, and more only where that can not be told, as of
/// `INTEGER (1..10 EXCEPT 5)` (X.691 10.3.21), so that a schema with them
/// never refuses a value that is permitted. If it is not, the set is not
/// written at all, as if the type had no single values.
const KEEP_UNTOLD: bool = true;

/// Of each of two lists of what is permitted, one by one, `f()` of them.
fn each(
    a: Vec<Option<bool>>,
    b: Vec<Option<bool>>,
    f: fn(Option<bool>, Option<bool>) -> Option<bool>,
) -> Vec<Option<bool>> {
    a.into_iter().zip(b).map(|(a, b)| f(a, b)).collect()
}

/// The values of a root of single values that `permits` tells are
/// permitted, of all of them at once, as `KEEP_UNTOLD` says of those it
/// can not tell of.
fn filter_values(
    dim: Dim<Strs>,
    permits: impl FnOnce(&[&str]) -> CompileResult<Vec<Option<bool>>>,
) -> CompileResult<Dim<Strs>> {
    let Some(root) = dim.root else {
        return Ok(dim);
    };
    let texts: Vec<&str> = root.0.iter().map(String::as_str).collect();
    let permitted = permits(&texts)?;
    let mut kept = BTreeSet::new();

    for (value, permitted) in root.0.iter().zip(permitted) {
        match permitted {
            Some(true) => {
                kept.insert(value.clone());
            }
            Some(false) => {}
            None if KEEP_UNTOLD => {
                kept.insert(value.clone());
            }
            None => {
                return Ok(Dim {
                    root: None,
                    extensible: dim.extensible,
                });
            }
        }
    }

    Ok(Dim {
        root: Some(Strs(kept)),
        extensible: dim.extensible,
    })
}

/// The type a constraint is applied to, as far as its constraints go.
struct Subject {
    kind: Kind,
    named_numbers: Vec<NamedNumber>,
    /// The type it is, once references are followed, and the module it is
    /// found in.
    resolved: Option<(Type, usize)>,
}

impl Subject {
    /// The sizes of a `SIZE`, which are integers.
    fn sizes() -> Subject {
        Subject {
            kind: Kind::Integer,
            named_numbers: Vec::new(),
            resolved: None,
        }
    }
}

/// A component of a type, as a `WITH COMPONENTS` constrains it.
struct Inside {
    name: String,
    /// If it can be constrained to be absent: a member of a SEQUENCE or a
    /// SET that is OPTIONAL, or an alternative of a CHOICE (X.680
    /// 51.8.10).
    can_be_absent: bool,
    type_: Type,
}

/// What the constraints of a type can constrain.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Integer,
    /// A string of characters, with a size and a permitted alphabet.
    String,
    /// A type with a size only.
    Sized,
    /// A SEQUENCE OF or a SET OF, with a size and the constraint of its
    /// elements.
    List,
    /// A SEQUENCE, a SET or a CHOICE, with constraints of its components.
    Constructed,
    Real,
    /// A DURATION, constrained as its equivalent SEQUENCE (X.680 38.4.4).
    Duration,
    /// A CHARACTER STRING, constrained as its associated type (X.680
    /// 44.5), of which only the inner subtyping is written: a size counts
    /// characters of its character abstract syntax (51.5.4).
    CharacterString,
    Other,
}

fn kind_of_name(name: &str) -> Kind {
    match name {
        "INTEGER" => Kind::Integer,
        name if super::is_restricted_string_type(name) => Kind::String,
        "BIT STRING" | "OCTET STRING" => Kind::Sized,
        "SEQUENCE OF" | "SET OF" => Kind::List,
        "SEQUENCE" | "SET" | "CHOICE" => Kind::Constructed,
        "REAL" => Kind::Real,
        "DURATION" => Kind::Duration,
        "CHARACTER STRING" => Kind::CharacterString,
        _ => Kind::Other,
    }
}

/// The effective constraints of the types worked out already, by their
/// module and their name.
pub(super) type Memo = HashMap<(usize, String), Effective>;

/// How deep references and contained subtypes may go.
const DEPTH: usize = 200;

fn integer_of(number: &Number) -> Option<BigInt> {
    number.to_string().parse::<BigInt>().ok()
}

/// The double of IEEE 754 nearest `mantissa` times `base` to the power
/// `exponent` (X.680 21.5), as `defaults.rs` makes it, and whether it is
/// that number as far as `source::is_imprecise()` tells, or `None` if
/// there is no finite one, or the base is not 2 or 10.
fn real_of_parts(mantissa: &BigInt, base: &BigInt, exponent: &BigInt) -> Option<(f64, bool)> {
    let zero = BigInt::from(0);

    if *mantissa == zero {
        return Some((0.0, true));
    }

    let negative = *mantissa < zero;
    let magnitude = if negative {
        -mantissa.clone()
    } else {
        mantissa.clone()
    };
    // As decimal digits and a power of ten, exactly.
    let written = if *base == BigInt::from(10) {
        format!("{magnitude}e{exponent}")
    } else if *base == BigInt::from(2) {
        // Past these, a double is infinite or zero whatever the digits.
        if *exponent > BigInt::from(1100) || *exponent < -BigInt::from(1200u64 + magnitude.bits()) {
            return None;
        }

        let exponent: i64 = exponent.to_string().parse().ok()?;

        if exponent >= 0 {
            format!("{}", magnitude << exponent as usize)
        } else {
            let power = u32::try_from(-exponent).ok()?;

            format!("{}e-{power}", magnitude * BigInt::from(5).pow(power))
        }
    } else {
        return None;
    };
    let double = crate::source::double_of(&written).ok()?;
    let precise = !crate::source::is_imprecise(&written, double);

    Some((if negative { -double } else { double }, precise))
}

impl Compiler {
    /// The module a type is found in.
    fn module_of_type(&self, type_: &Type, module: usize) -> usize {
        type_
            .common
            .module_name
            .as_deref()
            .and_then(|name| self.module_index(name))
            .unwrap_or(module)
    }

    /// What the constraints of a type can constrain, and what they are
    /// worked out with.
    fn subject_of(&self, type_: &Type, module: usize) -> Subject {
        let module = self.module_of_type(type_, module);
        let (resolved, resolved_module) = self.resolve_type_and_module(type_, module);
        let resolved_module = self.module_of_type(&resolved, resolved_module);

        Subject {
            kind: kind_of_name(&resolved.type_name()),
            named_numbers: match &resolved.body {
                Body::Integer(Some(numbers)) => numbers.clone(),
                _ => Vec::new(),
            },
            resolved: Some((resolved, resolved_module)),
        }
    }

    /// The components of the type of a subject, if it has any, if it is a
    /// CHOICE, and the module their types are found in.
    fn components_of(&self, subject: &Subject) -> Option<(Vec<Inside>, bool, usize)> {
        let (type_, module) = subject.resolved.as_ref()?;
        let mut components = Vec::new();

        fn add(items: &[MemberItem], choice: bool, components: &mut Vec<Inside>) {
            for item in items {
                match item {
                    MemberItem::Member(member) => components.push(Inside {
                        name: member.name.clone(),
                        can_be_absent: choice || member.optional,
                        type_: member.type_.clone(),
                    }),
                    MemberItem::Group(group) => add(group, choice, components),
                    _ => {}
                }
            }
        }

        let choice = match &type_.body {
            Body::Sequence(members) | Body::Set(members) => {
                add(members, false, &mut components);

                false
            }
            Body::Choice(members) => {
                add(members, true, &mut components);

                true
            }
            // The SEQUENCE a REAL is (X.680 21.5).
            Body::Builtin(name) if name == "REAL" => {
                for name in ["mantissa", "base", "exponent"] {
                    components.push(Inside {
                        name: name.to_string(),
                        can_be_absent: false,
                        type_: Type::new(Body::Integer(None)),
                    });
                }

                false
            }
            // The associated type of CHARACTER STRING (X.680 44.5).
            Body::Builtin(name) if name == "CHARACTER STRING" => {
                if let Body::Sequence(members) = &super::CHARACTER_STRING.body {
                    add(members, false, &mut components);
                }

                false
            }
            // DURATION-EQUIVALENT (X.680 38.4.4.2).
            Body::Builtin(name) if name == "DURATION" => {
                let member = |name: &str| {
                    MemberItem::Member(Member {
                        name: name.to_string(),
                        type_: Type::new(Body::Integer(None)),
                        optional: false,
                        default: None,
                        raw_default: None,
                        location: None,
                        pragmas: Vec::new(),
                        source: Source::default(),
                    })
                };

                for name in [
                    "years", "months", "weeks", "days", "hours", "minutes", "seconds",
                ] {
                    components.push(Inside {
                        name: name.to_string(),
                        can_be_absent: true,
                        type_: Type::new(Body::Integer(None)),
                    });
                }

                components.push(Inside {
                    name: "fractional-part".to_string(),
                    can_be_absent: true,
                    type_: Type::new(Body::Sequence(vec![
                        member("number-of-digits"),
                        member("fractional-value"),
                    ])),
                });

                false
            }
            _ => return None,
        };

        Some((components, choice, *module))
    }

    /// The effective constraints of a type, of its own constraints applied
    /// one after the other to those of the type it refers to.
    pub(super) fn effective_of(
        &self,
        type_: &Type,
        module: usize,
        memo: &mut Memo,
        depth: usize,
    ) -> CompileResult<Effective> {
        if depth > DEPTH {
            return Err("A type is defined by itself, or is too deep.".to_string());
        }

        let module = self.module_of_type(type_, module);
        let mut effective = match &type_.body {
            Body::Referenced(name) if is_object_class_type_name(name) => {
                match self.lookup_object_class_type(name, module) {
                    Ok(Some((field, field_module))) => {
                        self.effective_of(&field, field_module, memo, depth + 1)?
                    }
                    _ => Effective::all(),
                }
            }
            Body::Referenced(name) => match self.lookup_type(name, module) {
                Ok((m, t)) => {
                    let key = (m, name.clone());

                    match memo.get(&key) {
                        Some(effective) => effective.clone(),
                        None => {
                            let target = self.modules[m].types[t].type_.clone();
                            let effective = self.effective_of(&target, m, memo, depth + 1)?;

                            memo.insert(key, effective.clone());

                            effective
                        }
                    }
                }
                Err(_) => Effective::all(),
            },
            _ => Effective::all(),
        };

        if let Some(constraints) = &type_.common.constraints {
            let subject = self.subject_of(type_, module);

            effective =
                self.apply_constraints(effective, constraints, &subject, module, memo, depth + 1)?;

            // The single values of each part of the constraints are more
            // than those of all of them, as `("a" | "bb") ^ SIZE (1)`: each
            // is kept if the type permits it.
            if subject.kind == Kind::String {
                effective.values = filter_values(effective.values, |texts| {
                    self.permits_in_type(type_, module, texts, memo, depth + 1)
                })?;
            }
        }

        // A size is in 0..MAX (X.680 51.5.3).
        if let Some(root) = &effective.size.root {
            effective.size.root = Some(root.intersection(&Ints::range(Bound::int(0), Bound::Max)));
        }

        Ok(effective)
    }

    /// Constraints applied one after the other to the effective
    /// constraints of a type.
    fn apply_constraints(
        &self,
        mut effective: Effective,
        constraints: &[Constraint],
        subject: &Subject,
        module: usize,
        memo: &mut Memo,
        depth: usize,
    ) -> CompileResult<Effective> {
        for constraint in constraints {
            if let Some(mut next) =
                self.eval_constraint(constraint, subject, module, memo, depth)?
            {
                // An extensible permitted alphabet is not visible, and
                // leaves that of the parent as it is (X.691 10.3.11,
                // 10.3.20).
                if next.alphabet.extensible {
                    next.alphabet = effective.alphabet.root_only();
                }

                // So is an extensible inner type constraint of a CHARACTER
                // STRING (X.691 10.3.15, X.696 8.2.2 g), applied to one
                // that is not: the values of the type are of the root of
                // its parent (X.680 50.11, I.4.2.3), and so of what that
                // constraint permits, which PER and OER see.
                if subject.kind == Kind::CharacterString
                    && next.inner.extensible
                    && effective.inner.root.is_some()
                    && !effective.inner.extensible
                {
                    next.inner = effective.inner.root_only();
                }

                effective = effective.serial(&next);
            } else if subject.kind == Kind::Real {
                // A general constraint, as a user-defined one, of which
                // the compiler does not know the values of a REAL it
                // permits: any of them, or not.
                effective.real = effective.real.serial(&Dim {
                    root: Some(Reals::unknown()),
                    extensible: effective.real.extensible,
                });
            }
        }

        Ok(effective)
    }

    fn eval_constraint(
        &self,
        constraint: &Constraint,
        subject: &Subject,
        module: usize,
        memo: &mut Memo,
        depth: usize,
    ) -> CompileResult<Option<Effective>> {
        match constraint {
            Constraint::ElementSetSpecs {
                root, extensible, ..
            } => {
                let effective = self.eval_set(root, subject, module, memo, depth)?;

                Ok(Some(if *extensible {
                    effective.extensible()
                } else {
                    effective
                }))
            }
            // A general constraint, which does not change the values nor
            // that the type is extensible (X.680 50.11, X.682 8.1).
            Constraint::Table(_)
            | Constraint::Contents { .. }
            | Constraint::UserDefined
            | Constraint::Unsupported => Ok(None),
        }
    }

    fn eval_set(
        &self,
        set: &ElementSet,
        subject: &Subject,
        module: usize,
        memo: &mut Memo,
        depth: usize,
    ) -> CompileResult<Effective> {
        Ok(match set {
            ElementSet::Union(sets) => {
                let mut parts = Vec::with_capacity(sets.len());

                for set in sets {
                    parts.push(self.eval_set(set, subject, module, memo, depth)?);
                }

                match parts.is_empty() {
                    true => Effective::all(),
                    false => Effective::union_all(parts),
                }
            }
            ElementSet::Intersection(sets) => {
                let mut effective: Option<Effective> = None;

                for set in sets {
                    let next = self.eval_set(set, subject, module, memo, depth)?;

                    effective = Some(match effective {
                        Some(effective) => effective.intersection(&next),
                        None => next,
                    });
                }

                effective.unwrap_or_else(Effective::all)
            }
            // What is left out is not looked at (X.691 10.3.21), but of the
            // values of a REAL, which are for the schemas only.
            ElementSet::Except(set, exclusions) => {
                let effective = self.eval_set(set, subject, module, memo, depth)?;

                match subject.kind {
                    Kind::Real => {
                        effective.except(&self.eval_set(exclusions, subject, module, memo, depth)?)
                    }
                    _ => effective,
                }
            }
            ElementSet::All(exclusions) => match subject.kind {
                Kind::Real => Effective::all()
                    .except(&self.eval_set(exclusions, subject, module, memo, depth)?),
                _ => Effective::all(),
            },
            ElementSet::Element(element) => {
                self.eval_element(element, subject, module, memo, depth)?
            }
        })
    }

    fn eval_element(
        &self,
        element: &Element,
        subject: &Subject,
        module: usize,
        memo: &mut Memo,
        depth: usize,
    ) -> CompileResult<Effective> {
        let mut effective = Effective::all();

        match element {
            // A single value or a range is only visible for an INTEGER
            // (X.691 10.3.17, 10.3.18).
            Element::Value(value) if subject.kind == Kind::Integer => {
                effective.range =
                    Dim::of(self.ints_of(value, &subject.named_numbers, module, depth)?);
            }
            // Of a restricted character string type, it is not visible
            // either, but is kept for the schemas, if it is a string the
            // compiler reads: one in braces is any value.
            Element::Value(value) if subject.kind == Kind::String => {
                if let Some(text) = self.text_value(value, module, depth) {
                    effective.values = Dim::of(Strs(BTreeSet::from([text])));
                }
            }
            // Of a REAL, it is not visible either (10.3.18), but is kept for
            // the schemas.
            Element::Value(value) if subject.kind == Kind::Real => {
                effective.real = Dim::of(self.reals_of(value, module, depth)?);
            }
            Element::Value(_) => {}
            Element::ContainedSubtype { type_, .. } => {
                effective = self
                    .effective_of(type_, module, memo, depth + 1)?
                    .root_only();

                // All values of a REAL, as surely as any.
                if subject.kind == Kind::Real && effective.real.root.is_none() {
                    effective.real = Dim::of(Reals::all());
                }
            }
            Element::Size(constraint) => {
                if let Some(size) =
                    self.eval_constraint(constraint, &Subject::sizes(), module, memo, depth + 1)?
                {
                    effective.size = size.range;
                }

                // A value of a size of its additions may be one of the
                // single values it is intersected with, as may one of
                // characters of the additions of a permitted alphabet.
                effective.values.extensible = effective.size.extensible;
            }
            Element::PermittedAlphabet(constraint) => {
                effective.alphabet = self.eval_chars_constraint(constraint, module, depth + 1)?;
                effective.values.extensible = effective.alphabet.extensible;
            }
            Element::InnerTypes {
                partial,
                components,
            } => {
                if let Some(inner) =
                    self.eval_components(*partial, components, subject, module, memo, depth)?
                {
                    effective.inner = Dim::of(inner);
                }

                // Of a REAL, it permits only values of its associated type
                // (X.680 21.5 NOTE 2).
                if subject.kind == Kind::Real {
                    effective.real = Dim::of(Reals::associated());
                }
            }
            Element::InnerType(constraint) => {
                if let Some((resolved, resolved_module)) = &subject.resolved
                    && let Body::SequenceOf(element_type, _) | Body::SetOf(element_type, _) =
                        &resolved.body
                {
                    let element = self.subject_of(element_type, *resolved_module);
                    let constraints = std::slice::from_ref(constraint.as_ref());
                    let mut constrained = self.apply_constraints(
                        Effective::all(),
                        constraints,
                        &element,
                        module,
                        memo,
                        depth + 1,
                    )?;

                    // Those the type of the elements permits too.
                    if element.kind == Kind::String {
                        constrained.values = filter_values(constrained.values, |texts| {
                            Ok(each(
                                self.permits_in_constraints(
                                    constraints,
                                    module,
                                    texts,
                                    memo,
                                    depth + 1,
                                )?,
                                self.permits_in_type(
                                    element_type,
                                    *resolved_module,
                                    texts,
                                    memo,
                                    depth + 1,
                                )?,
                                both,
                            ))
                        })?;
                    }

                    effective.inner = Dim::of(Inner::Element(vec![constrained], element.kind));
                }
            }
            Element::Pattern(_) => {}
        }

        Ok(effective)
    }

    /// Whether the constraints of the `identification` of a CHARACTER
    /// STRING may make the predefined case of PER and OER (X.691 31.1 a,
    /// X.696 28.1 a), which a compiled specification can not tell, as the
    /// parser does not read the values in braces: a single value of
    /// `syntaxes`, in braces or by reference, or one of each of its
    /// `abstract` and `transfer`; or a value of the identification of the
    /// alternative `fixed` or `syntaxes`, or by reference to one. A
    /// constraint with an extension marker is not visible to PER (X.691
    /// 10.3.15) and makes none; what is not followed, as a contained
    /// subtype, may make it. Any other, as a value of `syntax` or one of
    /// `abstract` alone, leaves the general case, and is not checked.
    fn fixes_syntaxes(&self, constraints: &[Constraint], module: usize) -> bool {
        fn single(value: &Value) -> bool {
            !matches!(value, Value::ExtensionMarker | Value::Range(..))
        }

        fn has_single(constraints: Option<&[Constraint]>) -> bool {
            fn of_set(set: &ElementSet) -> bool {
                match set {
                    ElementSet::Union(sets) | ElementSet::Intersection(sets) => {
                        sets.iter().any(of_set)
                    }
                    ElementSet::Element(Element::Value(value)) => single(value),
                    ElementSet::Element(Element::ContainedSubtype { .. }) => true,
                    _ => false,
                }
            }

            visible(constraints.unwrap_or_default()).any(of_set)
        }

        fn of_syntaxes(set: &ElementSet) -> bool {
            match set {
                ElementSet::Union(sets) | ElementSet::Intersection(sets) => {
                    sets.iter().any(of_syntaxes)
                }
                ElementSet::Element(Element::Value(value)) => single(value),
                ElementSet::Element(Element::ContainedSubtype { .. }) => true,
                ElementSet::Element(Element::InnerTypes { components, .. }) => {
                    let of = |name: &str| {
                        components
                            .iter()
                            .find(|component| component.name == name)
                            .is_some_and(|component| has_single(component.constraints.as_deref()))
                    };

                    of("abstract") && of("transfer")
                }
                _ => false,
            }
        }

        /// The sets of the roots of constraints without an extension
        /// marker, the ones visible to PER.
        fn visible(constraints: &[Constraint]) -> impl Iterator<Item = &ElementSet> {
            constraints
                .iter()
                .filter_map(|constraint| match constraint {
                    Constraint::ElementSetSpecs {
                        root,
                        extensible: false,
                        ..
                    } => Some(root),
                    _ => None,
                })
        }

        let alternative = |value: &Value| -> bool {
            let value = match value {
                Value::Identifier(name) => match self.lookup_value(name, module) {
                    Ok((found, _)) => found,
                    Err(_) => return true,
                },
                other => other.clone(),
            };

            matches!(&value, Value::NamedValue(name, _) if name == "fixed" || name == "syntaxes")
        };
        let of_set = |set: &ElementSet| -> bool {
            fn walk(set: &ElementSet, alternative: &dyn Fn(&Value) -> bool) -> bool {
                match set {
                    ElementSet::Union(sets) | ElementSet::Intersection(sets) => {
                        sets.iter().any(|set| walk(set, alternative))
                    }
                    ElementSet::Element(Element::Value(value)) => alternative(value),
                    ElementSet::Element(Element::ContainedSubtype { .. }) => true,
                    ElementSet::Element(Element::InnerTypes { components, .. }) => {
                        components.iter().any(|component| {
                            component.name == "syntaxes"
                                && visible(component.constraints.as_deref().unwrap_or_default())
                                    .any(of_syntaxes)
                        })
                    }
                    _ => false,
                }
            }

            walk(set, &alternative)
        };

        visible(constraints).any(of_set)
    }

    /// The alternative of a `WITH COMPONENTS`, or `None` if a component it
    /// names is not one of the type. A full specification is made a partial
    /// one, with the presence it implies (X.680 51.8.7, 51.8.10.3).
    fn eval_components(
        &self,
        partial: bool,
        named: &[NamedConstraint],
        subject: &Subject,
        module: usize,
        memo: &mut Memo,
        depth: usize,
    ) -> CompileResult<Option<Inner>> {
        let Some((components, choice, components_module)) = self.components_of(subject) else {
            return Ok(None);
        };
        let mut alternative = Vec::new();

        if subject.kind == Kind::CharacterString
            && named.iter().any(|constraint| {
                constraint.name == "identification"
                    && constraint
                        .constraints
                        .as_deref()
                        .is_some_and(|constraints| self.fixes_syntaxes(constraints, module))
            })
        {
            return Err(
                "The identification of a CHARACTER STRING is constrained to a single value of \
                 syntaxes, or to a value of fixed or of syntaxes, which asnkit does not support, \
                 a limit of asnkit: PER and OER then write the string-value alone (X.691 31.1 a, \
                 X.696 28.1 a), and asnkit would write the identification too. Write \
                 identification (WITH COMPONENTS { fixed PRESENT }) for fixed : NULL; a syntaxes \
                 of one value can only be left unconstrained, and PER and OER then write it"
                    .to_string(),
            );
        }

        for constraint in named {
            let Some(inside) = components
                .iter()
                .find(|inside| inside.name == constraint.name)
            else {
                return Ok(None);
            };
            let component = self.subject_of(&inside.type_, components_module);
            let constraints = constraint.constraints.as_deref().unwrap_or_default();
            let mut effective = self.apply_constraints(
                Effective::all(),
                constraints,
                &component,
                module,
                memo,
                depth + 1,
            )?;

            // Those the type of the component permits too.
            if component.kind == Kind::String {
                effective.values = filter_values(effective.values, |texts| {
                    Ok(each(
                        self.permits_in_constraints(constraints, module, texts, memo, depth + 1)?,
                        self.permits_in_type(
                            &inside.type_,
                            components_module,
                            texts,
                            memo,
                            depth + 1,
                        )?,
                        both,
                    ))
                })?;
            }
            let presence = match constraint.presence.as_deref() {
                Some("PRESENT") => Some(true),
                Some("ABSENT") => Some(false),
                Some(_) => None,
                None if !partial && !choice => Some(true),
                None => None,
            };

            alternative.push(Component {
                name: constraint.name.clone(),
                // Only what can be absent is constrained in its presence.
                presence: presence.filter(|_| inside.can_be_absent),
                effective,
                kind: component.kind,
            });
        }

        if !partial {
            for inside in &components {
                if inside.can_be_absent && !named.iter().any(|named| named.name == inside.name) {
                    alternative.push(Component {
                        name: inside.name.clone(),
                        presence: Some(false),
                        effective: Effective::all(),
                        kind: Kind::Other,
                    });
                }
            }
        }

        alternative.retain(|component| {
            component.presence.is_some() || component.effective != Effective::all()
        });

        Ok(Some(Inner::components(vec![alternative])))
    }

    /// The integers of a single value or a range.
    fn ints_of(
        &self,
        value: &Value,
        named_numbers: &[NamedNumber],
        module: usize,
        depth: usize,
    ) -> CompileResult<Ints> {
        match value {
            Value::Range(lower, upper) => Ok(Ints::range(
                self.bound_of(lower, true, named_numbers, module, depth)?,
                self.bound_of(upper, false, named_numbers, module, depth)?,
            )),
            other => {
                let number = Bound::Int(self.integer_value(other, named_numbers, module, depth)?);

                Ok(Ints::range(number.clone(), number))
            }
        }
    }

    fn bound_of(
        &self,
        value: &Value,
        is_lower: bool,
        named_numbers: &[NamedNumber],
        module: usize,
        depth: usize,
    ) -> CompileResult<Bound> {
        match value {
            Value::Min => Ok(Bound::Min),
            Value::Max => Ok(Bound::Max),
            // The next integer in (X.680 51.4.3).
            Value::Excluded(inner) => {
                let bound = self.bound_of(inner, is_lower, named_numbers, module, depth)?;

                Ok(match is_lower {
                    true => bound.next(),
                    false => bound.previous(),
                })
            }
            other => Ok(Bound::Int(self.integer_value(
                other,
                named_numbers,
                module,
                depth,
            )?)),
        }
    }

    /// An integer given as a number, the name of a named number or a
    /// reference to a value.
    fn integer_value(
        &self,
        value: &Value,
        named_numbers: &[NamedNumber],
        module: usize,
        depth: usize,
    ) -> CompileResult<BigInt> {
        if depth > DEPTH {
            return Err("A value is defined by itself, or is too deep.".to_string());
        }

        match value {
            Value::Number(number) => integer_of(number)
                .ok_or_else(|| format!("The bound {number} of a constraint is not an integer.")),
            Value::Identifier(name) => {
                if let Some(named) = named_numbers.iter().find(|named| &named.name == name) {
                    return self.integer_value(&named.number, &[], module, depth + 1);
                }

                let (found, m) = self.lookup_value(name, module)?;

                self.integer_value(&found, &[], m, depth + 1)
            }
            other => Err(format!(
                "Expected an integer in a constraint, but got {}.",
                serde_json::to_string(&other.to_tree()).unwrap_or_default()
            )),
        }
    }

    /// The values of a REAL of a single value or a range, which are any
    /// if the compiler does not read a value of it: one in braces that is
    /// not of the associated type, which is told, or one by reference that
    /// is not found, which is told too.
    fn reals_of(&self, value: &Value, module: usize, depth: usize) -> CompileResult<Reals> {
        Ok(match value {
            Value::Range(lower, upper) => match (
                self.real_end(lower, module, depth)?,
                self.real_end(upper, module, depth)?,
            ) {
                (Some(lower), Some(upper)) => Reals::range(lower, upper),
                _ => Reals::unknown(),
            },
            other => match self.real_value(other, module, depth)? {
                Some((at, precise)) => Reals::value(at, precise),
                None => Reals::unknown(),
            },
        })
    }

    /// An end of a range of a REAL, and whether it is the double it is
    /// written as: MIN is its least value, MINUS-INFINITY, and MAX its
    /// greatest, NOT-A-NUMBER (X.680 51.4.2 NOTE, 51.4.4), which those of
    /// the type it constrains then limit.
    fn real_end(
        &self,
        value: &Value,
        module: usize,
        depth: usize,
    ) -> CompileResult<Option<(End, bool)>> {
        let (value, open) = match value {
            Value::Excluded(inner) => (inner.as_ref(), true),
            value => (value, false),
        };
        let at = match value {
            Value::Min => Some((Real::MinusInfinity, true)),
            Value::Max => Some((Real::NotANumber, true)),
            value => self.real_value(value, module, depth)?,
        };

        Ok(at.map(|(at, precise)| (End { at, open }, precise)))
    }

    /// A value of a REAL, as asnkit holds it, and whether it is exactly
    /// the value written, as far as `source::is_imprecise()` tells, of a
    /// number, as `-0`, which is minus zero (X.680 21.6 NOTE), a special
    /// value, a SEQUENCE of its associated type (21.5) or a reference to
    /// one of those.
    fn real_value(
        &self,
        value: &Value,
        module: usize,
        depth: usize,
    ) -> CompileResult<Option<(Real, bool)>> {
        if depth > DEPTH {
            return Err("A value is defined by itself, or is too deep.".to_string());
        }

        Ok(match value {
            // A whole number keeps its digits; one written with a point or
            // an exponent is its double, which is the number written unless
            // that asked for more precision.
            Value::Number(number) => {
                let written = number.to_string();

                written.parse::<f64>().ok().map(|double| {
                    let unsigned = written.strip_prefix('-').unwrap_or(&written);
                    let imprecise = crate::source::is_imprecise(unsigned, double.abs())
                        || self.imprecise.contains(&double.abs().to_bits());

                    (Real::of(double), !imprecise)
                })
            }
            Value::PlusInfinity => Some((Real::PlusInfinity, true)),
            Value::MinusInfinity => Some((Real::MinusInfinity, true)),
            Value::NotANumber => Some((Real::NotANumber, true)),
            Value::SequenceValue(members) => {
                let part = |name: &str| {
                    members
                        .iter()
                        .find(|(given, _)| given == name)
                        .and_then(|(_, value)| match value {
                            Value::Number(number) => integer_of(number),
                            _ => None,
                        })
                };

                match (part("mantissa"), part("base"), part("exponent")) {
                    (Some(mantissa), Some(base), Some(exponent)) => {
                        real_of_parts(&mantissa, &base, &exponent)
                            .map(|(double, precise)| (Real::of(double), precise))
                    }
                    _ => None,
                }
            }
            Value::Identifier(name) => match self.lookup_value(name, module) {
                Ok((found, m)) => self.real_value(&found, m, depth + 1)?,
                Err(_) => None,
            },
            _ => None,
        })
    }

    /// The effective permitted alphabet of the constraint of a `FROM`.
    fn eval_chars_constraint(
        &self,
        constraint: &Constraint,
        module: usize,
        depth: usize,
    ) -> CompileResult<Dim<Chars>> {
        match constraint {
            Constraint::ElementSetSpecs {
                root, extensible, ..
            } => {
                let mut dim = self.eval_chars_set(root, module, depth)?;

                dim.extensible |= *extensible;

                Ok(dim)
            }
            _ => Ok(Dim::all()),
        }
    }

    fn eval_chars_set(
        &self,
        set: &ElementSet,
        module: usize,
        depth: usize,
    ) -> CompileResult<Dim<Chars>> {
        Ok(match set {
            ElementSet::Union(sets) => {
                let mut dim: Option<Dim<Chars>> = None;

                for set in sets {
                    let next = self.eval_chars_set(set, module, depth)?;

                    dim = Some(match dim {
                        Some(dim) => dim.union(&next),
                        None => next,
                    });
                }

                dim.unwrap_or_else(Dim::all)
            }
            ElementSet::Intersection(sets) => {
                let mut dim: Option<Dim<Chars>> = None;

                for set in sets {
                    let next = self.eval_chars_set(set, module, depth)?;

                    dim = Some(match dim {
                        Some(dim) => dim.intersection(&next),
                        None => next,
                    });
                }

                dim.unwrap_or_else(Dim::all)
            }
            ElementSet::Except(set, _) => self.eval_chars_set(set, module, depth)?,
            ElementSet::All(_) => Dim::all(),
            ElementSet::Element(Element::Value(value)) => match self.chars_of(value, module, depth)
            {
                Some(chars) => Dim::of(chars),
                None => Dim::all(),
            },
            ElementSet::Element(_) => Dim::all(),
        })
    }

    /// The characters of a string, or of a range of characters, of a
    /// permitted alphabet.
    fn chars_of(&self, value: &Value, module: usize, depth: usize) -> Option<Chars> {
        match value {
            Value::Range(lower, upper) => {
                let lower = self.char_bound(lower, true, module, depth)?;
                let upper = self.char_bound(upper, false, module, depth)?;

                Some(Chars::normalized(vec![(lower, upper)]))
            }
            other => {
                let text = self.text_value(other, module, depth)?;

                Some(Chars::normalized(
                    text.chars().map(|c| (c as u32, c as u32)).collect(),
                ))
            }
        }
    }

    fn char_bound(
        &self,
        value: &Value,
        is_lower: bool,
        module: usize,
        depth: usize,
    ) -> Option<u32> {
        match value {
            Value::Min => Some(0),
            Value::Max => Some(char::MAX as u32),
            Value::Excluded(inner) => {
                let bound = self.char_bound(inner, is_lower, module, depth)?;

                Some(if is_lower {
                    bound.saturating_add(1)
                } else {
                    bound.saturating_sub(1)
                })
            }
            other => {
                let text = self.text_value(other, module, depth)?;
                let mut chars = text.chars();
                let first = chars.next()?;

                // A bound is a single character (X.680 51.4.4 NOTE).
                chars.next().is_none().then_some(first as u32)
            }
        }
    }

    fn text_value(&self, value: &Value, module: usize, depth: usize) -> Option<String> {
        if depth > DEPTH {
            return None;
        }

        match value {
            Value::Str(text) => Some(text.clone()),
            Value::Identifier(name) => {
                let (found, m) = self.lookup_value(name, module).ok()?;

                self.text_value(&found, m, depth + 1)
            }
            _ => None,
        }
    }

    /// Whether a restricted character string type permits each of
    /// `texts` in the root of its constraints and of those of the type it
    /// refers to, as `both()` tells. Each part of the constraints is
    /// looked at once for all of them, so that a union of many values is
    /// not gone through for each.
    fn permits_in_type(
        &self,
        type_: &Type,
        module: usize,
        texts: &[&str],
        memo: &mut Memo,
        depth: usize,
    ) -> CompileResult<Vec<Option<bool>>> {
        if depth > DEPTH {
            return Ok(vec![None; texts.len()]);
        }

        let module = self.module_of_type(type_, module);
        let referred = match &type_.body {
            Body::Referenced(name) if is_object_class_type_name(name) => {
                match self.lookup_object_class_type(name, module) {
                    Ok(Some((field, field_module))) => {
                        self.permits_in_type(&field, field_module, texts, memo, depth + 1)?
                    }
                    _ => vec![None; texts.len()],
                }
            }
            Body::Referenced(name) => match self.lookup_type(name, module) {
                Ok((m, t)) => self.permits_in_type(
                    &self.modules[m].types[t].type_,
                    m,
                    texts,
                    memo,
                    depth + 1,
                )?,
                Err(_) => vec![None; texts.len()],
            },
            _ => vec![Some(true); texts.len()],
        };
        let own = match &type_.common.constraints {
            Some(constraints) => {
                self.permits_in_constraints(constraints, module, texts, memo, depth + 1)?
            }
            None => vec![Some(true); texts.len()],
        };

        Ok(each(referred, own, both))
    }

    /// Whether the roots of constraints, applied one after the other,
    /// permit each of `texts`, as `both()` tells.
    fn permits_in_constraints(
        &self,
        constraints: &[Constraint],
        module: usize,
        texts: &[&str],
        memo: &mut Memo,
        depth: usize,
    ) -> CompileResult<Vec<Option<bool>>> {
        let mut permitted = vec![Some(true); texts.len()];

        for constraint in constraints {
            let next = match constraint {
                Constraint::ElementSetSpecs { root, .. } => {
                    self.permits_in_set(root, module, texts, memo, depth)?
                }
                // A general constraint does not change the values (X.682
                // 8.1); what a user-defined one, or one the compiler does
                // not read, permits is not known.
                Constraint::Table(_) | Constraint::Contents { .. } => vec![Some(true); texts.len()],
                Constraint::UserDefined | Constraint::Unsupported => vec![None; texts.len()],
            };

            permitted = each(permitted, next, both);
        }

        Ok(permitted)
    }

    fn permits_in_set(
        &self,
        set: &ElementSet,
        module: usize,
        texts: &[&str],
        memo: &mut Memo,
        depth: usize,
    ) -> CompileResult<Vec<Option<bool>>> {
        if depth > DEPTH {
            return Ok(vec![None; texts.len()]);
        }

        let not = |permitted: Vec<Option<bool>>| {
            permitted
                .into_iter()
                .map(|left_out| left_out.map(|left_out| !left_out))
                .collect::<Vec<_>>()
        };

        Ok(match set {
            // The single values of a union are found by their text, once
            // each, and the other parts are looked at for all the texts.
            ElementSet::Union(sets) => {
                let mut at: HashMap<&str, Vec<usize>> = HashMap::new();

                for (index, text) in texts.iter().enumerate() {
                    at.entry(text).or_default().push(index);
                }

                let mut permitted = vec![Some(false); texts.len()];
                let mut unread = false;

                for set in sets {
                    match set {
                        ElementSet::Element(Element::Value(value)) => {
                            match self.text_value(value, module, depth) {
                                Some(text) => {
                                    for index in at.get(text.as_str()).into_iter().flatten() {
                                        permitted[*index] = Some(true);
                                    }
                                }
                                None => unread = true,
                            }
                        }
                        set => {
                            let next = self.permits_in_set(set, module, texts, memo, depth + 1)?;

                            permitted = each(permitted, next, either);
                        }
                    }
                }

                if unread {
                    permitted = permitted
                        .into_iter()
                        .map(|permitted| either(permitted, None))
                        .collect();
                }

                permitted
            }
            ElementSet::Intersection(sets) => {
                let mut permitted = vec![Some(true); texts.len()];

                for set in sets {
                    let next = self.permits_in_set(set, module, texts, memo, depth + 1)?;

                    permitted = each(permitted, next, both);
                }

                permitted
            }
            ElementSet::Except(set, exclusions) => each(
                self.permits_in_set(set, module, texts, memo, depth + 1)?,
                not(self.permits_in_set(exclusions, module, texts, memo, depth + 1)?),
                both,
            ),
            ElementSet::All(exclusions) => {
                not(self.permits_in_set(exclusions, module, texts, memo, depth + 1)?)
            }
            ElementSet::Element(element) => match element {
                Element::Value(value) => {
                    let found = self.text_value(value, module, depth);

                    texts
                        .iter()
                        .map(|text| found.as_deref().map(|found| found == *text))
                        .collect()
                }
                Element::ContainedSubtype { type_, .. } => {
                    self.permits_in_type(type_, module, texts, memo, depth + 1)?
                }
                Element::Size(constraint) => {
                    let sizes = self
                        .eval_constraint(constraint, &Subject::sizes(), module, memo, depth + 1)?
                        .and_then(|sizes| sizes.range.root);

                    texts
                        .iter()
                        .map(|text| {
                            sizes
                                .as_ref()
                                .map(|sizes| sizes.contains(&BigInt::from(text.chars().count())))
                        })
                        .collect()
                }
                Element::PermittedAlphabet(constraint) => {
                    let chars = self
                        .eval_chars_constraint(constraint, module, depth + 1)?
                        .root;

                    texts
                        .iter()
                        .map(|text| {
                            chars
                                .as_ref()
                                .map(|chars| text.chars().all(|c| chars.contains(c)))
                        })
                        .collect()
                }
                Element::Pattern(_) | Element::InnerType(_) | Element::InnerTypes { .. } => {
                    vec![None; texts.len()]
                }
            },
        })
    }

    /// Writes the effective constraints of a type, and of the types in it,
    /// as the compiled specification has them.
    pub(super) fn write_effective(
        &self,
        type_: &mut Type,
        module: usize,
        memo: &mut Memo,
    ) -> CompileResult<()> {
        let module = self.module_of_type(type_, module);

        match &mut type_.body {
            Body::Sequence(members) | Body::Set(members) | Body::Choice(members) => {
                for item in members.iter_mut() {
                    match item {
                        MemberItem::Member(member) => {
                            self.write_effective(&mut member.type_, module, memo)?
                        }
                        MemberItem::Group(group) => {
                            for inner in group.iter_mut() {
                                if let MemberItem::Member(member) = inner {
                                    self.write_effective(&mut member.type_, module, memo)?;
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
                self.write_effective(element, module, memo)?;
            }
            _ => {}
        }

        // What the parser made of the constraints is replaced with what
        // they come to.
        type_.common.with_components = None;
        type_.common.with_component = None;

        if type_.common.constraints.is_none() {
            return Ok(());
        }

        let kind = self.subject_of(type_, module).kind;
        let effective = self.effective_of(type_, module, memo, 0)?;
        // A reference has those of its effective constraints written that
        // are not those of the type it refers to, which are taken from it
        // otherwise.
        let inherited = match type_.body {
            Body::Referenced(_) => {
                let mut bare = type_.clone();

                bare.common.constraints = None;

                Some(self.effective_of(&bare, module, memo, 0)?)
            }
            _ => None,
        };
        let constraint = constraint_values(&effective, inherited.as_ref(), kind);
        let common = &mut type_.common;

        common.size = constraint.size;
        common.permitted_alphabet = constraint.permitted_alphabet;
        common.with_components = constraint.with_components;
        common.with_component = constraint.with_component;
        common.single_values = constraint.single_values;

        // The value constraints of a REAL are not visible, and are kept as
        // they are written. The values they come to are written apart, of
        // the type alone, for the schemas: not of a component nor of the
        // elements, as nothing checks them.
        if kind == Kind::Real {
            let written = common.restricted_to.is_some() || common.with_components.is_some();

            common.real_values =
                reals_values(&effective, inherited.as_ref(), written).map(Box::new);
        } else {
            common.restricted_to = constraint.restricted_to;
        }

        Ok(())
    }
}

/// Effective constraints as a compiled specification has them, of what
/// a type of `kind` has: each is `None` if it is that of `inherited`, the
/// effective constraints of the type referred to, if any, or else no
/// constraint.
fn constraint_values(
    effective: &Effective,
    inherited: Option<&Effective>,
    kind: Kind,
) -> ElementConstraint {
    let mut constraint = ElementConstraint::default();

    match kind {
        Kind::Integer => {
            constraint.restricted_to = ints_values(
                &effective.range,
                inherited.map(|inherited| &inherited.range),
            );
        }
        Kind::Sized | Kind::String | Kind::List => {
            constraint.size =
                ints_values(&effective.size, inherited.map(|inherited| &inherited.size));
        }
        _ => {}
    }

    if kind == Kind::String {
        constraint.permitted_alphabet = chars_values(
            &effective.alphabet,
            inherited.map(|inherited| &inherited.alphabet),
        );
        constraint.single_values = strs_values(
            &effective.values,
            inherited.map(|inherited| &inherited.values),
        );
    }

    let inner = &effective.inner;
    // What is checked of an inner type constraint: nothing if it is all
    // values or extensible.
    let checked = |dim: &Dim<Inner>| match dim.extensible {
        false => dim.root.clone(),
        true => None,
    };

    if checked(inner) == inherited.and_then(|inherited| checked(&inherited.inner)) {
        return constraint;
    }

    match kind {
        Kind::Constructed | Kind::Real | Kind::Duration | Kind::CharacterString => {
            let mut values: Vec<Value> = match &inner.root {
                Some(Inner::Components(alternatives)) if kind == Kind::CharacterString => {
                    let Some(alternatives) = without_descriptor(alternatives) else {
                        return constraint;
                    };

                    alternatives
                        .iter()
                        .map(|alternative| {
                            Value::List(alternative.iter().map(component_value).collect())
                        })
                        .collect()
                }
                Some(Inner::Components(alternatives)) => alternatives
                    .iter()
                    .map(|alternative| {
                        Value::List(alternative.iter().map(component_value).collect())
                    })
                    .collect(),
                _ => vec![Value::List(Vec::new())],
            };

            if inner.extensible {
                values.push(Value::ExtensionMarker);
            }

            constraint.with_components = Some(values);
        }
        Kind::List => {
            let mut values: Vec<Value> = match &inner.root {
                Some(Inner::Element(alternatives, element_kind)) => alternatives
                    .iter()
                    .map(|alternative| {
                        Value::Element(Box::new(constraint_values(
                            alternative,
                            None,
                            *element_kind,
                        )))
                    })
                    .collect(),
                _ => vec![Value::Element(Box::default())],
            };

            if inner.extensible {
                values.push(Value::ExtensionMarker);
            }

            constraint.with_component = Some(values);
        }
        _ => {}
    }

    constraint
}

/// The alternatives of the inner subtyping of a CHARACTER STRING without
/// its `data-value-descriptor`, which is always absent (X.680 44.5): an
/// alternative that has it present has no value, and one that has it
/// absent has the rest. `None` if one of them is then no constraint, as
/// a CHARACTER STRING has with none, which is not written.
fn without_descriptor(alternatives: &[Vec<Component>]) -> Option<Vec<Vec<Component>>> {
    const DESCRIPTOR: &str = "data-value-descriptor";

    let alternatives: Vec<Vec<Component>> = alternatives
        .iter()
        .filter(|alternative| {
            !alternative
                .iter()
                .any(|component| component.name == DESCRIPTOR && component.presence == Some(true))
        })
        .map(|alternative| {
            alternative
                .iter()
                .filter(|component| component.name != DESCRIPTOR)
                .cloned()
                .collect()
        })
        .collect();

    match alternatives.iter().any(Vec::is_empty) {
        true => None,
        false => Some(alternatives),
    }
}

/// A constraint of a component, as a compiled specification has it.
fn component_value(component: &Component) -> Value {
    Value::Component(Box::new(ComponentConstraint {
        name: component.name.clone(),
        presence: component
            .presence
            .map(|present| if present { "PRESENT" } else { "ABSENT" }.to_string()),
        constraint: constraint_values(&component.effective, None, component.kind),
    }))
}

fn bound_value(bound: &Bound) -> Value {
    match bound {
        Bound::Min => Value::Min,
        Bound::Max => Value::Max,
        Bound::Int(number) => Value::Number(
            number
                .to_string()
                .parse::<Number>()
                .unwrap_or_else(|_| Number::from(0)),
        ),
    }
}

/// The root of an effective constraint of integers as values and ranges,
/// and an extension marker if it is extensible. `None` if it is that of
/// the type referred to, if any, or else no constraint.
fn ints_values(dim: &Dim<Ints>, inherited: Option<&Dim<Ints>>) -> Option<Vec<Value>> {
    let unchanged = match inherited {
        Some(inherited) => dim == inherited,
        None => dim.root.is_none() && !dim.extensible,
    };

    if unchanged {
        return None;
    }

    let mut values: Vec<Value> = match &dim.root {
        None => vec![Value::Range(Box::new(Value::Min), Box::new(Value::Max))],
        Some(ints) => ints
            .0
            .iter()
            .map(|(lower, upper)| {
                if lower == upper {
                    bound_value(lower)
                } else {
                    Value::Range(Box::new(bound_value(lower)), Box::new(bound_value(upper)))
                }
            })
            .collect(),
    };

    if dim.extensible {
        values.push(Value::ExtensionMarker);
    }

    Some(values)
}

/// A number of a REAL as a compiled specification has it: a whole number
/// that a double holds exactly as an integer, as `0`, and any other as
/// the double, as `-0.0` or `1.5`.
fn number_value(number: f64) -> Value {
    const EXACT: f64 = 9_007_199_254_740_992.0;

    if number.fract() == 0.0
        && number.abs() < EXACT
        && !(number == 0.0 && number.is_sign_negative())
    {
        Value::Number(Number::from(number as i64))
    } else {
        Number::from_f64(number).map_or(Value::NotANumber, Value::Number)
    }
}

fn real_value_of(at: Real) -> Value {
    match at {
        Real::MinusInfinity => Value::MinusInfinity,
        Real::Number(number) => number_value(number),
        Real::PlusInfinity => Value::PlusInfinity,
        Real::NotANumber => Value::NotANumber,
    }
}

/// The root of effective values of a REAL as the values and ranges it may
/// have, in order, with MIN and MAX for MINUS-INFINITY and NOT-A-NUMBER
/// at the ends of a range, followed by an `UnsupportedValue` if they may
/// be more than it has, and an extension marker if it is extensible,
/// then, if it is and they are known and not all values, those it may
/// have at all, as the root is written. `None` as of `ints_values()`,
/// and if it may have any value, with no `restricted_to` nor
/// `with_components`, `written`, which a reader would take for those of
/// a file of an earlier version.
fn reals_values(
    effective: &Effective,
    inherited: Option<&Effective>,
    written: bool,
) -> Option<Vec<Value>> {
    fn limit(effective: &Effective) -> Option<&Reals> {
        match effective.real.extensible {
            true => effective
                .real_limit
                .as_ref()
                .filter(|limit| limit.may != all_spans()),
            false => None,
        }
    }

    let dim = &effective.real;
    let unchanged = match inherited {
        Some(inherited) => *dim == inherited.real && limit(effective) == limit(inherited),
        None => {
            !dim.extensible
                && dim
                    .root
                    .as_ref()
                    .is_none_or(|root| !written && root.may == all_spans())
        }
    };

    if unchanged {
        return None;
    }

    let end = |end: End, least: Real, limit: Value| {
        if end == End::closed(least) {
            return limit;
        }

        match end.open {
            true => Value::Excluded(Box::new(real_value_of(end.at))),
            false => real_value_of(end.at),
        }
    };
    let written = |reals: &Reals, values: &mut Vec<Value>| {
        let count = values.len();

        values.extend(reals.may.iter().map(|span| {
            if span.lower == span.upper {
                real_value_of(span.lower.at)
            } else {
                Value::Range(
                    Box::new(end(span.lower, Real::MinusInfinity, Value::Min)),
                    Box::new(end(span.upper, Real::NotANumber, Value::Max)),
                )
            }
        }));

        // A root with no value surely has none.
        if !reals.exact && values.len() > count {
            values.push(Value::UnsupportedValue);
        }
    };
    let all = Reals::all();
    let mut values = Vec::new();

    written(dim.root.as_ref().unwrap_or(&all), &mut values);

    if dim.extensible {
        values.push(Value::ExtensionMarker);

        if let Some(limit) = limit(effective) {
            written(limit, &mut values);
        }
    }

    Some(values)
}

/// The root of effective single values of a string as the strings, in
/// order, and an extension marker if it is extensible, or `None` if it is
/// that of the type referred to, if any, or else no single values.
fn strs_values(dim: &Dim<Strs>, inherited: Option<&Dim<Strs>>) -> Option<Vec<Value>> {
    if inherited == Some(dim) {
        return None;
    }

    // A root that is not known is not written, and a reference then has
    // the values of the type it refers to, of which its own are some
    // (X.680 50.11): that is so only if `KEEP_UNTOLD` is not, which
    // otherwise keeps a root of a reference of some of them.
    let root = dim.root.as_ref()?;
    let mut values: Vec<Value> = root.0.iter().cloned().map(Value::Str).collect();

    if dim.extensible {
        values.push(Value::ExtensionMarker);
    }

    Some(values)
}

/// The root of an effective permitted alphabet as ranges of characters,
/// or `None` if it is that of the type referred to, if any, or else no
/// permitted alphabet.
fn chars_values(dim: &Dim<Chars>, inherited: Option<&Dim<Chars>>) -> Option<Vec<Value>> {
    if inherited == Some(dim) {
        return None;
    }

    // None is not a reference, as the root of a reference is not more than
    // that of the type it refers to.
    dim.root.as_ref().map(|chars| {
        let range = |lower: u32, upper: u32| {
            Some(Value::Range(
                Box::new(Value::Str(char::from_u32(lower)?.to_string())),
                Box::new(Value::Str(char::from_u32(upper)?.to_string())),
            ))
        };

        // The surrogates are not characters, and are left out.
        chars
            .0
            .iter()
            .flat_map(|(lower, upper)| {
                [
                    (*lower <= 0xD7FF).then(|| range(*lower, (*upper).min(0xD7FF))),
                    (*upper >= 0xE000).then(|| range((*lower).max(0xE000), *upper)),
                ]
            })
            .flatten()
            .flatten()
            .collect()
    })
}
