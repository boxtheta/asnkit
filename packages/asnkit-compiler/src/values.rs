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

use crate::ast::{
    self, Body, Constraint, Element, ElementSet, EnumItem, MemberItem, Module, NamedNumber, Type,
    Value,
};
use crate::compile::{is_builtin_type_name, is_restricted_string_type};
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
    /// told.
    Unresolved(String),
    /// A name in it, or in its type, is imported from the module told,
    /// which is not given; the reason is told first.
    Imported(String, String),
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
    SequenceOf(&'a Type),
    SetOf(&'a Type),
    /// `EXTERNAL`, `EMBEDDED PDV` or `CHARACTER STRING`, of which values
    /// are in braces and are not looked into.
    Structured(&'a str),
    /// An open type or an `ANY`, which takes any value.
    Open,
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
            Kind::SequenceOf(_) => "SEQUENCE OF",
            Kind::SetOf(_) => "SET OF",
            Kind::Open => "an open type",
        }
    }

    /// Values of two kinds of the same family may be values of the same
    /// type; of two families, never. The character string types and the
    /// time types are one family, as their values are strings that map to
    /// one another (X.680 B.5), and an open type is of every family.
    fn family(&self) -> Option<&str> {
        match self {
            Kind::Text(_) | Kind::Time(_) => Some("string"),
            Kind::Open => None,
            Kind::Structured(name) => Some(name),
            other => Some(other.name()),
        }
    }

    /// Whether its values have a size (X.680 51.5.1), which the compiler
    /// can tell.
    fn is_sized(&self) -> bool {
        match self {
            Kind::BitString(named) => named.is_empty(),
            Kind::OctetString | Kind::SequenceOf(_) | Kind::SetOf(_) => true,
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
        "ANY" | "OpenType" => Kind::Open,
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

    fn contains(&self, number: &BigInt) -> bool {
        self.0.iter().any(|(lower, upper)| {
            lower.as_ref().is_none_or(|lower| lower <= number)
                && upper.as_ref().is_none_or(|upper| number <= upper)
        })
    }

    fn union(mut self, other: Ints) -> Ints {
        self.0.extend(other.0);

        self
    }

    fn intersection(&self, other: &Ints) -> Ints {
        let mut ranges = Vec::new();

        for (a_lower, a_upper) in &self.0 {
            for (b_lower, b_upper) in &other.0 {
                let lower = match (a_lower, b_lower) {
                    (Some(a), Some(b)) => Some(a.max(b).clone()),
                    (a, b) => a.clone().or(b.clone()),
                };
                let upper = match (a_upper, b_upper) {
                    (Some(a), Some(b)) => Some(a.min(b).clone()),
                    (a, b) => a.clone().or(b.clone()),
                };

                if let (Some(lower), Some(upper)) = (&lower, &upper)
                    && lower > upper
                {
                    continue;
                }

                ranges.push((lower, upper));
            }
        }

        Ints(ranges)
    }
}

/// A single value of a constraint, as a value of its type is compared
/// with it.
#[derive(Debug, Clone, PartialEq)]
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

    match value {
        Value::Number(number) => number.to_string(),
        Value::Bool(true) => "TRUE".to_string(),
        Value::Bool(false) => "FALSE".to_string(),
        Value::Str(text) => format!("\"{}\"", text.replace('"', "\"\"")),
        Value::Identifier(name) => name.clone(),
        Value::BinaryString(bits) => format!("'{bits}'B"),
        Value::HexString(digits) => format!("'{}'H", digits.to_uppercase()),
        Value::Null => "NULL".to_string(),
        Value::PlusInfinity => "PLUS-INFINITY".to_string(),
        Value::MinusInfinity => "MINUS-INFINITY".to_string(),
        Value::NotANumber => "NOT-A-NUMBER".to_string(),
        Value::List(items) if items.is_empty() => "{ }".to_string(),
        Value::List(items) if components(items) => {
            let items: Vec<String> = items
                .iter()
                .map(|item| match item {
                    Value::NamedValue(name, number) => format!("{name}({})", notation(number)),
                    other => notation(other),
                })
                .collect();

            format!("{{ {} }}", items.join(" "))
        }
        Value::List(items) => {
            let items: Vec<String> = items.iter().map(notation).collect();

            format!("{{ {} }}", items.join(", "))
        }
        Value::NamedValue(name, value) => format!("{name} : {}", notation(value)),
        Value::SequenceValue(members) => {
            let members: Vec<String> = members
                .iter()
                .map(|(name, value)| format!("{name} {}", notation(value)))
                .collect();

            format!("{{ {} }}", members.join(", "))
        }
        _ => "a value".to_string(),
    }
}

/// A value by reference that is defined by itself, through the values
/// told, which is not a value.
pub(crate) fn defined_by_itself(way: &[String]) -> Problem {
    // The last is one before it again.
    let names: Vec<String> = way[1..way.len() - 1]
        .iter()
        .map(|name| format!("'{name}'"))
        .collect();
    let through = match names.as_slice() {
        [] => String::new(),
        [one] => format!(", through {one}"),
        [first @ .., last] => format!(", through {} and {last}", first.join(", ")),
    };

    Problem::NotOfType(
        format!("'{}'", way[0]),
        format!("is defined by itself{through}, and is not a value"),
    )
}

/// A problem of a value told with the value by reference it was written
/// as, if any.
fn as_written(problem: Problem, first: Option<&str>) -> Problem {
    match (problem, first) {
        (Problem::NotOfType(value, why), Some(first)) if value != format!("'{first}'") => {
            Problem::NotOfType(format!("'{first}' ({value})"), why)
        }
        (problem, _) => problem,
    }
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
/// `COMPONENTS OF` opened, each with whether it is an extension
/// addition, or `None` if a type of `COMPONENTS OF` is not followed.
type Members<'a> = Vec<(&'a ast::Member, bool)>;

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
}

/// The dummy parameters of a parameterized assignment, which are not
/// followed: the module it is in, and their names.
pub(crate) type Dummies<'d> = Option<(usize, &'d [String])>;

impl<'a> Values<'a> {
    pub(crate) fn new(modules: &'a [Module]) -> Values<'a> {
        Values {
            modules,
            lookup: Lookup::new(modules),
            chains: RefCell::new(HashMap::new()),
            following: RefCell::new(HashSet::new()),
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
            return Err(Problem::Unresolved(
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
                    return Err(Problem::Unresolved(format!(
                        "its type, '{name}', is a dummy parameter"
                    )));
                }

                return match self.lookup.find(module, Section::Type, name) {
                    Found::At(m, t) => {
                        let target = &self.modules[m].types[t].type_;

                        if target.common.parameters.is_some() {
                            return Err(Problem::Unresolved(format!(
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
                    Found::Nowhere => Err(Problem::Unresolved(format!(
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
            Body::SequenceOf(element, _) => Kind::SequenceOf(element),
            Body::SetOf(element, _) => Kind::SetOf(element),
            Body::AnyDefinedBy(..) => Kind::Open,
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
                        Ok(Step::End(Kind::Open))
                    }
                    _ => Err(Problem::Unresolved(format!(
                        "its type, {name}, is not a field of values"
                    ))),
                }
            }
            Found::Elsewhere(from) => Err(Problem::Imported(
                format!("class '{class}' is imported from module '{from}', which is not given"),
                from,
            )),
            Found::Nowhere => Err(Problem::Unresolved(format!(
                "its type, {name}, is not found"
            ))),
        }
    }

    /// A type, written in `module`, followed to what it is, however many
    /// references it takes, each type followed once.
    pub(crate) fn chain(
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

                break Err(Problem::Unresolved(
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
        type_: &Type,
        module: usize,
        dummies: Dummies,
    ) -> Rc<Chain<'a>> {
        let Some(constraints) = &type_.common.constraints else {
            return chain.clone();
        };
        let mut sure = chain.sure.clone();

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

            if chain.kind.is_sized() {
                sure.sizes = intersect(sure.sizes, self.sizes_of_set(root, module, dummies));
            }

            if matches!(
                chain.kind,
                Kind::Boolean | Kind::Text(_) | Kind::Enumerated(_)
            ) && let Some(singles) = self.singles_of_set(root, &chain.kind)
            {
                sure.singles = Some(match sure.singles {
                    Some(before) => before.into_iter().filter(|s| singles.contains(s)).collect(),
                    None => singles,
                });
            }
        }

        Rc::new(Chain {
            sure,
            ..(**chain).clone()
        })
    }

    /// The integers a set of a constraint surely has all those of, or
    /// `None` if that is not told.
    fn ints_of_set(
        &self,
        set: &ElementSet,
        named: &[NamedNumber],
        module: usize,
        dummies: Dummies,
    ) -> Option<Ints> {
        match set {
            ElementSet::Union(sets) => {
                let mut ints = Ints(Vec::new());

                for set in sets {
                    ints = ints.union(self.ints_of_set(set, named, module, dummies)?);
                }

                Some(ints)
            }
            // Of an intersection, what each has is a part of.
            ElementSet::Intersection(sets) => sets
                .iter()
                .filter_map(|set| self.ints_of_set(set, named, module, dummies))
                .reduce(|a, b| a.intersection(&b)),
            ElementSet::Except(set, _) => self.ints_of_set(set, named, module, dummies),
            ElementSet::Element(Element::Value(Value::Range(lower, upper))) => {
                let lower = self.bound(lower, true, named, module, dummies)?;
                let upper = self.bound(upper, false, named, module, dummies)?;

                Some(Ints(vec![(lower, upper)]))
            }
            ElementSet::Element(Element::Value(value)) => {
                Some(Ints::one(self.integer(value, named, module, dummies)?))
            }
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

    /// An integer of a constraint: a number, a named number or a value by
    /// reference that is an INTEGER.
    fn integer(
        &self,
        value: &Value,
        named: &[NamedNumber],
        module: usize,
        dummies: Dummies,
    ) -> Option<BigInt> {
        match value {
            Value::Number(number) => integer_of(number),
            Value::Identifier(name) => {
                if let Some(number) = named.iter().find(|n| &n.name == name) {
                    return self.integer(&number.number, &[], module, dummies);
                }

                match self.referred(name, module, dummies) {
                    Ok(Typed::Integer(number)) => Some(number),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The sizes a set of a constraint surely has all values of within.
    fn sizes_of_set(&self, set: &ElementSet, module: usize, dummies: Dummies) -> Option<Ints> {
        match set {
            ElementSet::Union(sets) => {
                let mut ints = Ints(Vec::new());

                for set in sets {
                    ints = ints.union(self.sizes_of_set(set, module, dummies)?);
                }

                Some(ints)
            }
            ElementSet::Intersection(sets) => sets
                .iter()
                .filter_map(|set| self.sizes_of_set(set, module, dummies))
                .reduce(|a, b| a.intersection(&b)),
            ElementSet::Except(set, _) => self.sizes_of_set(set, module, dummies),
            ElementSet::Element(Element::Size(constraint)) => match constraint.as_ref() {
                Constraint::ElementSetSpecs {
                    root,
                    extensible: false,
                    ..
                } => self.ints_of_set(root, &[], module, dummies),
                _ => None,
            },
            _ => None,
        }
    }

    /// The single values a set of a constraint has, if it is only single
    /// values that are told in full.
    fn singles_of_set(&self, set: &ElementSet, kind: &Kind) -> Option<Vec<Single>> {
        match set {
            ElementSet::Union(sets) => {
                let mut singles = Vec::new();

                for set in sets {
                    singles.extend(self.singles_of_set(set, kind)?);
                }

                Some(singles)
            }
            ElementSet::Intersection(sets) => {
                sets.iter().find_map(|set| self.singles_of_set(set, kind))
            }
            ElementSet::Except(set, _) => self.singles_of_set(set, kind),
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
    /// it is not given, as a value of the type of the value it refers to.
    /// A value by reference is followed to the value it is, however long
    /// the way, and judged by the type of each value on the way: gives
    /// the value, and the kind and the description of the type of the
    /// last.
    fn follow(
        &self,
        value: &Value,
        module: usize,
        governing: Option<(&Rc<Chain<'a>>, &str)>,
        dummies: Dummies,
    ) -> Result<(Typed, Option<Rc<Chain<'a>>>, String), Problem> {
        // The values by reference on the way, each with the type of the
        // value it names, the first first.
        let mut way: Vec<String> = Vec::new();
        let mut types: Vec<(Rc<Chain<'a>>, String)> = Vec::new();
        let mut passed: HashSet<(usize, usize)> = HashSet::new();
        let (mut value, mut module) = (value, module);
        let mut current: Option<(Rc<Chain<'a>>, String)> =
            governing.map(|(chain, what)| (chain.clone(), what.to_string()));
        let first = |way: &[String]| way.first().cloned();

        while let Value::Identifier(name) = value {
            // A name the type has for one of its values.
            if let Some((chain, _)) = &current {
                match chain.kind {
                    Kind::Enumerated(items) if has_item(items, name) => break,
                    Kind::Integer(named) if named.iter().any(|n| &n.name == name) => break,
                    Kind::Open => break,
                    _ => {}
                }
            }

            if Self::is_dummy(if way.is_empty() { dummies } else { None }, module, name) {
                return Err(Problem::Unresolved(format!(
                    "'{name}' is a dummy parameter"
                )));
            }

            match self.lookup.find(module, Section::Value, name) {
                Found::At(m, v) => {
                    way.push(name.clone());

                    if !passed.insert((m, v)) {
                        return Err(defined_by_itself(&way));
                    }

                    let assignment = &self.modules[m].values[v];
                    let type_ = assignment.source.type_.as_deref().ok_or_else(|| {
                        Problem::Unresolved(format!("the type of '{name}' is not read"))
                    })?;

                    if assignment.source.parameterized {
                        return Err(Problem::Unresolved(format!("'{name}' is parameterized")));
                    }

                    let chain = self.chain(type_, m, None)?;
                    let what = type_description(type_, &chain.kind);

                    if let Some(previous) = current.take() {
                        types.push(previous);
                    }

                    current = Some((chain, what));
                    (value, module) = (&assignment.value, m);
                }
                Found::Elsewhere(from) => {
                    return Err(Problem::Imported(
                        format!(
                            "value '{name}' is imported from module '{from}', which is not given"
                        ),
                        from,
                    ));
                }
                Found::Nowhere => {
                    let elsewhere = [Section::Object, Section::ObjectSet, Section::Type]
                        .into_iter()
                        .any(|section| self.lookup.at(module, section, name).is_some());

                    if elsewhere {
                        return Err(Problem::Unresolved(format!(
                            "'{name}' names no value, but something else"
                        )));
                    }

                    let problem = match &current {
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
                        None => {
                            Problem::NotOfType(format!("'{name}'"), "names no value".to_string())
                        }
                    };

                    return Err(as_written(problem, first(&way).as_deref()));
                }
            }
        }

        let Some((chain, what)) = current else {
            // A value that is not by reference, with no type.
            return Err(Problem::Unresolved("its type is not told".to_string()));
        };

        let mut typed = self
            .literal(
                value,
                module,
                &chain,
                &what,
                if way.is_empty() { dummies } else { None },
            )
            .map_err(|problem| as_written(problem, first(&way).as_deref()))?;
        let (mut from, mut from_what) = (chain, what);

        // Each type on the way back, of which the value must be one too.
        while let Some((to, to_what)) = types.pop() {
            typed = self
                .converted(typed, &from, &from_what, &to, &to_what)
                .map_err(|problem| as_written(problem, first(&way).as_deref()))?;
            (from, from_what) = (to, to_what);
        }

        Ok((typed, Some(from), from_what))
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
        let not_of_type = || {
            Err(Problem::NotOfType(
                notation(value),
                format!("is not a value of {what}"),
            ))
        };
        let other = || Ok(Typed::Other(value.clone()));

        let typed = match (chain.kind, value) {
            (Kind::Open, _) => return other(),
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
                let number = named.iter().find(|n| &n.name == name);

                match number.and_then(|n| self.integer(&n.number, &[], chain.module, None)) {
                    Some(number) => Typed::Integer(number),
                    None => {
                        return Err(Problem::Unresolved(format!(
                            "the number of '{name}' is not followed"
                        )));
                    }
                }
            }
            (Kind::Enumerated(_), Value::Identifier(name)) => Typed::Enumerated(name.clone()),
            (
                Kind::Real,
                Value::Number(_) | Value::PlusInfinity | Value::MinusInfinity | Value::NotANumber,
            ) => Typed::Other(value.clone()),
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
            (Kind::ObjectIdentifier | Kind::RelativeOid, Value::List(components)) => {
                for component in components {
                    let number = match component {
                        Value::NamedValue(_, number) => number.as_ref(),
                        other => other,
                    };
                    let is_arc = match number {
                        Value::Number(number) => {
                            integer_of(number).is_some_and(|n| n >= BigInt::ZERO)
                        }
                        // A name of X.660, or a value by reference.
                        Value::Identifier(_) => true,
                        _ => false,
                    };

                    if !is_arc {
                        return Err(Problem::NotOfType(
                            notation(value),
                            format!(
                                "has {}, which is not the number of an arc, of {what}",
                                notation(number)
                            ),
                        ));
                    }
                }

                Typed::Other(value.clone())
            }
            (Kind::Text(_), Value::Str(text)) => Typed::Text(text.clone()),
            // A quadruple, a tuple or characters given otherwise, which
            // are not looked into.
            (Kind::Text(_) | Kind::Time(_), Value::List(_)) => Typed::Other(value.clone()),
            (Kind::Time(_), Value::Str(_)) => Typed::Other(value.clone()),
            (Kind::Structured(_), Value::SequenceValue(_) | Value::List(_) | Value::Str(_)) => {
                Typed::Other(value.clone())
            }
            (Kind::Sequence(items) | Kind::Set(items), Value::SequenceValue(given)) => {
                self.components(value, given, items, (chain.module, module), what, dummies)?;

                Typed::Other(value.clone())
            }
            (Kind::Sequence(items) | Kind::Set(items), Value::List(given)) if given.is_empty() => {
                self.components(value, &[], items, (chain.module, module), what, dummies)?;

                Typed::Other(value.clone())
            }
            (Kind::Choice(items), Value::NamedValue(name, inner)) => {
                let Some(members) = self.members(items, chain.module) else {
                    return Err(Problem::Unresolved(
                        "its type has COMPONENTS OF a type that is not followed".to_string(),
                    ));
                };
                let Some((member, _)) = members.iter().find(|(member, _)| &member.name == name)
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
                    (&member.type_, chain.module),
                    dummies,
                )?;

                Typed::Other(value.clone())
            }
            (Kind::SequenceOf(element) | Kind::SetOf(element), Value::List(items)) => {
                for item in items {
                    self.element(value, item, module, (element, chain.module), dummies)?;
                }

                Typed::Other(value.clone())
            }
            // `{ name value, ... }` of elements that are named.
            (Kind::SequenceOf(element) | Kind::SetOf(element), Value::SequenceValue(items)) => {
                for (_, item) in items {
                    self.element(value, item, module, (element, chain.module), dummies)?;
                }

                Typed::Other(value.clone())
            }
            _ => return not_of_type(),
        };

        self.permitted(typed, chain, what)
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
                    Err(Problem::NotOfType(..)) | Err(_) => continue,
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

    /// The members of a SEQUENCE, a SET or a CHOICE, with each whether it
    /// is an extension addition, or `None` if one is `COMPONENTS OF` a
    /// type that is not followed.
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
                MemberItem::Member(member) => members.push((member, addition)),
                MemberItem::Group(group) => {
                    for inner in group {
                        if let MemberItem::Member(member) = inner {
                            members.push((member, true));
                        }
                    }
                }
                MemberItem::ExtensionMarker => addition = !addition,
                MemberItem::ComponentsOf(name) => {
                    let (m, t) = self.lookup.at(module, Section::Type, name)?;

                    if !seen.insert((m, t)) {
                        return None;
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
                                    MemberItem::Member(member) => members.push((member, addition)),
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
    fn components(
        &self,
        value: &Value,
        given: &[(String, Value)],
        items: &'a [MemberItem],
        (type_module, module): (usize, usize),
        what: &str,
        dummies: Dummies,
    ) -> Result<(), Problem> {
        let Some(members) = self.members(items, type_module) else {
            return Err(Problem::Unresolved(
                "its type has COMPONENTS OF a type that is not followed".to_string(),
            ));
        };

        for (name, inner) in given {
            let Some((member, _)) = members.iter().find(|(member, _)| &member.name == name) else {
                return Err(Problem::NotOfType(
                    notation(value),
                    format!("has '{name}', which is not a member of {what}"),
                ));
            };

            self.inner(
                value,
                (name, inner),
                module,
                (&member.type_, type_module),
                dummies,
            )?;
        }

        for (member, addition) in &members {
            if !addition
                && !member.optional
                && member.default.is_none()
                && !given.iter().any(|(name, _)| name == &member.name)
            {
                return Err(Problem::NotOfType(
                    notation(value),
                    format!("has no value of '{}', which {what} has", member.name),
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
        match self.typed(inner, module, type_, type_module, dummies) {
            Err(Problem::NotOfType(inner, why)) => Err(Problem::NotOfType(
                notation(value),
                format!("has {inner} for '{name}', which {why}"),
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
        match self.typed(item, module, type_, type_module, dummies) {
            Err(Problem::NotOfType(inner, why)) => Err(Problem::NotOfType(
                notation(value),
                format!("has {inner}, which {why}"),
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
            (Typed::Other(Value::List(items)), Kind::SequenceOf(_) | Kind::SetOf(_)) => {
                Some(BigInt::from(items.len()))
            }
            (Typed::Other(Value::SequenceValue(items)), Kind::SequenceOf(_) | Kind::SetOf(_)) => {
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

        Ok(typed)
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
        Typed::Text(text) => format!("\"{}\"", text.replace('"', "\"\"")),
        Typed::Null => "NULL".to_string(),
        Typed::Other(value) => notation(value),
    }
}

// ----------------------------------------------------------------------
// The check of a specification

/// What the elements of a constraint are, of which some types can not
/// have some (X.680 51).
#[derive(Clone, Copy)]
enum Form {
    Range,
    Size,
    From,
    Pattern,
    WithComponent,
    WithComponents,
}

impl Form {
    fn name(self) -> &'static str {
        match self {
            Form::Range => "a range of values",
            Form::Size => "SIZE",
            Form::From => "FROM",
            Form::Pattern => "PATTERN",
            Form::WithComponent => "WITH COMPONENT",
            Form::WithComponents => "WITH COMPONENTS",
        }
    }

    /// Whether a type of `kind` surely can not have it.
    fn refused_by(self, kind: &Kind) -> bool {
        use Kind::*;

        match self {
            // X.680 51.4.1, and FROM, of which ranges are looked at
            // apart.
            Form::Range => !matches!(kind, Integer(_) | Real | Open),
            // X.680 51.5.1: of the time types, UTCTime and
            // GeneralizedTime are character strings (X.680 46, 47), and so
            // is ObjectDescriptor (X.680 48); the others are of TIME
            // (X.680 38). CHARACTER STRING is one too.
            Form::Size => match kind {
                Time(name) => !matches!(*name, "UTCTime" | "GeneralizedTime" | "ObjectDescriptor"),
                Structured(name) => *name != "CHARACTER STRING",
                _ => matches!(
                    kind,
                    Boolean
                        | Integer(_)
                        | Enumerated(_)
                        | Real
                        | Null
                        | ObjectIdentifier
                        | RelativeOid
                        | Sequence(_)
                        | Set(_)
                        | Choice(_)
                ),
            },
            // X.680 51.7.1 and 51.9.1.
            Form::From | Form::Pattern => matches!(
                kind,
                Boolean
                    | Integer(_)
                    | Enumerated(_)
                    | Real
                    | Null
                    | ObjectIdentifier
                    | RelativeOid
                    | BitString(_)
                    | OctetString
                    | Sequence(_)
                    | Set(_)
                    | Choice(_)
                    | SequenceOf(_)
                    | SetOf(_)
            ),
            // X.680 51.8.1.
            Form::WithComponent => matches!(
                kind,
                Boolean
                    | Integer(_)
                    | Enumerated(_)
                    | Real
                    | Null
                    | ObjectIdentifier
                    | RelativeOid
                    | BitString(_)
                    | OctetString
                    | Text(_)
                    | Sequence(_)
                    | Set(_)
                    | Choice(_)
            ),
            // X.680 51.8.1.
            Form::WithComponents => matches!(
                kind,
                Boolean
                    | Integer(_)
                    | Enumerated(_)
                    | Null
                    | ObjectIdentifier
                    | RelativeOid
                    | BitString(_)
                    | OctetString
                    | Text(_)
                    | SequenceOf(_)
                    | SetOf(_)
            ),
        }
    }
}

/// Where something checked is: its path from the assignment, as
/// `T.member[]` for the elements of a member, its module and its place.
struct At<'p> {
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
    /// number; and at a constraint of a form its type can not have.
    pub(crate) fn check(&self, files: Option<&[String]>) -> Result<(), String> {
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
                    path: &assignment.name,
                    module: m,
                    location: assignment.location,
                };

                self.check_type(&assignment.type_, &at, dummies, files)?;
            }

            for (v, assignment) in module.values.iter().enumerate() {
                let Some(type_) = self.type_of_value(m, v) else {
                    continue;
                };

                let Err(Problem::NotOfType(value, why)) =
                    self.typed(&assignment.value, m, type_, m, None)
                else {
                    continue;
                };
                let place = Self::place(files, assignment.location);
                let own = Value::Identifier(assignment.name.clone());

                // A value defined by itself is told from itself.
                if why.starts_with("is defined by itself")
                    && let Err(Problem::NotOfType(value, why)) = self.typed(&own, m, type_, m, None)
                    && value == format!("'{}'", assignment.name)
                {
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
                        path: &path,
                        module: m,
                        location: field.location.or(class.location),
                    };

                    self.check_type(&field.type_, &at, dummies, files)?;
                }
            }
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

        self.check_numbers(type_, at, dummies)
            .map_err(|message| format!("{message}{place}."))?;

        if let Some(constraints) = &type_.common.constraints {
            self.check_constraints(type_, constraints, at, dummies)
                .map_err(|message| {
                    format!(
                        "The constraint of '{}' in module '{module_name}' {message}{place}.",
                        at.path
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
                            path: &path,
                            module: at.module,
                            location: member.location.or(at.location),
                        };

                        if let Some(default) = &member.default
                            && let Err(Problem::NotOfType(value, why)) =
                                self.typed(default, at.module, &member.type_, at.module, dummies)
                        {
                            return Err(format!(
                                "The default of '{path}' in module '{module_name}' is {value}, \
                                 which {why}{}.",
                                Self::place(files, inner.location)
                            ));
                        }

                        self.check_type(&member.type_, &inner, dummies, files)?;
                    }
                }
            }
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
                let path = format!("{}[]", at.path);
                let inner = At {
                    path: &path,
                    module: at.module,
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
    /// one of an INTEGER (X.680 19.3, 20.2, 22.2), and of a bit is not
    /// negative (X.680 22.2); no two have the same name (X.680 19.5,
    /// 20.3, 22.5), nor two named numbers or named bits the same number
    /// (X.680 19.4, 22.4).
    fn check_numbers(&self, type_: &Type, at: &At, dummies: Dummies) -> Result<(), String> {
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
        let mut told: Vec<(&str, BigInt, usize)> = Vec::new();
        // How many items are in the root of an enumeration.
        let root = match &type_.body {
            Body::Enumerated(items) => items
                .iter()
                .position(|item| matches!(item, EnumItem::ExtensionMarker))
                .unwrap_or(items.len()),
            _ => numbers.len(),
        };

        for (index, number) in numbers.iter().enumerate() {
            if numbers[..index].iter().any(|n| n.name == number.name) {
                return Err(format!(
                    "Type {subject} has two {what}s '{}', where each has a name of its own",
                    number.name
                ));
            }

            let value = match &number.number {
                Value::Number(value) => match integer_of(value) {
                    Some(value) => value,
                    None => continue,
                },
                Value::Identifier(name) => match self.referred(name, at.module, dummies) {
                    Ok(Typed::Integer(value)) => value,
                    Ok(other) => {
                        return Err(format!(
                            "The number of {what} '{}' of {subject} is '{name}' ({}), which is \
                             not a value of INTEGER",
                            number.name,
                            describe_typed(&other)
                        ));
                    }
                    Err(Problem::NotOfType(value, why)) => {
                        return Err(format!(
                            "The number of {what} '{}' of {subject} is {value}, which {why}",
                            number.name
                        ));
                    }
                    Err(_) => continue,
                },
                _ => continue,
            };

            if is_bit && value < BigInt::ZERO {
                return Err(format!(
                    "The number of {what} '{}' of {subject} is {value}, which is negative, and \
                     the number of a bit is not",
                    number.name
                ));
            }

            if let Some((other, ..)) = told.iter().find(|(_, other, _)| *other == value) {
                return Err(format!(
                    "Type {subject} has the number {value} for two {what}s, '{other}' and '{}', \
                     where each has a number of its own",
                    number.name
                ));
            }

            // After the extension marker, each is greater than those
            // before it there (X.680 20.4).
            if index >= root
                && let Some((other, before, _)) = told
                    .iter()
                    .filter(|(.., at)| *at >= root)
                    .max_by(|(_, a, _), (_, b, _)| a.cmp(b))
                && value < *before
            {
                return Err(format!(
                    "Type {subject} has the number {value} for {what} '{}' after the extension \
                     marker, which is not greater than {before} of '{other}' before it there",
                    number.name
                ));
            }

            told.push((&number.name, value, index));
        }

        Ok(())
    }

    /// Checks the elements of the constraints of a type, as told after
    /// `The constraint of 'T' in module 'M'`.
    fn check_constraints(
        &self,
        type_: &'a Type,
        constraints: &[Constraint],
        at: &At,
        dummies: Dummies,
    ) -> Result<(), String> {
        let Ok(chain) = self.chain(type_, at.module, dummies) else {
            return Ok(());
        };
        // The type the values of the constraint are of, without what the
        // constraints permit.
        let parent = Chain {
            kind: chain.kind,
            module: chain.module,
            sure: Sure::default(),
        };
        let what = type_description(type_, &chain.kind);

        for constraint in constraints {
            if let Constraint::ElementSetSpecs {
                root, additions, ..
            } = constraint
            {
                for set in std::iter::once(root).chain(additions) {
                    self.check_set(set, &parent, &what, at.module, dummies, false)?;
                }
            }
        }

        Ok(())
    }

    fn check_set(
        &self,
        set: &ElementSet,
        parent: &Chain<'a>,
        what: &str,
        module: usize,
        dummies: Dummies,
        in_from: bool,
    ) -> Result<(), String> {
        let refused = |form: Form| -> Result<(), String> {
            match form.refused_by(&parent.kind) {
                true => Err(format!(
                    "has {}, which a constraint of {what} can not have",
                    form.name()
                )),
                false => Ok(()),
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
                _ => Ok(()),
            }
        };

        match set {
            ElementSet::Union(sets) | ElementSet::Intersection(sets) => {
                for set in sets {
                    self.check_set(set, parent, what, module, dummies, in_from)?;
                }
            }
            ElementSet::Except(set, exclusions) => {
                self.check_set(set, parent, what, module, dummies, in_from)?;
                self.check_set(exclusions, parent, what, module, dummies, in_from)?;
            }
            ElementSet::All(exclusions) => {
                self.check_set(exclusions, parent, what, module, dummies, in_from)?;
            }
            ElementSet::Element(element) => match element {
                // A range of characters of a permitted alphabet.
                Element::Value(Value::Range(lower, upper)) if in_from => {
                    for bound in [lower, upper] {
                        let bound = match bound.as_ref() {
                            Value::Excluded(inner) => inner.as_ref(),
                            other => other,
                        };

                        if !matches!(bound, Value::Min | Value::Max) {
                            value_of(bound)?;
                        }
                    }
                }
                Element::Value(Value::Range(..)) => refused(Form::Range)?,
                // The integers of an INTEGER are checked as its
                // constraints are worked out.
                Element::Value(_) if matches!(parent.kind, Kind::Integer(_)) => {}
                Element::Value(value) => value_of(value)?,
                Element::Size(_) => refused(Form::Size)?,
                Element::PermittedAlphabet(constraint) => {
                    refused(Form::From)?;

                    if let Constraint::ElementSetSpecs {
                        root, additions, ..
                    } = constraint.as_ref()
                        && matches!(parent.kind, Kind::Text(_))
                    {
                        for set in std::iter::once(root).chain(additions) {
                            self.check_set(set, parent, what, module, dummies, true)?;
                        }
                    }
                }
                Element::Pattern(_) => refused(Form::Pattern)?,
                Element::InnerType(_) => refused(Form::WithComponent)?,
                Element::InnerTypes { .. } => refused(Form::WithComponents)?,
                Element::ContainedSubtype { .. } => {}
            },
        }

        Ok(())
    }
}
