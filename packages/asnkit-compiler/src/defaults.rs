// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The defaults of members as a compiled specification holds them: each
//! the value itself, in the form the same value written in place has
//! (`docs/file_formats.md`, Defaults), and not a name for a runtime to
//! take as its text. A reference to a value is followed to its end,
//! through imports, at every depth in braces; an object identifier is
//! its numbers, with the names X.660 gives arcs, the numbers of
//! `name(number)` and the arcs of a value of an OBJECT IDENTIFIER that
//! comes first (X.680 32.3, 32.7, 32.8); a named bit and a named number
//! are what they name. What the compiler can not resolve so is written
//! as an `UnsupportedValue`, which the runtimes take as a default of a
//! value they do not know: the member may be left out, and is then not in
//! the value decoded.

use super::{CHARACTER_STRING, Compiler, Section, bit_string_default};
use super::{is_restricted_string_type, octet_string_default};
use crate::ast::*;
use num_bigint::BigInt;

/// How deep references to values, and values in braces, are followed in
/// one another in a default, as the check of values does (`values.rs`).
const DEPTH: usize = 256;

/// How many parts of values the defaults of a specification are written
/// with at most, in all: a value in braces that names another twice,
/// which names another twice, is written in a size that doubles with each.
pub(crate) const PARTS: usize = 1 << 21;

/// Why a default is not written as a value.
pub(crate) enum Unwritten {
    /// It is not read, for the reason told.
    NotRead(String),
    /// It meets a limit, which is told.
    Limit(String),
}

/// What a default is resolved with: how many parts may still be written
/// in all, and the members of which the defaults are being written, at
/// any depth.
pub(crate) struct Budget {
    pub(crate) parts: usize,
    pub(crate) filling: Vec<Filling>,
    /// What is held with less precision than it is written with, told of
    /// each default as a `LimitReached` once it is written.
    pub(crate) imprecise: Vec<String>,
}

/// A member of which the default is being written: the module it is
/// written in, its name and its place.
pub(crate) type Filling = (usize, String, Option<Location>);

impl Budget {
    pub(crate) fn new(parts: usize) -> Budget {
        Budget {
            parts,
            filling: Vec::new(),
            imprecise: Vec::new(),
        }
    }
}

type Written = Result<Value, Unwritten>;

fn not_read<T>(why: impl Into<String>) -> Result<T, Unwritten> {
    Err(Unwritten::NotRead(why.into()))
}

impl Compiler {
    /// The default `value` of a member of `type_`, of which names are
    /// found in `type_module`, written in `module`.
    pub(crate) fn written_default(
        &self,
        value: &Value,
        type_: &Type,
        type_module: usize,
        module: usize,
        budget: &mut Budget,
    ) -> Written {
        self.write_value(value, type_, type_module, module, budget, 0)
    }

    fn spend(&self, budget: &mut Budget) -> Result<(), Unwritten> {
        match budget.parts.checked_sub(1) {
            Some(left) => {
                budget.parts = left;
                Ok(())
            }
            None => Err(Unwritten::Limit(format!(
                "the defaults of the specification are written with more than {PARTS} parts of \
                 values, a limit of the compiler"
            ))),
        }
    }

    /// The value of a value assignment that `name` names from `module`,
    /// followed to its end, and the module it is in: as the parser read
    /// it, or an object identifier as it is written, of which the syntax
    /// tree may have only the text.
    fn named_value(&self, name: &str, module: usize) -> Result<(Value, usize), Unwritten> {
        self.named_typed_value(name, module)
            .map(|(value, _, m)| (value, m))
    }

    /// `named_value()`, with the type of the value assignment as it is
    /// written, if it is not parameterized, by which the names in the value
    /// are read, as the named numbers of `vsix T ::= six`.
    fn named_typed_value(
        &self,
        name: &str,
        module: usize,
    ) -> Result<(Value, Option<Type>, usize), Unwritten> {
        let found = self.lookup(Section::Values, name, module).map_err(|_| {
            let from = self.modules[module]
                .imports
                .iter()
                .find(|import| import.symbols.iter().any(|symbol| symbol == name));

            Unwritten::NotRead(match from {
                Some(import) => format!(
                    "'{name}' is imported from module '{}', which is not given",
                    import.module
                ),
                None => format!("'{name}' names no value that is given"),
            })
        })?;
        // One at a time, each read by its own type: the end `value_end()`
        // finds takes the item of an enumeration for a reference to a
        // value of that name.
        let (m, v) = found;
        let assignment = &self.modules[m].values[v];
        let value =
            crate::values::written_value(&assignment.value, assignment.source.written.as_deref());

        let type_ = match assignment.source.parameterized {
            true => None,
            false => assignment.source.type_.as_deref().cloned(),
        };

        Ok((value.into_owned(), type_, m))
    }

    fn write_value(
        &self,
        value: &Value,
        type_: &Type,
        type_module: usize,
        module: usize,
        budget: &mut Budget,
        depth: usize,
    ) -> Written {
        if depth > DEPTH {
            return Err(Unwritten::Limit(format!(
                "it has values in values more than {DEPTH} levels deep, a limit of the compiler"
            )));
        }

        self.spend(budget)?;

        let (mut resolved, type_module) = self.resolve_type_and_module(type_, type_module);

        // A built-in type by its name, as the type of a value assignment
        // may be, as `r REAL ::= 1.5` has it.
        if let Body::Referenced(name) = &resolved.body
            && let Some(body) = builtin_body(name)
        {
            resolved.body = body;
        }

        let deeper = |this: &Self, value: &Value, type_: &Type, module, budget: &mut Budget| {
            this.write_value(value, type_, type_module, module, budget, depth + 1)
        };

        // A value by reference, but an item of an enumeration and a named
        // number, is the value it names (X.680 20.4, 19.6).
        if let Value::Identifier(name) = value {
            let is_own = match &resolved.body {
                Body::Enumerated(items) => items
                    .iter()
                    .any(|item| matches!(item, EnumItem::Number(n) if &n.name == name)),
                _ => false,
            };

            if is_own {
                return Ok(value.clone());
            }

            if let Body::Integer(Some(numbers)) = &resolved.body
                && let Some(number) = numbers.iter().find(|number| &number.name == name)
            {
                return deeper(self, &number.number, type_, type_module, budget);
            }

            if !self.is_followed(&resolved) {
                return not_read(format!(
                    "it names '{name}', and its type is not one the compiler follows"
                ));
            }

            // Read by its own type, of which it is a value as the checks of
            // values tell, and written as a value of this one.
            let (found, own, m) = self.named_typed_value(name, module)?;

            return match own {
                Some(own) => self.write_value(&found, &own, m, m, budget, depth + 1),
                None => deeper(self, &found, type_, m, budget),
            };
        }

        match &resolved.body {
            // A value of an open type, `T : v` (X.681 14.6), which the
            // parser reads as a value of a CHOICE of an alternative named
            // as a type: the value of `T`, which a runtime encodes to have
            // the value of the open type, the bytes of that encoding.
            Body::Builtin(name) if name == "OpenType" => match value {
                Value::NamedValue(written, inner) if is_type_name(written) => {
                    let (type_, m) = self.type_of_open_value(written, module)?;
                    let inner = self.write_value(inner, &type_, m, module, budget, depth + 1)?;

                    Ok(Value::TypedValue(Box::new((written.clone(), type_, inner))))
                }
                // One written already, met again in a default it is in.
                Value::TypedValue(_) => Ok(value.clone()),
                _ => not_read(
                    "it is a value of an open type that is not given with its type, as T : v",
                ),
            },
            // The runtimes hold the value of an ANY as the bytes of its
            // encoding, which no value notation tells.
            Body::Builtin(name) if name == "ANY" => not_read(
                "it is a value of ANY, which the runtimes hold as the bytes of an encoding",
            ),
            Body::AnyDefinedBy(..) => not_read(
                "it is a value of ANY DEFINED BY, which the runtimes hold as the bytes of an encoding",
            ),
            Body::Builtin(name) if name == "OBJECT IDENTIFIER" || name == "RELATIVE-OID" => {
                // Two components, a name and a number or a value, are read
                // as a value of a SEQUENCE of one member, as the checks of
                // values read it.
                let pair;
                let components = match value {
                    Value::List(components) => components,
                    Value::SequenceValue(members) if members.len() == 1 => {
                        let (name, component) = &members[0];

                        pair = [Value::Identifier(name.clone()), component.clone()];
                        &pair[..]
                    }
                    Value::SequenceValue(_) | Value::NamedValue(..) => {
                        return not_read("it is not an object identifier the compiler reads");
                    }
                    _ => return as_it_is(value),
                };

                let arcs = self.arcs(
                    components,
                    module,
                    name == "RELATIVE-OID",
                    budget,
                    depth + 1,
                )?;

                Ok(Value::List(arcs))
            }
            // A bstring or an hstring, and not `CONTAINING v`, of which the
            // value is an encoding (X.680 22.9, 23.3).
            Body::Builtin(name) if name == "OCTET STRING" => match octet_string_default(value) {
                Some(octets) => Ok(octets),
                None => not_read(
                    "it is a value of OCTET STRING the compiler does not read, as CONTAINING v",
                ),
            },
            Body::BitString(named_bits) => {
                match bit_string_default(value, named_bits.as_deref().unwrap_or(&[])) {
                    Some(bits) => Ok(bits),
                    None => not_read(
                        "it is a value of BIT STRING the compiler does not read, as CONTAINING v",
                    ),
                }
            }
            Body::Builtin(name) if name == "CHARACTER STRING" => {
                deeper(self, value, &CHARACTER_STRING, type_module, budget)
            }
            Body::Builtin(name) if is_restricted_string_type(name) => match value {
                Value::List(items) => {
                    let text = self.characters(items, type_, type_module, module, budget, depth)?;

                    Ok(Value::Str(text))
                }
                _ => as_it_is(value),
            },
            Body::Builtin(name) if is_time_type(name) => as_it_is(value),
            Body::Builtin(name) if name == "REAL" => match value {
                Value::SequenceValue(components) => {
                    self.real_of_components(components, module, budget, depth)
                }
                // `-0` is minus zero, of a REAL (X.680 21.6 NOTE, 21.8).
                Value::Number(number) if number.to_string() == "-0" => {
                    Ok(Value::Number(serde_json::Number::from_f64(-0.0).unwrap()))
                }
                _ => as_it_is(value),
            },
            Body::Builtin(name) if matches!(name.as_str(), "BOOLEAN" | "NULL") => as_it_is(value),
            Body::Integer(_) | Body::Enumerated(_) => as_it_is(value),
            Body::Sequence(items) | Body::Set(items) => {
                // `{}` is a value of a SEQUENCE or a SET of which every
                // member is left out (X.680 25.19, 27.8).
                let none = Vec::new();
                let members = match value {
                    Value::SequenceValue(members) => members,
                    Value::List(items) if items.is_empty() => &none,
                    _ => return as_it_is(value),
                };
                let mut written = Vec::with_capacity(members.len());

                for (name, inner) in members {
                    let Some(member) = member_named(items, name) else {
                        return not_read(format!(
                            "it has '{name}', which is not a member of its type"
                        ));
                    };
                    let member_module = member.source.module.unwrap_or(type_module);

                    written.push((
                        name.clone(),
                        self.write_value(
                            inner,
                            &member.type_,
                            member_module,
                            module,
                            budget,
                            depth + 1,
                        )?,
                    ));
                }

                // A member left out of the value that has a default is that
                // default (X.680 25.12): the value is written with it, so
                // that it is the whole abstract value, which every runtime
                // decodes a member left out to and compares a value with.
                // Those written stay in the order they are written in, and
                // the members filled in follow in the order of the type.
                let mut whole = written;

                for member in members_in_order(items) {
                    if whole.iter().any(|(name, _)| *name == member.name) {
                        continue;
                    }

                    let Some(default) = member.default.as_ref() else {
                        continue;
                    };
                    let member_module = member.source.module.unwrap_or(type_module);
                    let filling = (member_module, member.name.clone(), member.location);

                    // A default in itself, as `s S DEFAULT { a 1 }` in `S`,
                    // is left out where it is met again, which is that
                    // default again: it is so of the finite size written. A
                    // member of no place is not told from another so, and
                    // meets the limit of depth instead.
                    if member.location.is_some() && budget.filling.contains(&filling) {
                        continue;
                    }

                    let default =
                        crate::values::written_value(default, member.source.written.as_deref());

                    if matches!(*default, Value::UnsupportedValue) {
                        return not_read(format!(
                            "its member '{}' is left out, of a default the compiler does not \
                             read",
                            member.name
                        ));
                    }

                    budget.filling.push(filling);

                    let written = self.write_value(
                        &default,
                        &member.type_,
                        member_module,
                        member_module,
                        budget,
                        depth + 1,
                    );

                    budget.filling.pop();
                    whole.push((member.name.clone(), written?));
                }

                Ok(Value::SequenceValue(whole))
            }
            Body::Choice(items) => {
                let Value::NamedValue(name, inner) = value else {
                    return as_it_is(value);
                };
                let Some(member) = member_named(items, name) else {
                    return not_read(format!(
                        "it has '{name}', which is not an alternative of its type"
                    ));
                };
                let member_module = member.source.module.unwrap_or(type_module);

                Ok(Value::NamedValue(
                    name.clone(),
                    Box::new(self.write_value(
                        inner,
                        &member.type_,
                        member_module,
                        module,
                        budget,
                        depth + 1,
                    )?),
                ))
            }
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
                // Of elements given with their names, the values (X.680
                // 26.3, 28.3).
                let items: Vec<&Value> = match value {
                    Value::List(items) => items.iter().collect(),
                    Value::SequenceValue(items) => items.iter().map(|(_, item)| item).collect(),
                    _ => return as_it_is(value),
                };
                let mut written = Vec::with_capacity(items.len());

                for item in items {
                    written.push(deeper(self, item, element, module, budget)?);
                }

                Ok(Value::List(written))
            }
            // What is not followed, as an open type, is written as it is,
            // but a name in it, which may be a reference to a value.
            _ => as_it_is(value),
        }
    }

    /// The type `T` of a value of an open type, `T : v`, written in
    /// `module`, as a runtime finds it, and the module its name is found
    /// in: a type assignment, with the name of its module, or a built-in
    /// type of no constraint.
    fn type_of_open_value(&self, name: &str, module: usize) -> Result<(Type, usize), Unwritten> {
        if let Some(body) = builtin_body(name) {
            return Ok((Type::new(body), module));
        }

        let Ok((m, t)) = self.lookup_type(name, module) else {
            return not_read(format!(
                "it has a value of an open type of the type '{name}', which the compiler does \
                 not find"
            ));
        };
        let assignment = &self.modules[m].types[t];

        if assignment.type_.common.parameters.is_some() {
            return not_read(format!(
                "it has a value of an open type of the type '{name}', which is parameterized"
            ));
        }

        let mut type_ = Type::new(Body::Referenced(assignment.name.clone()));

        type_.common.module_name = Some(self.modules[m].name.clone());

        Ok((type_, m))
    }

    /// A REAL of a mantissa M, a base B and an exponent E, `{ mantissa M,
    /// base B, exponent E }`, which is M x B^E (X.680 21.3, 21.6), as the
    /// double of IEEE 754 nearest it, ties to even, as a REAL written as a
    /// real number is held: one beyond what a double holds meets a limit,
    /// and one that has fewer digits as a double than it is written with is
    /// told. The checks of values have found the components to be integers
    /// and the base 2 or 10.
    fn real_of_components(
        &self,
        components: &[(String, Value)],
        module: usize,
        budget: &mut Budget,
        depth: usize,
    ) -> Written {
        let component = |name: &str| -> Result<BigInt, Unwritten> {
            let value = components
                .iter()
                .find(|(given, _)| given == name)
                .map(|(_, value)| value);
            let number = match value {
                Some(Value::Identifier(reference)) => self.arc_number(reference, module, depth)?,
                Some(number) => number.clone(),
                None => return not_read(format!("it is a REAL in braces with no {name}")),
            };

            match &number {
                Value::Number(number) => number
                    .to_string()
                    .parse::<BigInt>()
                    .or_else(|_| not_read(format!("its {name} is not an integer"))),
                _ => not_read(format!("its {name} is not an integer the compiler reads")),
            }
        };
        let mantissa = component("mantissa")?;
        let base = component("base")?;
        let exponent = component("exponent")?;

        self.spend(budget)?;

        let negative = mantissa < BigInt::from(0);
        let magnitude = if negative { -mantissa } else { mantissa };
        let beyond = |why: &str| {
            Err(Unwritten::Limit(format!(
                "it is a REAL of {why}, as which asnkit holds a REAL, a limit of asnkit"
            )))
        };

        if magnitude == BigInt::from(0) {
            return Ok(Value::Number(serde_json::Number::from_f64(0.0).unwrap()));
        }

        // As decimal digits and a power of ten, exactly.
        let written = if base == BigInt::from(10) {
            format!("{magnitude}e{exponent}")
        } else {
            let bits = magnitude.bits();
            // Past these, a double is infinite or zero whatever the digits.
            if exponent > BigInt::from(1100) {
                return beyond("no finite double of IEEE 754");
            }

            if exponent < -BigInt::from(1200u64 + bits) {
                return beyond("a double of IEEE 754 nearest it that is zero, and it is not");
            }

            let exponent: i64 = exponent.to_string().parse().unwrap();

            if exponent >= 0 {
                format!("{}", magnitude << exponent as usize)
            } else {
                let power = (-exponent) as u32;

                format!("{}e-{power}", magnitude * BigInt::from(5).pow(power))
            }
        };
        let double = match crate::source::double_of(&written) {
            Ok(double) => double,
            Err(crate::source::RealLimit::Infinite) => {
                return beyond("no finite double of IEEE 754");
            }
            Err(crate::source::RealLimit::Zero) => {
                return beyond("a double of IEEE 754 nearest it that is zero, and it is not");
            }
        };

        if crate::source::is_imprecise(&written, double) {
            budget.imprecise.push(format!("{double:e}"));
        }

        let double = if negative { -double } else { double };

        Ok(Value::Number(serde_json::Number::from_f64(double).unwrap()))
    }

    /// The text of a restricted character string given in braces (X.680
    /// 41.8): a quadruple of a group, a plane, a row and a cell, a tuple
    /// of a column and a row (41.12, 41.14), or a list of strings, of
    /// those and of values of the type by reference (41.11), which the
    /// checks of values have found to be such.
    fn characters(
        &self,
        items: &[Value],
        type_: &Type,
        type_module: usize,
        module: usize,
        budget: &mut Budget,
        depth: usize,
    ) -> Result<String, Unwritten> {
        fn character(items: &[Value]) -> Option<char> {
            let numbers: Vec<u32> = items
                .iter()
                .map(|item| match item {
                    Value::Number(number) => number.as_u64().and_then(|n| u32::try_from(n).ok()),
                    _ => None,
                })
                .collect::<Option<_>>()?;
            let code = match numbers.as_slice() {
                [group, plane, row, cell]
                    if *group < 128 && [plane, row, cell].iter().all(|n| **n < 256) =>
                {
                    (group << 24) | (plane << 16) | (row << 8) | cell
                }
                [column, row] if *column < 8 && *row < 16 => column * 16 + row,
                _ => return None,
            };

            char::from_u32(code)
        }

        let unread = || not_read("it is a character string in braces the compiler does not read");

        if items.iter().all(|item| matches!(item, Value::Number(_))) {
            return match character(items) {
                Some(c) => Ok(c.to_string()),
                None => unread(),
            };
        }

        let mut text = String::new();

        for item in items {
            self.spend(budget)?;

            match item {
                Value::Str(part) => text.push_str(part),
                Value::List(inner) => match character(inner) {
                    Some(c) => text.push(c),
                    None => return unread(),
                },
                Value::Identifier(_) => {
                    match self.write_value(item, type_, type_module, module, budget, depth + 1)? {
                        Value::Str(part) => text.push_str(&part),
                        _ => return unread(),
                    }
                }
                _ => return unread(),
            }
        }

        Ok(text)
    }

    /// Whether the compiler follows a type the resolver ends in, to tell
    /// what a name in a value of it is.
    fn is_followed(&self, type_: &Type) -> bool {
        match &type_.body {
            Body::Builtin(name) => {
                matches!(
                    name.as_str(),
                    "BOOLEAN"
                        | "NULL"
                        | "REAL"
                        | "OCTET STRING"
                        | "OBJECT IDENTIFIER"
                        | "RELATIVE-OID"
                        | "CHARACTER STRING"
                ) || is_restricted_string_type(name)
                    || is_time_type(name)
            }
            Body::Referenced(_) | Body::AnyDefinedBy(..) => false,
            _ => true,
        }
    }

    /// The numbers of the arcs of an object identifier, or a relative one,
    /// of its components as written (X.680 32.3, 33.3).
    fn arcs(
        &self,
        components: &[Value],
        module: usize,
        relative: bool,
        budget: &mut Budget,
        depth: usize,
    ) -> Result<Vec<Value>, Unwritten> {
        if depth > DEPTH {
            return Err(Unwritten::Limit(format!(
                "it has values in values more than {DEPTH} levels deep, a limit of the compiler"
            )));
        }

        let mut arcs: Vec<Value> = Vec::with_capacity(components.len());
        // The arcs from the root as numbers, while they are known, to find
        // a name X.660 gives one beneath them.
        let mut path: Option<Vec<BigInt>> = (!relative).then(Vec::new);

        for (at, component) in components.iter().enumerate() {
            self.spend(budget)?;

            let arc = match component {
                Value::Number(_) => component.clone(),
                // The number of `name(number)`, of which the name is not
                // looked at (X.680 32.3).
                Value::NamedValue(_, number) => match number.as_ref() {
                    Value::Number(_) => number.as_ref().clone(),
                    Value::Identifier(name) => self.arc_number(name, module, depth)?,
                    _ => return not_read("it has an arc the compiler does not read"),
                },
                // A name X.660 gives an arc, before a value of that name
                // (X.680 32.7, 32.8).
                Value::Identifier(name)
                    if let Some(known) = path.as_deref()
                        && let Some(arc) = crate::values::x660_arc(known, name) =>
                {
                    Value::int(i64::from(arc))
                }
                // The arcs of a value of an OBJECT IDENTIFIER first, or of a
                // RELATIVE-OID anywhere in one (X.680 32.3, 33.3).
                Value::Identifier(name) => {
                    let (found, m) = self.plain_value(name, module, depth)?;

                    match found {
                        Value::Number(_) => found,
                        Value::List(inner) if at == 0 || relative => {
                            let inner = self.arcs(&inner, m, relative, budget, depth + 1)?;

                            path = match (&path, at) {
                                (Some(_), 0) => numbers_of(&inner),
                                _ => None,
                            };
                            arcs.extend(inner);
                            continue;
                        }
                        _ => {
                            return not_read(format!(
                                "it has '{name}', which is not a number nor arcs the compiler reads"
                            ));
                        }
                    }
                }
                _ => return not_read("it has an arc the compiler does not read"),
            };

            path = match (path, &arc) {
                (Some(mut known), Value::Number(number)) => match number.as_u64() {
                    Some(number) => {
                        known.push(BigInt::from(number));
                        Some(known)
                    }
                    None => None,
                },
                _ => None,
            };
            arcs.push(arc);
        }

        Ok(arcs)
    }

    /// The value `name` names, past the values that name another, each
    /// one of an OBJECT IDENTIFIER, a RELATIVE-OID or an INTEGER, of which a
    /// name is no item of an enumeration.
    fn plain_value(
        &self,
        name: &str,
        module: usize,
        depth: usize,
    ) -> Result<(Value, usize), Unwritten> {
        let mut current = self.named_value(name, module)?;

        for _ in depth..DEPTH {
            let (Value::Identifier(next), m) = &current else {
                return Ok(current);
            };

            current = self.named_value(next, *m)?;
        }

        Err(Unwritten::Limit(format!(
            "it has values in values more than {DEPTH} levels deep, a limit of the compiler"
        )))
    }

    /// The number of an arc given by a reference to an INTEGER.
    fn arc_number(&self, name: &str, module: usize, depth: usize) -> Result<Value, Unwritten> {
        match self.plain_value(name, module, depth)? {
            (number @ Value::Number(_), _) => Ok(number),
            _ => not_read(format!("'{name}' is not a number the compiler reads")),
        }
    }
}

/// The numbers of arcs, if each is a number of 64 bits at most.
fn numbers_of(arcs: &[Value]) -> Option<Vec<BigInt>> {
    arcs.iter()
        .map(|arc| match arc {
            Value::Number(number) => number.as_u64().map(BigInt::from),
            _ => None,
        })
        .collect()
}

/// The members of a SEQUENCE or a SET in their order, with those of its
/// extension additions.
fn members_in_order(items: &[MemberItem]) -> Vec<&Member> {
    let mut members = Vec::with_capacity(items.len());

    for item in items {
        match item {
            MemberItem::Member(member) => members.push(member),
            MemberItem::Group(group) => members.extend(members_in_order(group)),
            _ => {}
        }
    }

    members
}

/// The member of a SEQUENCE, a SET or a CHOICE of that name, in its
/// extension additions too.
fn member_named<'t>(items: &'t [MemberItem], name: &str) -> Option<&'t Member> {
    items.iter().find_map(|item| match item {
        MemberItem::Member(member) if member.name == name => Some(member),
        MemberItem::Group(group) => member_named(group, name),
        _ => None,
    })
}

/// Whether a name before a colon is that of a type, which begins with an
/// upper-case letter, and not that of an alternative (X.680 12.2, 12.3).
fn is_type_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
}

/// The body of a built-in type of that name, of no constraint, which a
/// value of an open type may be of.
fn builtin_body(name: &str) -> Option<Body> {
    match name {
        "INTEGER" => Some(Body::Integer(None)),
        "BIT STRING" => Some(Body::BitString(None)),
        "BOOLEAN" | "NULL" | "REAL" | "OCTET STRING" | "OBJECT IDENTIFIER" | "RELATIVE-OID" => {
            Some(Body::Builtin(name.to_string()))
        }
        _ if is_restricted_string_type(name) || is_time_type(name) => {
            Some(Body::Builtin(name.to_string()))
        }
        _ => None,
    }
}

fn is_time_type(name: &str) -> bool {
    matches!(
        name,
        "UTCTime"
            | "GeneralizedTime"
            | "DATE"
            | "TIME-OF-DAY"
            | "DATE-TIME"
            | "DURATION"
            | "TIME"
            | "ObjectDescriptor"
    )
}

/// A value of a form the compiler does not look into, as it is, if it has
/// no name in it, which may be a reference to a value.
fn as_it_is(value: &Value) -> Written {
    if has_open_value(value) {
        return not_read(
            "it has a value of an open type, as T : v, which the runtimes do not take in a default",
        );
    }

    match has_names(value) {
        true => not_read("it has a name in it of which the compiler can not tell the value"),
        false => Ok(value.clone()),
    }
}

/// Whether a value has a value of an open type in it, its type and its
/// value, which the parser reads as a value of a CHOICE of an alternative
/// named as a type (X.681 14.6).
fn has_open_value(value: &Value) -> bool {
    match value {
        Value::NamedValue(name, inner) => {
            name.starts_with(|c: char| c.is_ascii_uppercase()) || has_open_value(inner)
        }
        Value::List(items) => items.iter().any(has_open_value),
        Value::SequenceValue(members) => members.iter().any(|(_, inner)| has_open_value(inner)),
        _ => false,
    }
}

/// Whether a value has a name in it, which may be a reference to a value.
fn has_names(value: &Value) -> bool {
    match value {
        Value::Identifier(_) => true,
        Value::List(items) => items.iter().any(has_names),
        Value::NamedValue(_, inner) => has_names(inner),
        Value::SequenceValue(members) => members.iter().any(|(_, inner)| has_names(inner)),
        _ => false,
    }
}
