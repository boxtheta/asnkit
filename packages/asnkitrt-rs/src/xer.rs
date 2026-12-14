// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

//! XML Encoding Rules (XER), X.693.
//!
//! A value is an element named after its type or its member. A SEQUENCE
//! and a SET have an element for each member, those of a SEQUENCE in the
//! order they are defined in, a CHOICE one for the
//! alternative, a SEQUENCE OF and a SET OF one for each item, named
//! after the type of the items. A BOOLEAN is `<true />` or `<false />`
//! and an ENUMERATED the element of its value, in an element. What is
//! written is the text of `ElementTree.tostring` of the runtime for
//! Python, in ASCII.

use alloc::borrow::Cow;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::decimal;
use crate::time::{self, iso};
use crate::types::{Kind, MemberInfo, Members, Missing, TypeId, Types};
use crate::value::Value;
use crate::xml::{self, Element};
use crate::{Error, Result};

const MAX_DEPTH: usize = 128;

fn encode_error<T>(what: &'static str) -> Result<T> {
    Err(Error::encode(what))
}

/// An error of the element at the offset `at`.
fn decode_error<T>(what: &'static str, at: usize) -> Result<T> {
    Err(Error::decode(what, at))
}

/// The name a type is given at the top, that of its definition.
fn name_of(types: &Types, id: TypeId) -> &str {
    types
        .modules
        .iter()
        .flat_map(|(_, assignments)| assignments)
        .find(|(_, candidate)| *candidate == id)
        .map_or("", |(name, _)| name)
}

/// Encodes `value` as the type `id`.
pub fn encode(types: &Types, id: TypeId, value: &Value) -> Result<Vec<u8>> {
    let element = Coder { types }.encode(id, name_of(types, id), value, 0)?;
    let mut out = String::new();

    xml::write(&element, &mut out);

    Ok(out.into_bytes())
}

/// Encodes `value` as the type `id`, with `indent` spaces for each
/// level.
pub fn encode_indented(types: &Types, id: TypeId, value: &Value, indent: usize) -> Result<Vec<u8>> {
    let element = Coder { types }.encode(id, name_of(types, id), value, 0)?;
    let mut out = String::new();

    xml::write_indented(&element, &mut out, indent);

    Ok(out.into_bytes())
}

/// Decodes `data` as the type `id`.
///
/// What is not of the type is an error: an element a SEQUENCE or a SET
/// does not have, but one of an addition of a later version if it has an
/// extension marker (X.693 8.6), or one it has out of order or twice, an
/// alternative of a CHOICE after the first, text where there are
/// elements, an element where there is text, a REAL that is not a
/// `realnumber` or that a float of 64 bits does not hold, and what XML
/// has and BASIC-XER does not. Told to be lenient, a decoder leaves out
/// the elements a SEQUENCE or a SET does not have, and attributes,
/// namespaces, comments, processing instructions and CDATA sections,
/// and reads what XER was written as before: a REAL as `0.0E0`, and an
/// item of a SEQUENCE OF NULL with an identifier named after it.
///
/// The offset of an error is in bytes: what the XML has that XML or XER
/// does not, where it begins, as `xml::parse()` tells; the `<` of the
/// start tag of an element that is not one of the type, is given twice or
/// out of order; that of the element a member is not found in; and else
/// that of the element of the value that is wrong.
pub fn decode<'a>(types: &'a Types, id: TypeId, data: &[u8]) -> Result<Value<'a>> {
    let text = core::str::from_utf8(data)
        .map_err(|error| Error::decode("Expected UTF-8.", error.valid_up_to()))?;
    let root = xml::parse(text, types.lenient)?;

    // The document element is named after the type (X.693 8.3.1).
    if root.name != name_of(types, id).replace(' ', "_") {
        return decode_error("The document element is not named as the type is.", root.at);
    }

    Coder { types }.decode(id, &root, 0)
}

const TOO_LARGE_FOR_REAL: &str = "The number is too large for a REAL, a float of 64 bits here.";

const TOO_CLOSE_TO_ZERO_FOR_REAL: &str =
    "The number is not 0 and too close to 0 for a REAL, a float of 64 bits here.";

/// That `element` has no text but white-space, before, between and after
/// its elements, as a value of elements has (X.680 16.2, X.693 8.3.4).
fn only_elements(element: &Element) -> Result<()> {
    if is_blank(&element.text) && element.children.iter().all(|child| is_blank(&child.tail)) {
        Ok(())
    } else {
        decode_error("Expected elements, not text.", element.at)
    }
}

/// Whether `element` is empty, as an element of a value that is its name.
fn is_empty(element: &Element) -> bool {
    element.text.is_none() && element.children.is_empty()
}

/// Whether `text` is an `XMLSignedNumber` (X.693 8.3.6): a `number`,
/// with no zero before its first digit (X.680 12.8), after a `-` or not,
/// but `-0` (X.680 19.9, 19.13).
fn is_xml_integer(text: &str) -> bool {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text),
    };

    !digits.is_empty()
        && digits.bytes().all(|c| c.is_ascii_digit())
        && (digits.len() == 1 || !digits.starts_with('0'))
        && !(negative && digits == "0")
}

/// The REAL of an XER real number, which has to be one a float holds: a
/// number too large is not infinite, and one not 0 is not 0. A `-` before
/// the number is that of minus zero too (X.680 21.8).
fn xml_real(text: &str, lenient: bool, at: usize) -> Result<f64> {
    let Some(value) = text
        .parse::<f64>()
        .ok()
        .filter(|_| decimal::is_xml_real(text, lenient))
    else {
        return decode_error("Expected a real.", at);
    };
    let mantissa = text.split(['e', 'E']).next().unwrap_or("");

    if value.is_infinite() {
        decode_error(TOO_LARGE_FOR_REAL, at)
    } else if value == 0.0 && mantissa.bytes().any(|c| matches!(c, b'1'..=b'9')) {
        decode_error(TOO_CLOSE_TO_ZERO_FOR_REAL, at)
    } else {
        Ok(value)
    }
}

struct Coder<'a> {
    types: &'a Types,
}

fn names<'a>(
    root: &'a [(String, i64)],
    additions: &'a Option<Vec<(String, i64)>>,
) -> impl Iterator<Item = &'a (String, i64)> {
    root.iter().chain(additions.iter().flatten())
}

/// Whether `c` is white-space in XML.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

/// Whether `text` is nothing but white-space.
fn is_blank(text: &Option<String>) -> bool {
    text.as_deref().unwrap_or("").chars().all(is_space)
}

/// A BOOLEAN, `<true/>` or `<false/>` (X.680 18.3): an empty element
/// and nothing else, but space, in the element at `at`.
fn boolean(element: &Element, at: usize) -> Result<bool> {
    match &*element.name {
        "true" | "false" if is_empty(element) => Ok(element.name == "true"),
        _ => decode_error("Expected <true/> or <false/>.", at),
    }
}

fn time_error<T>(at: usize, result: Result<T>) -> Result<T> {
    result.map_err(|_| Error::decode("Expected a date or a time.", at))
}

impl<'a> Coder<'a> {
    /// The name of the value of an ENUMERATED.
    fn enumeration_name<'v>(
        &self,
        root: &'v [(String, i64)],
        additions: &'v Option<Vec<(String, i64)>>,
        value: &'v Value,
    ) -> Result<&'v str> {
        let found = match value {
            Value::Text(name) if !self.types.numeric_enums => names(root, additions)
                .find(|(candidate, _)| candidate == name)
                .map(|(name, _)| name.as_str()),
            Value::Integer(number) if self.types.numeric_enums => names(root, additions)
                .find(|(_, candidate)| i128::from(*candidate) == *number)
                .map(|(name, _)| name.as_str()),
            _ => None,
        };

        found.ok_or_else(|| Error::encode("Expected an enumeration value."))
    }

    fn integer_text(&self, value: &Value) -> Result<String> {
        match value {
            Value::Integer(number) => Ok(format!("{number}")),
            Value::BigInteger(bytes) => decimal::twos_complement_to_decimal(bytes)
                .ok_or_else(|| Error::encode("The integer has too many digits.")),
            _ => encode_error("Expected an integer."),
        }
    }

    /// The name of the elements of the items of the SEQUENCE OF or SET OF
    /// `id`, of type `item`: the identifier they are given, or the name
    /// of their type, which a NULL always has, as its value is empty
    /// (X.680 26.4, 26.9, 26.10, Table 5).
    fn item_name(&self, id: TypeId, item: TypeId) -> &'a str {
        let node = self.types.node(self.types.node(id).concrete);

        match self.types.kind(item) {
            Kind::Null => node.item_type_name.as_deref(),
            _ => node.element_name.as_deref(),
        }
        .unwrap_or("")
    }

    /// The name XER wrote the items of `id` with before: the identifier
    /// they are given, for a NULL too.
    fn old_item_name(&self, id: TypeId) -> &'a str {
        self.types
            .node(self.types.node(id).concrete)
            .element_name
            .as_deref()
            .unwrap_or("")
    }

    /// The element of a value that is an item of a SEQUENCE OF or a
    /// SET OF: a BOOLEAN, an ENUMERATED and a CHOICE are not in an element
    /// of their own then.
    fn encode_of(
        &self,
        id: TypeId,
        name: &str,
        value: &Value,
        depth: usize,
    ) -> Result<Element<'static>> {
        match self.types.kind(id) {
            Kind::Boolean => match value {
                Value::Boolean(value) => Ok(Element::new(if *value { "true" } else { "false" })),
                _ => encode_error("Expected data of type bool."),
            },
            Kind::Enumerated { root, additions } => {
                Ok(Element::new(self.enumeration_name(root, additions, value)?))
            }
            Kind::Choice(members) => {
                let (member, inner) = self.alternative(members, value)?;

                self.encode(member.ty, &member.name, inner, depth + 1)
                    .map_err(|error| error.in_member(&member.name))
            }
            _ => self.encode(id, name, value, depth),
        }
    }

    fn alternative<'m, 'v, 'w>(
        &self,
        members: &'m Members,
        value: &'v Value<'w>,
    ) -> Result<(&'m MemberInfo, &'v Value<'w>)> {
        let Value::Choice(name, inner) = value else {
            return encode_error("Expected data of type tuple(str, object).");
        };

        match members.all().find(|member| &member.name == name) {
            Some(member) => Ok((member, inner)),
            None => encode_error("Expected a name of an alternative of the CHOICE."),
        }
    }

    fn encode(
        &self,
        id: TypeId,
        name: &str,
        value: &Value,
        depth: usize,
    ) -> Result<Element<'static>> {
        if depth > MAX_DEPTH {
            return encode_error("The value is nested too deeply.");
        }

        let kind = self.types.kind(id);
        let mut element = Element::new(name);

        match kind {
            Kind::Ref(_) => return encode_error("The type has no contents of its own."),
            Kind::Boolean => match value {
                Value::Boolean(value) => {
                    element
                        .children
                        .push(Element::new(if *value { "true" } else { "false" }))
                }
                _ => return encode_error("Expected data of type bool."),
            },
            Kind::Integer(named) => {
                let text = match value {
                    Value::Text(name) => {
                        match named.iter().find(|(candidate, _)| candidate == name) {
                            Some((_, number)) => format!("{number}"),
                            None => return encode_error("Expected an integer or a named number."),
                        }
                    }
                    Value::Integer(_) | Value::BigInteger(_) => self.integer_text(value)?,
                    _ => return encode_error("Expected data of type int or str."),
                };

                element.text = Some(text);
            }
            Kind::Real => {
                let number = match value {
                    Value::Real(number) => *number,
                    Value::Integer(number) => *number as f64,
                    Value::BigInteger(bytes) => crate::ber::twos_complement_to_f64(bytes)?,
                    _ => return encode_error("Expected data of type float or int."),
                };

                // The special values are empty elements (X.680 21.9).
                if number.is_nan() {
                    element.children.push(Element::new("NOT-A-NUMBER"));
                } else if number.is_infinite() {
                    element.children.push(Element::new(if number > 0.0 {
                        "PLUS-INFINITY"
                    } else {
                        "MINUS-INFINITY"
                    }));
                } else {
                    element.text = Some(decimal::xml_real(number));
                }
            }
            Kind::Null => match value {
                Value::Null => {}
                _ => return encode_error("Expected None."),
            },
            Kind::BitString(_) => {
                let Value::Bits(bytes, bits) = value else {
                    return encode_error("Expected data of type tuple(bytes, int).");
                };

                if bytes.len() * 8 < *bits {
                    return encode_error("Expected more bits of data.");
                }

                if *bits > 0 {
                    element.text = Some(
                        (0..*bits)
                            .map(|bit| {
                                if bytes[bit / 8] & (0x80 >> (bit % 8)) != 0 {
                                    '1'
                                } else {
                                    '0'
                                }
                            })
                            .collect(),
                    );
                }
            }
            Kind::OctetString => match value {
                Value::Bytes(bytes) => {
                    if !bytes.is_empty() {
                        element.text = Some(decimal::hex_upper(bytes));
                    }
                }
                _ => return encode_error("Expected data of type bytes or bytearray."),
            },
            Kind::ObjectIdentifier => match value {
                Value::ObjectIdentifier(oid) => {
                    return Ok(Element::with_text(name, &oid.to_string()));
                }
                _ => return encode_error("Expected an OBJECT IDENTIFIER."),
            },
            Kind::Str(_) => match value {
                Value::Text(text) => return Ok(Element::with_text(name, text)),
                _ => return encode_error("Expected data of type str."),
            },
            Kind::Enumerated { root, additions } => {
                let value = self.enumeration_name(root, additions, value)?;

                element.children.push(Element::new(value));
            }
            Kind::Sequence(members)
            | Kind::Set(members)
            | Kind::External(members)
            | Kind::CharacterString(members) => {
                let Value::Map(map) = value else {
                    return encode_error("Expected data of type dict.");
                };
                let missing = members
                    .missing(|member| map.iter().any(|(candidate, _)| candidate == &member.name));
                // The members of a SEQUENCE in the order they are defined in
                // (X.680 25.20), the additions before the root members after
                // them; those of a SET in any (X.680 27.9).
                let members: Vec<(&MemberInfo, Missing)> = match kind {
                    Kind::Set(members) => members.all().zip(missing).collect(),
                    _ => members
                        .defined()
                        .map(|member| {
                            let index = members
                                .all()
                                .position(|candidate| core::ptr::eq(candidate, member))
                                .unwrap_or(0);

                            (member, missing[index])
                        })
                        .collect(),
                };

                for (member, missing) in members {
                    match map.iter().find(|(candidate, _)| candidate == &member.name) {
                        Some((_, value)) => element.children.push(
                            self.encode(
                                self.member_type(member, map)
                                    .ok_or_else(|| Error::encode("Bad AnyDefinedBy choice."))?,
                                &member.name,
                                value,
                                depth + 1,
                            )
                            .map_err(|error| error.in_member(&member.name))?,
                        ),
                        None if missing != Missing::Error => {}
                        None => {
                            return encode_error("A member is not found in the SEQUENCE or SET.");
                        }
                    }
                }
            }
            Kind::SequenceOf(item) | Kind::SetOf(item) => {
                let Value::List(items) = value else {
                    return encode_error("Expected data of type list.");
                };
                let item_name = self.item_name(id, *item);

                for (index, entry) in items.iter().enumerate() {
                    element.children.push(
                        self.encode_of(*item, item_name, entry, depth + 1)
                            .map_err(|error| error.in_element(index))?,
                    );
                }
            }
            Kind::Utc => match value {
                Value::DateTime(value) => {
                    element.text = Some(time::utc_time_to_string_with_seconds(value));
                }
                _ => return encode_error("Expected data of type datetime.datetime."),
            },
            Kind::Generalized => match value {
                Value::DateTime(value) => {
                    element.text = Some(time::generalized_time_to_string_with_seconds(value));
                }
                _ => return encode_error("Expected data of type datetime.datetime."),
            },
            Kind::Date => match value {
                Value::Date(value) => element.text = Some(iso::date_to_string(value)),
                _ => return encode_error("Expected data of type datetime.date."),
            },
            Kind::TimeOfDay => match value {
                Value::Time(value) => element.text = Some(iso::time_to_string(value)?),
                _ => return encode_error("Expected data of type datetime.time."),
            },
            Kind::DateTime => match value {
                Value::DateTime(value) => element.text = Some(iso::date_time_to_string(value)?),
                _ => return encode_error("Expected data of type datetime.datetime."),
            },
            Kind::Duration => match value {
                Value::Text(text) => {
                    time::validate_duration(text)?;
                    let canon = time::duration_to_canonical(text)?;
                    element.text = Some(canon);
                }
                _ => return encode_error("Expected data of type str."),
            },
            Kind::Choice(members) => {
                let (member, inner) = self.alternative(members, value)?;

                element.children.push(
                    self.encode(member.ty, &member.name, inner, depth + 1)
                        .map_err(|error| error.in_member(&member.name))?,
                );
            }
            // The value of the type it is (X.693 8.5), which only an ANY
            // DEFINED BY with choices tells, as a member.
            Kind::Any | Kind::AnyDefinedBy { .. } | Kind::OpenType => {
                return Err(Error::unsupported(
                    "XER needs the type of the value of an ANY or an open type.",
                ));
            }
        }

        Ok(element)
    }

    /// The type of a member, which for an ANY DEFINED BY with choices is
    /// that of the choice of the value of the member it names, if there is
    /// one.
    fn member_type(
        &self,
        member: &MemberInfo,
        map: &[(Cow<'_, str>, Value<'_>)],
    ) -> Option<TypeId> {
        self.types
            .defined_by(member.ty, map)
            .unwrap_or(Some(member.ty))
    }

    /// Decodes an item of a SEQUENCE OF or a SET OF, named `name` but
    /// for a BOOLEAN, an ENUMERATED and a CHOICE, which are their value
    /// (X.680 26.5, Table 5).
    fn decode_of(
        &self,
        list: TypeId,
        id: TypeId,
        element: &Element,
        depth: usize,
    ) -> Result<Value<'a>> {
        let name = self.item_name(list, id);
        let decode_error = |what| decode_error(what, element.at);

        match self.types.kind(id) {
            Kind::Boolean => boolean(element, element.at).map(Value::Boolean),
            Kind::Enumerated { root, additions } => {
                if !is_empty(element) {
                    return decode_error("Expected an enumeration value.");
                }

                match names(root, additions).find(|(name, _)| name == &element.name) {
                    Some((name, number)) => Ok(self.enumeration_value(name, *number)),
                    None if additions.is_some() => Ok(Value::Null),
                    None => decode_error("Expected an enumeration value."),
                }
            }
            Kind::Choice(members) => match members.all().find(|member| member.name == element.name)
            {
                Some(member) => Ok(Value::Choice(
                    Cow::Borrowed(member.name.as_str()),
                    self.decode(member.ty, element, depth + 1)
                        .map_err(|error| error.in_member(&member.name))?
                        .into(),
                )),
                // An element named as the items are, with that of the
                // alternative in it, as the Python runtime wrote an item of
                // a recursive type before, if lenient.
                None if self.types.lenient && element.name == name.replace(' ', "_") => {
                    self.decode(id, element, depth)
                }
                None if members.additions.is_some() => {
                    Ok(Value::Choice(Cow::Borrowed(""), Value::Null.into()))
                }
                None => decode_error("Expected a name of an alternative of the CHOICE."),
            },
            // The name the item was written with before, if lenient.
            Kind::Null
                if self.types.lenient
                    && element.name == self.old_item_name(list).replace(' ', "_") =>
            {
                self.decode(id, element, depth)
            }
            _ if element.name != name.replace(' ', "_") => {
                decode_error("Expected an element named as the items of the type are.")
            }
            _ => self.decode(id, element, depth),
        }
    }

    /// The members of a SEQUENCE or a SET: an element for each one that
    /// is there, those of a SEQUENCE in the order they are defined in
    /// (X.680 25.20), those of a SET in any (X.680 27.9). An element the
    /// type does not have is an addition of a later version if the type
    /// has an extension marker, which is left out (X.693 8.6.2, X.680 7.1):
    /// in a SEQUENCE, after the root members before the additions and
    /// before those after them. It is an error otherwise, but to a
    /// lenient decoder, which leaves it out too.
    fn decode_members(
        &self,
        members: &'a Members,
        set: bool,
        element: &Element,
        depth: usize,
    ) -> Result<Value<'a>> {
        only_elements(element)?;

        let defined: Vec<&MemberInfo> = members.defined().collect();
        // Where the root members after the additions begin.
        let after = defined.len() - members.root_after_additions;
        let mut found: Vec<Option<&Element>> = alloc::vec![None; defined.len()];
        // Where the next member of a SEQUENCE may be.
        let mut next = 0;

        for child in &element.children {
            match defined.iter().position(|member| member.name == child.name) {
                Some(index) => {
                    let error = if found[index].is_some() {
                        Some("The member is given more than once.")
                    } else if !set && index < next {
                        Some("The member is out of the order of the SEQUENCE.")
                    } else {
                        None
                    };

                    if let Some(what) = error {
                        return Err(Error::decode(what, child.at).in_member(&child.name));
                    }

                    found[index] = Some(child);
                    next = index + 1;
                }
                None if self.types.lenient => {}
                None if members.additions.is_some() && (set || next <= after) => {
                    next = next.max(after);
                }
                None => {
                    return Err(
                        Error::decode("The type has no member of this name.", child.at)
                            .in_member(&child.name),
                    );
                }
            }
        }

        let mut map = Vec::new();
        let found_of = |member: &MemberInfo| {
            defined
                .iter()
                .position(|candidate| core::ptr::eq(*candidate, member))
                .and_then(|index| found[index])
        };
        let missing = members.missing(|member| found_of(member).is_some());

        // In the order of the members the runtime has, in which the member
        // an ANY DEFINED BY is defined by is before it.
        for (member, missing) in members.all().zip(missing) {
            match found_of(member) {
                Some(inner) => {
                    let ty = self
                        .member_type(member, &map)
                        .ok_or_else(|| Error::decode("Bad AnyDefinedBy choice.", inner.at))?;
                    let value = self
                        .decode(ty, inner, depth + 1)
                        .map_err(|error| error.in_member(&member.name))?;

                    map.push((Cow::Borrowed(member.name.as_str()), value));
                }
                None => match (missing, &member.default) {
                    (Missing::Default, Some(default)) => {
                        map.push((Cow::Borrowed(member.name.as_str()), default.reborrow()))
                    }
                    // Where the element is that it is not found in.
                    (Missing::Error, _) => {
                        return Err(Error::decode(
                            "A member is not found in the element.",
                            element.at,
                        )
                        .in_member(&member.name));
                    }
                    _ => {}
                },
            }
        }

        Ok(Value::Map(map))
    }

    fn enumeration_value(&self, name: &str, number: i64) -> Value<'static> {
        if self.types.numeric_enums {
            Value::Integer(i128::from(number))
        } else {
            Value::text(name)
        }
    }

    /// The text of `element`, which has no elements in it.
    fn text<'e>(&self, element: &'e Element) -> Result<&'e str> {
        match &element.text {
            _ if !element.children.is_empty() => {
                decode_error("Expected text, not elements.", element.at)
            }
            Some(text) => Ok(text),
            None => decode_error("Expected text in the XML element.", element.at),
        }
    }

    /// The text of `element`, which has no elements in it, without the
    /// white-space around it.
    fn trimmed<'e>(&self, element: &'e Element) -> Result<&'e str> {
        self.text(element).map(|text| text.trim_matches(is_space))
    }

    /// The text of `element`, which has no elements in it, or nothing.
    fn text_or_nothing<'e>(&self, element: &'e Element) -> Result<&'e str> {
        match &element.text {
            _ if !element.children.is_empty() => {
                decode_error("Expected text, not elements.", element.at)
            }
            text => Ok(text.as_deref().unwrap_or("")),
        }
    }

    /// The text of a character string, in which a control character is
    /// an empty element, as `<bel/>` (X.680 12.15.5).
    fn string(&self, element: &Element) -> Result<String> {
        let mut text = String::from(element.text.as_deref().unwrap_or(""));

        for child in &element.children {
            let control = crate::xml::control(&child.name)
                .filter(|_| child.text.is_none() && child.children.is_empty());

            match control {
                Some(control) => text.push(control),
                None => return decode_error("Expected text in the XML element.", element.at),
            }

            text.push_str(child.tail.as_deref().unwrap_or(""));
        }

        Ok(text)
    }

    fn decode(&self, id: TypeId, element: &Element, depth: usize) -> Result<Value<'a>> {
        let at = element.at;
        let decode_error = |what| decode_error(what, at);

        if depth > MAX_DEPTH {
            return decode_error("The data is nested too deeply.");
        }

        match self.types.kind(id) {
            Kind::Ref(_) => decode_error("The type has no contents of its own."),
            Kind::Boolean => match element.children.as_slice() {
                [value] if is_blank(&element.text) && is_blank(&value.tail) => {
                    boolean(value, at).map(Value::Boolean)
                }
                _ => decode_error("Expected <true/> or <false/>."),
            },
            // Space around it is white-space of XML only (X.693 8.3.4).
            Kind::Integer(_) => {
                let text = self.text(element)?.trim_matches(is_space);

                match decimal::decimal_to_value(text).filter(|_| is_xml_integer(text)) {
                    Some(value) => Ok(value),
                    None => decode_error("Expected an integer."),
                }
            }
            Kind::Real => match element.children.as_slice() {
                [] => xml_real(
                    self.text(element)?.trim_matches(is_space),
                    self.types.lenient,
                    at,
                )
                .map(Value::Real),
                // The special values are empty elements (X.693 8.3.8).
                [special] if is_blank(&element.text) && is_blank(&special.tail) => {
                    if !is_empty(special) {
                        return decode_error("Expected a real.");
                    }

                    match &*special.name {
                        "PLUS-INFINITY" => Ok(Value::Real(f64::INFINITY)),
                        "MINUS-INFINITY" => Ok(Value::Real(f64::NEG_INFINITY)),
                        "NOT-A-NUMBER" => Ok(Value::Real(f64::NAN)),
                        _ => decode_error("Expected a real."),
                    }
                }
                _ => decode_error("Expected a real."),
            },
            // Nothing, but white-space (X.680 24.3, X.693 8.3.4).
            Kind::Null if element.children.is_empty() && is_blank(&element.text) => Ok(Value::Null),
            Kind::Null => decode_error("Expected nothing in the element of a NULL."),
            // An `xmlbstring` may have space in it (X.680 12.10).
            Kind::BitString(_) => {
                let text: String = self
                    .text_or_nothing(element)?
                    .chars()
                    .filter(|c| !is_space(*c))
                    .collect();
                let mut bytes = alloc::vec![0u8; text.len().div_ceil(8)];

                for (bit, c) in text.bytes().enumerate() {
                    match c {
                        b'0' => {}
                        b'1' => bytes[bit / 8] |= 0x80 >> (bit % 8),
                        _ => return decode_error("Expected 0 and 1 in a BIT STRING."),
                    }
                }

                Ok(Value::Bits(Cow::Owned(bytes), text.len()))
            }
            // An `xmlhstring` may have space in it (X.680 12.12), and an
            // odd number of digits is ended by a zero (X.680 22.3).
            Kind::OctetString => {
                let mut text: String = self
                    .text_or_nothing(element)?
                    .chars()
                    .filter(|c| !is_space(*c))
                    .collect();

                if text.len() % 2 == 1 {
                    text.push('0');
                }

                match decimal::hex_decode(&text) {
                    Some(bytes) => Ok(Value::Bytes(Cow::Owned(bytes))),
                    None => decode_error("Expected hex."),
                }
            }
            // White-space may be around a lexical item (X.680 12.1.4, X.693
            // 8.3.4), as around the `number`s of an OBJECT IDENTIFIER and
            // an `xmltstring` (X.680 32.3, 38.3.2), but not in the
            // `xmlcstring` of a UTCTime or a GeneralizedTime, of which it is
            // a character.
            Kind::ObjectIdentifier => match self.text(element)?.trim_matches(is_space).parse() {
                Ok(oid) => Ok(Value::ObjectIdentifier(oid)),
                Err(_) => decode_error("Expected an OBJECT IDENTIFIER."),
            },
            Kind::Str(_) => self
                .string(element)
                .map(|text| Value::Text(Cow::Owned(text))),
            // One empty element, of the item (X.693 8.3.7), which is one of
            // a later version if the type has an extension marker and does
            // not have it (X.693 8.6.4).
            Kind::Enumerated { root, additions } => {
                only_elements(element)?;

                let inner = match element.children.as_slice() {
                    [] => return decode_error("Expected an enumeration value."),
                    [inner] => inner,
                    _ => return decode_error("Expected one enumeration value, not more."),
                };

                if !is_empty(inner) {
                    return decode_error("Expected an enumeration value.");
                }

                match names(root, additions).find(|(name, _)| name == &inner.name) {
                    Some((name, number)) => Ok(self.enumeration_value(name, *number)),
                    None if additions.is_some() => Ok(Value::Null),
                    None => decode_error("Expected an enumeration value."),
                }
            }
            // A CHARACTER STRING never has a data-value-descriptor (X.680
            // 44.5, X.693 8.3.1).
            Kind::CharacterString(_) if element.child("data-value-descriptor").is_some() => {
                decode_error("A CHARACTER STRING has no data-value-descriptor.")
            }
            Kind::Set(members) => self.decode_members(members, true, element, depth),
            Kind::Sequence(members) | Kind::External(members) | Kind::CharacterString(members) => {
                self.decode_members(members, false, element, depth)
            }
            Kind::SequenceOf(item) | Kind::SetOf(item) => {
                only_elements(element)?;

                element
                    .children
                    .iter()
                    .enumerate()
                    .map(|(index, child)| {
                        self.decode_of(id, *item, child, depth + 1)
                            .map_err(|error| error.in_element(index))
                    })
                    .collect::<Result<Vec<_>>>()
                    .map(Value::List)
            }
            Kind::Utc => time_error(at, time::utc_time_from_string(self.text(element)?, false))
                .map(Value::DateTime),
            Kind::Generalized => time_error(
                at,
                time::generalized_time_from_string(self.text(element)?, false),
            )
            .map(Value::DateTime),
            Kind::Date => {
                time_error(at, iso::date_from_string(self.trimmed(element)?)).map(Value::Date)
            }
            Kind::TimeOfDay => {
                time_error(at, iso::time_from_string(self.trimmed(element)?)).map(Value::Time)
            }
            Kind::DateTime => time_error(at, iso::date_time_from_string(self.trimmed(element)?))
                .map(Value::DateTime),
            Kind::Duration => {
                let text = self.trimmed(element)?;
                time::validate_duration(text)
                    .map_err(|_| Error::decode("Invalid DURATION.", at))?;
                Ok(Value::text(text))
            }
            // One element, of the alternative (X.680 29.11), which is one
            // of a later version if the type has an extension marker and
            // does not have it (X.693 8.6.3).
            Kind::Choice(members) => {
                only_elements(element)?;

                let inner = match element.children.as_slice() {
                    [] => return decode_error("Expected an alternative of the CHOICE."),
                    [inner] => inner,
                    _ => return decode_error("Expected one alternative of the CHOICE, not more."),
                };

                match members.all().find(|member| member.name == inner.name) {
                    Some(member) => Ok(Value::Choice(
                        Cow::Borrowed(member.name.as_str()),
                        self.decode(member.ty, inner, depth + 1)
                            .map_err(|error| error.in_member(&member.name))?
                            .into(),
                    )),
                    None if members.additions.is_some() => {
                        Ok(Value::Choice(Cow::Borrowed(""), Value::Null.into()))
                    }
                    None => decode_error("Expected a name of an alternative of the CHOICE."),
                }
            }
            Kind::Any | Kind::AnyDefinedBy { .. } | Kind::OpenType => Err(Error::unsupported(
                "XER needs the type of the value of an ANY or an open type.",
            )),
        }
    }
}
