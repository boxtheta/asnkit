// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

//! JSON Encoding Rules (JER), X.697.
//!
//! A SEQUENCE and a SET are objects, a CHOICE an object with one name,
//! a SEQUENCE OF and a SET OF arrays, an OCTET STRING and a BIT STRING
//! hex in upper case, an INTEGER a number and the strings strings. What
//! is written is compact and with ASCII only, as `json.dumps` of the
//! runtime for Python writes it.

use alloc::borrow::Cow;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::decimal;
use crate::json::{self, Json, Member};
use crate::time::{self, iso};
use crate::types::{Jer, Kind, MemberInfo, Members, Missing, TypeId, Types, clean_bits, jer_kinds};
use crate::value::Value;
use crate::{Error, Result};

const MAX_DEPTH: usize = 128;

const TOO_LARGE_FOR_REAL: &str = "The number is too large for a REAL, a float of 64 bits here.";

/// The error of a value of an alternative of a CHOICE with UNWRAPPED that
/// is written as a kind of JSON value the alternative is not, as a REAL
/// that is a number only is of minus zero, an infinity or NaN.
const NOT_OF_ALTERNATIVE: &str = "The value is written as a kind of JSON value its alternative of \
                                  the UNWRAPPED CHOICE is not, as the constraints of the \
                                  alternative leave it out (X.697 19.2.2).";

/// The bit of the kind of JSON value of which `first` is the first byte,
/// of compact JSON.
fn json_kind(first: Option<&u8>) -> u8 {
    match first {
        Some(b'n') => jer_kinds::NULL,
        Some(b't' | b'f') => jer_kinds::BOOLEAN,
        Some(b'"') => jer_kinds::STRING,
        Some(b'[') => jer_kinds::ARRAY,
        Some(b'{') => jer_kinds::OBJECT,
        _ => jer_kinds::NUMBER,
    }
}

fn encode_error<T>(what: &'static str) -> Result<T> {
    Err(Error::encode(what))
}

/// The member of the associated type of a CHARACTER STRING that is always
/// absent (X.680 44.5).
const DATA_VALUE_DESCRIPTOR: &str = "data-value-descriptor";

/// An error of the value at the offset `at`.
fn decode_error<T>(what: &'static str, at: usize) -> Result<T> {
    Err(Error::decode(what, at))
}

/// Encodes `value` as the type `id`.
pub fn encode(types: &Types, id: TypeId, value: &Value) -> Result<Vec<u8>> {
    let mut out = String::new();

    Coder { types }.encode(id, value, &mut out, 0)?;

    Ok(out.into_bytes())
}

/// Encodes `value` as the type `id`, with `indent` spaces for each
/// level.
pub fn encode_indented(types: &Types, id: TypeId, value: &Value, indent: usize) -> Result<Vec<u8>> {
    let mut out = String::new();

    Coder { types }.encode(id, value, &mut out, 0)?;

    Ok(json::indent(&out, indent).into_bytes())
}

/// Decodes `data` as the type `id`.
///
/// The offset of an error is in bytes: where the JSON is found not to be
/// JSON, at the end of the data if it ends too soon; the quote of the
/// name of a member that is not one of the type or is given twice; the
/// object a member is not found in; and else the first byte of the value
/// that is wrong.
pub fn decode<'a>(types: &'a Types, id: TypeId, data: &[u8]) -> Result<Value<'a>> {
    let text = core::str::from_utf8(data)
        .map_err(|error| Error::decode("Expected UTF-8.", error.valid_up_to()))?;
    let (at, json) = json::parse(text)?;

    Coder { types }.decode(id, &json, at, 0)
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

impl<'a> Coder<'a> {
    /// The size of a BIT STRING that has one size only.
    fn fixed_size(&self, id: TypeId) -> Option<usize> {
        let size = self.types.constraints(id).size?;

        match (size.min, size.max) {
            (Some(min), Some(max)) if min == max => usize::try_from(min).ok(),
            _ => None,
        }
    }

    fn write_integer(&self, value: &Value, out: &mut String) -> Result<()> {
        let text = match value {
            Value::Integer(number) => alloc::format!("{number}"),
            Value::BigInteger(bytes) => match decimal::twos_complement_to_decimal(bytes) {
                Some(text) => text,
                None => return encode_error("The integer has too many digits."),
            },
            _ => return encode_error("Expected an integer."),
        };

        out.push_str(&text);

        Ok(())
    }

    fn encode(&self, id: TypeId, value: &Value, out: &mut String, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return encode_error("The value is nested too deeply.");
        }

        let kind = self.types.kind(id);
        let jer = self.types.nodes[id].jer.as_deref();

        match kind {
            Kind::Ref(_) => encode_error("The type has no contents of its own."),
            Kind::Boolean => match value {
                Value::Boolean(value) => {
                    out.push_str(if *value { "true" } else { "false" });

                    Ok(())
                }
                _ => encode_error("Expected data of type bool."),
            },
            Kind::Integer(named) => match value {
                Value::Integer(_) | Value::BigInteger(_) => self.write_integer(value, out),
                Value::Text(name) => match named.iter().find(|(candidate, _)| candidate == name) {
                    Some((_, number)) => self.write_integer(&Value::Integer(*number), out),
                    None => encode_error("Expected an integer or a named number."),
                },
                _ => encode_error("Expected data of type int or str."),
            },
            Kind::Real => match value {
                Value::Real(value) => {
                    // The special values are strings (X.697 23.2).
                    out.push_str(&if value.is_nan() {
                        String::from("\"NaN\"")
                    } else if value.is_infinite() {
                        String::from(if *value > 0.0 { "\"INF\"" } else { "\"-INF\"" })
                    } else if *value == 0.0 && value.is_sign_negative() {
                        String::from("\"-0\"")
                    } else {
                        decimal::float_repr(*value)
                    });

                    Ok(())
                }
                // An integer is written as it is, if a float of 64 bits
                // holds it, if only to the nearest one, as the decoder
                // reads it.
                Value::Integer(_) => self.write_integer(value, out),
                Value::BigInteger(bytes) => {
                    crate::ber::twos_complement_to_f64(bytes)?;
                    self.write_integer(value, out)
                }
                _ => encode_error("Expected data of type float or int."),
            },
            Kind::Null => match value {
                Value::Null => {
                    out.push_str("null");

                    Ok(())
                }
                _ => encode_error("Expected None."),
            },
            Kind::BitString(named) => {
                let Value::Bits(bytes, bits) = value else {
                    return encode_error("Expected data of type tuple(bytes, int).");
                };

                if bytes.len() * 8 < *bits {
                    return encode_error("Expected more bits of data.");
                }

                // The bytes of the bits, with those past them 0 (X.697
                // 24.2.1).
                let (mut bytes, mut bits) = clean_bits(bytes, *bits, false);

                match self.fixed_size(id) {
                    Some(size) => {
                        // With named bits, trailing 0 bits are added or
                        // removed to make the size (X.697 24.2.2).
                        if !named.is_empty() {
                            let (trimmed, length) = clean_bits(&bytes, bits, true);

                            if length <= size {
                                bytes = trimmed;
                                bytes.resize(size.div_ceil(8), 0);
                                bits = size;
                            }
                        }

                        if bits != size {
                            return encode_error("The BIT STRING is not of its size.");
                        }

                        json::write_string(out, &decimal::hex_upper(&bytes));
                    }
                    None => {
                        out.push_str("{\"value\":");
                        json::write_string(out, &decimal::hex_upper(&bytes));
                        out.push_str(",\"length\":");
                        out.push_str(&alloc::format!("{bits}"));
                        out.push('}');
                    }
                }

                Ok(())
            }
            Kind::OctetString => match value {
                // In base64, with BASE64 (X.697 25.2).
                Value::Bytes(bytes) if jer.is_some_and(|jer| jer.base64) => {
                    json::write_string(out, &base64_encode(bytes));

                    Ok(())
                }
                Value::Bytes(bytes) => {
                    json::write_string(out, &decimal::hex_upper(bytes));

                    Ok(())
                }
                _ => encode_error("Expected data of type bytes or bytearray."),
            },
            Kind::ObjectIdentifier => match value {
                Value::ObjectIdentifier(oid) => {
                    json::write_string(out, &oid.to_string());

                    Ok(())
                }
                _ => encode_error("Expected an OBJECT IDENTIFIER."),
            },
            Kind::Str(_) => match value {
                Value::Text(text) => {
                    json::write_string(out, text);

                    Ok(())
                }
                _ => encode_error("Expected data of type str."),
            },
            Kind::Enumerated { root, additions } => {
                let index = match value {
                    Value::Text(name) if !self.types.numeric_enums => {
                        names(root, additions).position(|(candidate, _)| candidate == name)
                    }
                    // The name, also of a value given as its number (X.697 22).
                    Value::Integer(number) if self.types.numeric_enums => names(root, additions)
                        .position(|(_, candidate)| i128::from(*candidate) == *number),
                    _ => None,
                };
                let Some(index) = index else {
                    return encode_error("Expected an enumeration value.");
                };

                json::write_string(out, item_text(root, additions, jer, index));

                Ok(())
            }
            // An array, with ARRAY (X.697 27.2).
            Kind::Sequence(members) if jer.is_some_and(|jer| jer.array) => {
                self.encode_array(members, value, out, depth)
            }
            Kind::Sequence(members)
            | Kind::Set(members)
            | Kind::External(members)
            | Kind::CharacterString(members) => self.encode_members(members, value, out, depth),
            // An object, with OBJECT (X.697 30.3).
            Kind::SetOf(element) if jer.is_some_and(|jer| jer.object) => {
                self.encode_object(*element, value, out, depth)
            }
            Kind::SequenceOf(element) | Kind::SetOf(element) => {
                let Value::List(items) = value else {
                    return encode_error("Expected data of type list.");
                };

                out.push('[');

                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }

                    self.encode(*element, item, out, depth + 1)
                        .map_err(|error| error.in_element(index))?;
                }

                out.push(']');

                Ok(())
            }
            Kind::Utc => match value {
                Value::DateTime(value) => {
                    json::write_string(out, &time::utc_time_to_string_with_seconds(value));

                    Ok(())
                }
                _ => encode_error("Expected data of type datetime.datetime."),
            },
            Kind::Generalized => match value {
                Value::DateTime(value) => {
                    json::write_string(out, &time::generalized_time_to_string_with_seconds(value));

                    Ok(())
                }
                _ => encode_error("Expected data of type datetime.datetime."),
            },
            Kind::Date => match value {
                Value::Date(value) => {
                    json::write_string(out, &iso::date_to_string(value));

                    Ok(())
                }
                _ => encode_error("Expected data of type datetime.date."),
            },
            Kind::TimeOfDay => match value {
                Value::Time(value) => {
                    json::write_string(out, &iso::time_to_string(value)?);

                    Ok(())
                }
                _ => encode_error("Expected data of type datetime.time."),
            },
            Kind::DateTime => match value {
                Value::DateTime(value) => {
                    json::write_string(out, &iso::date_time_to_string(value)?);

                    Ok(())
                }
                _ => encode_error("Expected data of type datetime.datetime."),
            },
            Kind::Duration => match value {
                Value::Text(text) => {
                    time::validate_duration(text)?;
                    json::write_string(out, text);
                    Ok(())
                }
                _ => encode_error("Expected data of type str."),
            },
            Kind::Choice(members) => {
                let Value::Choice(name, inner) = value else {
                    return encode_error("Expected data of type tuple(str, object).");
                };
                let Some(member) = members.all().find(|member| &member.name == name) else {
                    return encode_error("Expected a name of an alternative of the CHOICE.");
                };

                // The alternative alone, with UNWRAPPED (X.697 31.2), as a
                // kind of JSON value it is written as, which a decoder
                // takes as it.
                if let Some(kinds) = jer.and_then(|jer| jer.unwrapped.as_deref()) {
                    let start = out.len();

                    return self
                        .encode(member.ty, inner, out, depth + 1)
                        .and_then(|()| {
                            let index = members
                                .defined()
                                .position(|defined| core::ptr::eq(defined, member));
                            let kind = json_kind(out.as_bytes().get(start));

                            match index.and_then(|index| kinds.get(index)) {
                                Some(kinds) if kinds & kind == 0 => {
                                    encode_error(NOT_OF_ALTERNATIVE)
                                }
                                _ => Ok(()),
                            }
                        })
                        .map_err(|error| error.in_member(name));
                }

                out.push('{');
                json::write_string(out, member.jer_name());
                out.push(':');
                self.encode(member.ty, inner, out, depth + 1)
                    .map_err(|error| error.in_member(name))?;
                out.push('}');

                Ok(())
            }
            // The value of the type it is (X.697 41), which only an ANY
            // DEFINED BY with choices tells, as a member.
            Kind::Any | Kind::AnyDefinedBy { .. } | Kind::OpenType => Err(Error::unsupported(
                "JER needs the type of the value of an ANY or an open type.",
            )),
        }
    }

    fn encode_members(
        &self,
        members: &'a Members,
        value: &Value,
        out: &mut String,
        depth: usize,
    ) -> Result<()> {
        let Value::Map(map) = value else {
            return encode_error("Expected data of type dict.");
        };
        let mut first = true;
        let missing = members.missing(|member| map.iter().any(|(name, _)| name == &member.name));

        out.push('{');

        // In the order they are defined in, as XER writes them, the
        // additions before the root members after them.
        for member in members.defined() {
            let missing = members
                .all()
                .position(|other| core::ptr::eq(other, member))
                .map_or(Missing::Absent, |index| missing[index]);

            match map.iter().find(|(name, _)| name == &member.name) {
                Some((_, value)) => {
                    if !first {
                        out.push(',');
                    }

                    first = false;
                    json::write_string(out, member.jer_name());
                    out.push(':');
                    let ty = self
                        .member_type(member, map)
                        .ok_or_else(|| Error::encode("Bad AnyDefinedBy choice."))?;

                    self.encode(ty, value, out, depth + 1)
                        .map_err(|error| error.in_member(&member.name))?;
                }
                None if missing != Missing::Error => {}
                None => return encode_error("A member is not found in the SEQUENCE or SET."),
            }
        }

        out.push('}');

        Ok(())
    }

    /// A SEQUENCE with ARRAY: an array of the root members in the order
    /// they are defined in, and then of the additions, of which one that
    /// is not there is null, but those after the last one that is
    /// (X.697 27.2).
    fn encode_array(
        &self,
        members: &'a Members,
        value: &Value,
        out: &mut String,
        depth: usize,
    ) -> Result<()> {
        let Value::Map(map) = value else {
            return encode_error("Expected data of type dict.");
        };
        let missing = members.missing(|member| map.iter().any(|(name, _)| name == &member.name));
        let mut nulls = 0;
        let mut first = true;

        out.push('[');

        for (member, missing) in members.all().zip(missing) {
            match map.iter().find(|(name, _)| name == &member.name) {
                Some((_, value)) => {
                    for _ in 0..nulls {
                        if !first {
                            out.push(',');
                        }

                        first = false;
                        out.push_str("null");
                    }

                    nulls = 0;

                    if !first {
                        out.push(',');
                    }

                    first = false;
                    self.encode(member.ty, value, out, depth + 1)
                        .map_err(|error| error.in_member(&member.name))?;
                }
                None if missing != Missing::Error => nulls += 1,
                None => return encode_error("A member is not found in the SEQUENCE or SET."),
            }
        }

        out.push(']');

        Ok(())
    }

    /// A SET OF with OBJECT: an object with a member for each item, named
    /// by the first member of the item, of which the value is the second
    /// (X.697 30.3). Two items of the same name are an error, as the
    /// decoder rejects such an object.
    fn encode_object(
        &self,
        element: TypeId,
        value: &Value,
        out: &mut String,
        depth: usize,
    ) -> Result<()> {
        let Value::List(items) = value else {
            return encode_error("Expected data of type list.");
        };
        let (key, member) = self.pair(element)?;
        let mut names: Vec<String> = Vec::with_capacity(items.len());

        out.push('{');

        for (index, item) in items.iter().enumerate() {
            let in_item = |error: Error| error.in_element(index);
            let Value::Map(map) = item else {
                return encode_error("Expected data of type dict.").map_err(in_item);
            };
            let find = |info: &MemberInfo| {
                map.iter()
                    .find(|(name, _)| name == &info.name)
                    .map(|(_, value)| value)
                    .ok_or_else(|| Error::encode("A member is not found in the SEQUENCE or SET."))
            };
            let mut name = String::new();

            self.encode(key.ty, find(key).map_err(in_item)?, &mut name, depth + 2)
                .map_err(|error| in_item(error.in_member(&key.name)))?;

            if names.contains(&name) {
                return encode_error("The name is given by more than one item of the SET OF.")
                    .map_err(in_item);
            }

            if index > 0 {
                out.push(',');
            }

            out.push_str(&name);
            out.push(':');
            self.encode(member.ty, find(member).map_err(in_item)?, out, depth + 2)
                .map_err(|error| in_item(error.in_member(&member.name)))?;
            names.push(name);
        }

        out.push('}');

        Ok(())
    }

    /// The members of the items of a SET OF with OBJECT, the name and the
    /// value, which the compiler checks it has (X.697 17.2).
    fn pair(&self, element: TypeId) -> Result<(&'a MemberInfo, &'a MemberInfo)> {
        match self.types.kind(element) {
            Kind::Sequence(members) => match members.root.as_slice() {
                [key, value] => Ok((key, value)),
                _ => Err(Error::BadNodes("The items of an OBJECT are not pairs.")),
            },
            _ => Err(Error::BadNodes("The items of an OBJECT are not pairs.")),
        }
    }

    /// Decodes `json`, the value at the offset `at`, as the type `id`.
    fn decode(&self, id: TypeId, json: &Json, at: usize, depth: usize) -> Result<Value<'a>> {
        let decode_error = |what| decode_error(what, at);

        if depth > MAX_DEPTH {
            return decode_error("The data is nested too deeply.");
        }

        let kind = self.types.kind(id);
        let jer = self.types.nodes[id].jer.as_deref();

        match kind {
            Kind::Ref(_) => decode_error("The type has no contents of its own."),
            Kind::Boolean => match json {
                Json::Bool(value) => Ok(Value::Boolean(*value)),
                _ => decode_error("Expected a JSON boolean."),
            },
            Kind::Integer(_) => match json {
                Json::Int(value) => Ok(value.clone()),
                _ => decode_error("Expected a JSON integer."),
            },
            Kind::Real => match json {
                // A number is the value it denotes (X.697 23.3), and the
                // digits of -0 or -0.0 that of 0: minus zero is only the
                // string "-0" (X.697 23.1.1, 23.2).
                Json::Float(value) if *value == 0.0 => Ok(Value::Real(0.0)),
                Json::Float(value) => Ok(Value::Real(*value)),
                Json::Int(Value::Integer(value)) => Ok(Value::Real(*value as f64)),
                Json::Int(Value::BigInteger(bytes)) => {
                    match crate::ber::twos_complement_to_f64(bytes) {
                        Ok(value) => Ok(Value::Real(value)),
                        Err(_) => decode_error(TOO_LARGE_FOR_REAL),
                    }
                }
                // A REAL is a float of 64 bits here, which never becomes
                // another value.
                Json::Unheld { large: true } => decode_error(TOO_LARGE_FOR_REAL),
                Json::Unheld { large: false } => decode_error(
                    "The number is not 0 and too close to 0 for a REAL, a float of 64 bits here.",
                ),
                Json::Str(text) => match text.as_str() {
                    "INF" => Ok(Value::Real(f64::INFINITY)),
                    "-INF" => Ok(Value::Real(f64::NEG_INFINITY)),
                    "NaN" => Ok(Value::Real(f64::NAN)),
                    "-0" => Ok(Value::Real(-0.0)),
                    _ => decode_error("Expected a JSON number or INF, -INF, NaN or -0."),
                },
                _ => decode_error("Expected a JSON number."),
            },
            Kind::Null => match json {
                Json::Null => Ok(Value::Null),
                _ => decode_error("Expected JSON null."),
            },
            Kind::BitString(_) => {
                let (hex, bits) = match (self.fixed_size(id), json) {
                    (Some(size), Json::Str(hex)) => (hex, size),
                    (None, Json::Object(_)) => {
                        // These two members only (X.697 24.3).
                        if let Some(member) = object(json, at)?
                            .iter()
                            .find(|member| member.name != "value" && member.name != "length")
                        {
                            return Err(Error::decode(
                                "A BIT STRING has no member of this name.",
                                member.name_at,
                            )
                            .in_member(&member.name));
                        }

                        let value = |name| json.member(name).map(|member| &member.value);
                        let (Some(Json::Str(hex)), Some(Json::Int(Value::Integer(length)))) =
                            (value("value"), value("length"))
                        else {
                            return decode_error("Expected a value and a length of a BIT STRING.");
                        };
                        let Ok(length) = usize::try_from(*length) else {
                            return decode_error("Bad length of a BIT STRING.");
                        };

                        (hex, length)
                    }
                    _ => return decode_error("Expected a BIT STRING."),
                };
                let Some(bytes) = decimal::hex_decode(hex) else {
                    return decode_error("Expected hex.");
                };

                if bytes.len() * 8 < bits || bytes.len() > bits.div_ceil(8) {
                    return decode_error("The length of a BIT STRING is not that of its value.");
                }

                Ok(Value::Bits(Cow::Owned(bytes), bits))
            }
            Kind::OctetString => match json {
                Json::Str(text) if jer.is_some_and(|jer| jer.base64) => match base64_decode(text) {
                    Some(bytes) => Ok(Value::Bytes(Cow::Owned(bytes))),
                    None => decode_error("Expected base64."),
                },
                Json::Str(hex) => match decimal::hex_decode(hex) {
                    Some(bytes) => Ok(Value::Bytes(Cow::Owned(bytes))),
                    None => decode_error("Expected hex."),
                },
                _ => decode_error("Expected a JSON string."),
            },
            Kind::ObjectIdentifier => match json {
                Json::Str(text) => match text.parse() {
                    Ok(oid) => Ok(Value::ObjectIdentifier(oid)),
                    Err(_) => decode_error("Expected an OBJECT IDENTIFIER."),
                },
                _ => decode_error("Expected a JSON string."),
            },
            Kind::Str(_) => match json {
                Json::Str(text) => Ok(Value::Text(Cow::Owned(text.clone()))),
                _ => decode_error("Expected a JSON string."),
            },
            Kind::Enumerated { root, additions } => {
                // A string, also of an item of a later version (X.697 22).
                let Json::Str(name) = json else {
                    return decode_error("Expected a JSON string.");
                };
                let found = names(root, additions)
                    .enumerate()
                    .find(|(index, _)| item_text(root, additions, jer, *index) == name)
                    .map(|(_, (name, number))| {
                        if self.types.numeric_enums {
                            Value::Integer(i128::from(*number))
                        } else {
                            Value::Text(Cow::Borrowed(name))
                        }
                    });

                match found {
                    Some(value) => Ok(value),
                    None if additions.is_some() => Ok(Value::Null),
                    None => decode_error("Expected an enumeration value."),
                }
            }
            // A CHARACTER STRING never has a data-value-descriptor (X.680
            // 44.5, X.697 39).
            Kind::CharacterString(_) if json.member(DATA_VALUE_DESCRIPTOR).is_some() => {
                decode_error("A CHARACTER STRING has no data-value-descriptor.")
            }
            Kind::Sequence(members) if jer.is_some_and(|jer| jer.array) => {
                self.decode_array(members, json, at, depth)
            }
            Kind::Sequence(members)
            | Kind::Set(members)
            | Kind::External(members)
            | Kind::CharacterString(members) => self.decode_members(members, json, at, depth),
            Kind::SetOf(element) if jer.is_some_and(|jer| jer.object) => {
                self.decode_object(*element, json, at, depth)
            }
            Kind::SequenceOf(element) | Kind::SetOf(element) => {
                let Json::Array(items) = json else {
                    return decode_error("Expected a JSON array.");
                };

                items
                    .iter()
                    .enumerate()
                    .map(|(index, (item_at, item))| {
                        self.decode(*element, item, *item_at, depth + 1)
                            .map_err(|error| error.in_element(index))
                    })
                    .collect::<Result<Vec<_>>>()
                    .map(Value::List)
            }
            Kind::Utc => match json {
                Json::Str(text) => {
                    time_error(at, time::utc_time_from_string(text, false)).map(Value::DateTime)
                }
                _ => decode_error("Expected a JSON string."),
            },
            Kind::Generalized => match json {
                Json::Str(text) => time_error(at, time::generalized_time_from_string(text, false))
                    .map(Value::DateTime),
                _ => decode_error("Expected a JSON string."),
            },
            Kind::Date => match json {
                Json::Str(text) => time_error(at, iso::date_from_string(text)).map(Value::Date),
                _ => decode_error("Expected a JSON string."),
            },
            Kind::TimeOfDay => match json {
                Json::Str(text) => time_error(at, iso::time_from_string(text)).map(Value::Time),
                _ => decode_error("Expected a JSON string."),
            },
            Kind::DateTime => match json {
                Json::Str(text) => {
                    time_error(at, iso::date_time_from_string(text)).map(Value::DateTime)
                }
                _ => decode_error("Expected a JSON string."),
            },
            Kind::Duration => match json {
                Json::Str(text) => {
                    time::validate_duration(text)
                        .map_err(|_| Error::decode("Invalid DURATION.", at))?;
                    Ok(Value::Text(Cow::Owned(text.clone())))
                }
                _ => decode_error("Expected a JSON string."),
            },
            Kind::Choice(members) => {
                if let Some(kinds) = jer.and_then(|jer| jer.unwrapped.as_ref()) {
                    return self.decode_unwrapped(members, kinds, json, at, depth);
                }

                // An object of exactly one member (X.697 31.3.1).
                let given = match object(json, at)? {
                    [] => return decode_error("Expected an alternative of the CHOICE."),
                    [given] => given,
                    _ => return decode_error("Expected one alternative of the CHOICE, not more."),
                };

                match members.all().find(|member| member.jer_name() == given.name) {
                    Some(member) => Ok(Value::Choice(
                        Cow::Borrowed(member.name.as_str()),
                        self.decode(member.ty, &given.value, given.at, depth + 1)
                            .map_err(|error| error.in_member(&given.name))?
                            .into(),
                    )),
                    // An alternative of a later version (X.680 6, 7.2).
                    None if members.additions.is_some() => {
                        Ok(Value::Choice(Cow::Borrowed(""), Value::Null.into()))
                    }
                    None => decode_error("Expected a name of an alternative of the CHOICE."),
                }
            }
            // The value of the type it is (X.697 41), which only an ANY
            // DEFINED BY with choices tells, as a member.
            Kind::Any | Kind::AnyDefinedBy { .. } | Kind::OpenType => Err(Error::unsupported(
                "JER needs the type of the value of an ANY or an open type.",
            )),
        }
    }

    fn decode_members(
        &self,
        members: &'a Members,
        json: &Json,
        at: usize,
        depth: usize,
    ) -> Result<Value<'a>> {
        // A member for each component that is there (X.697 27.3.1, 29).
        // One of no member of a type with an extension marker is an
        // addition of a later version, which is left out (X.680 6, 7.1).
        // Of one without, it is left out only when the decoder is told
        // to be lenient, as BER leaves out what is after the members.
        let given = object(json, at)?;

        if members.additions.is_none()
            && !self.types.lenient
            && let Some(unknown) = given
                .iter()
                .find(|given| !members.all().any(|member| member.jer_name() == given.name))
        {
            return Err(
                Error::decode("The type has no member of this name.", unknown.name_at)
                    .in_member(&unknown.name),
            );
        }

        let mut map = Vec::new();
        let missing = members.missing(|member| {
            json.member(member.jer_name())
                .is_some_and(|inner| !self.null_is_absent(member, &inner.value))
        });

        for (member, missing) in members.all().zip(missing) {
            match json.member(member.jer_name()) {
                // An OPTIONAL or DEFAULT member that is not there may be
                // given as null, if its type has no value that is null
                // (X.697 27.3.4).
                Some(inner) if !self.null_is_absent(member, &inner.value) => {
                    let ty = self
                        .member_type(member, &map)
                        .ok_or_else(|| Error::decode("Bad AnyDefinedBy choice.", inner.at))?;

                    let value = self
                        .decode(ty, &inner.value, inner.at, depth + 1)
                        .map_err(|error| error.in_member(&member.name))?;

                    map.push((Cow::Borrowed(member.name.as_str()), value));
                }
                _ => match (missing, &member.default) {
                    (Missing::Default, Some(default)) => {
                        map.push((Cow::Borrowed(member.name.as_str()), default.reborrow()));
                    }
                    // Where the object is that it is not found in.
                    (Missing::Error, _) => {
                        return Err(Error::decode("A member is not found in the object.", at)
                            .in_member(&member.name));
                    }
                    _ => {}
                },
            }
        }

        Ok(Value::Map(map))
    }

    /// Whether `json` is null as the value of a member that is not
    /// there: one that is OPTIONAL or DEFAULT, of a type no value of
    /// which is null, as a NULL and an open type have (X.697 27.3.4).
    fn null_is_absent(&self, member: &MemberInfo, json: &Json) -> bool {
        matches!(json, Json::Null)
            && (member.optional || member.has_default())
            && !self.types.jer_null_is_value(member.ty)
    }

    /// A SEQUENCE with ARRAY, from an array of the root members and then
    /// of the additions (X.697 27.2). A member that may be absent is so
    /// if it is null, as its type has no value that is (14.2), or if the
    /// array ends before it. One that is not there in a type with an
    /// extension marker is of a later version, and left out (X.680 6,
    /// 7.1), as it is if the decoder is told to be lenient.
    fn decode_array(
        &self,
        members: &'a Members,
        json: &Json,
        at: usize,
        depth: usize,
    ) -> Result<Value<'a>> {
        let Json::Array(items) = json else {
            return decode_error("Expected a JSON array.", at);
        };
        let count = members.all().count();

        if count < items.len() && members.additions.is_none() && !self.types.lenient {
            return decode_error(
                "The type has no member at this place in the array.",
                items[count].0,
            );
        }

        let mut present = Vec::with_capacity(count);

        for (index, member) in members.all().enumerate() {
            let mandatory = index < members.root.len() && !member.optional && !member.has_default();

            // A root member that must be there is its value, also null.
            present.push(match items.get(index) {
                Some((_, Json::Null)) if !mandatory && !self.types.jer_null_is_value(member.ty) => {
                    None
                }
                item => item,
            });
        }

        let missing = members.missing(|member| {
            members
                .all()
                .position(|other| core::ptr::eq(other, member))
                .is_some_and(|index| present[index].is_some())
        });
        let mut map = Vec::new();

        for ((member, missing), item) in members.all().zip(missing).zip(present.iter()) {
            match item {
                Some((item_at, item)) => {
                    let value = self
                        .decode(member.ty, item, *item_at, depth + 1)
                        .map_err(|error| error.in_member(&member.name))?;

                    map.push((Cow::Borrowed(member.name.as_str()), value));
                }
                None => match (missing, &member.default) {
                    (Missing::Default, Some(default)) => {
                        map.push((Cow::Borrowed(member.name.as_str()), default.reborrow()));
                    }
                    (Missing::Error, _) => {
                        return Err(Error::decode("A member is not found in the array.", at)
                            .in_member(&member.name));
                    }
                    _ => {}
                },
            }
        }

        Ok(Value::Map(map))
    }

    /// A SET OF with OBJECT, from an object of which each member is an
    /// item, its name the first member of the item and its value the
    /// second (X.697 30.3).
    fn decode_object(
        &self,
        element: TypeId,
        json: &Json,
        at: usize,
        depth: usize,
    ) -> Result<Value<'a>> {
        let given = object(json, at)?;
        let (key, member) = self.pair(element)?;
        let mut items = Vec::with_capacity(given.len());

        for (index, pair) in given.iter().enumerate() {
            let name = Json::Str(pair.name.clone());
            let key_value = self
                .decode(key.ty, &name, pair.name_at, depth + 2)
                .map_err(|error| error.in_member(&key.name).in_element(index))?;
            let value = self
                .decode(member.ty, &pair.value, pair.at, depth + 2)
                .map_err(|error| error.in_member(&member.name).in_element(index))?;

            items.push(Value::Map(alloc::vec![
                (Cow::Borrowed(key.name.as_str()), key_value),
                (Cow::Borrowed(member.name.as_str()), value),
            ]));
        }

        Ok(Value::List(items))
    }

    /// A CHOICE with UNWRAPPED, from the value of one of its alternatives:
    /// the one written as the kind of JSON value it is, which is one only,
    /// but of an object, which may be several SEQUENCEs and SETs, each of
    /// which has a member the others do not (X.697 19.2.2, 19.2.3, 31.2):
    /// the one of which the object has all the members that must be
    /// there, and no other. A decoder told to be lenient takes one with
    /// other members too, as it would, if it is the only one. One that
    /// is none of them, of a type with an extension marker, is an
    /// alternative of a later version, which decodes to nothing.
    fn decode_unwrapped(
        &self,
        members: &'a Members,
        kinds: &[u8],
        json: &Json,
        at: usize,
        depth: usize,
    ) -> Result<Value<'a>> {
        let kind = match json {
            Json::Null => jer_kinds::NULL,
            Json::Bool(_) => jer_kinds::BOOLEAN,
            Json::Str(_) => jer_kinds::STRING,
            Json::Array(_) => jer_kinds::ARRAY,
            Json::Object(_) => jer_kinds::OBJECT,
            _ => jer_kinds::NUMBER,
        };
        let mut candidates = members
            .defined()
            .zip(kinds.iter().chain(core::iter::repeat(&0)))
            .filter(|(_, kinds)| **kinds & kind != 0)
            .map(|(member, _)| member);
        let first = candidates.next();
        let chosen = match (first, candidates.next()) {
            (Some(only), None) => Some(only),
            (None, _) => None,
            (Some(first), Some(second)) => {
                let given = object(json, at)?;
                let all: Vec<&MemberInfo> = core::iter::once(first)
                    .chain(core::iter::once(second))
                    .chain(candidates)
                    .collect();
                let fits = |member: &MemberInfo, strict: bool| match self.types.kind(member.ty) {
                    Kind::Sequence(inner) | Kind::Set(inner) => {
                        inner.all().all(|component| {
                            component.optional
                                || component.has_default()
                                || given.iter().any(|g| g.name == component.jer_name())
                        }) && (!strict
                            || given.iter().all(|g| {
                                inner.all().any(|component| component.jer_name() == g.name)
                            }))
                    }
                    _ => false,
                };
                let one = |strict: bool| {
                    let mut fitting = all.iter().filter(|member| fits(member, strict));

                    match (fitting.next(), fitting.next()) {
                        (Some(member), None) => Some(*member),
                        _ => None,
                    }
                };

                match one(true) {
                    Some(member) => Some(member),
                    None if self.types.lenient => one(false),
                    None => None,
                }
            }
        };

        match chosen {
            Some(member) => Ok(Value::Choice(
                Cow::Borrowed(member.name.as_str()),
                self.decode(member.ty, json, at, depth + 1)
                    .map_err(|error| error.in_member(&member.name))?
                    .into(),
            )),
            // An alternative of a later version (X.680 6, 7.2).
            None if members.additions.is_some() => {
                Ok(Value::Choice(Cow::Borrowed(""), Value::Null.into()))
            }
            None if kind == jer_kinds::OBJECT && first.is_some() => {
                decode_error("Expected the members of an alternative of the CHOICE.", at)
            }
            None => decode_error(
                "Expected a JSON value that an alternative of the CHOICE is written as.",
                at,
            ),
        }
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
}

/// The members of an object, the value at the offset `at`, which has each
/// name once (X.697 27.3.1, 31.3.1, 24.3). A name given again is where it
/// is given again.
fn object(json: &Json, at: usize) -> Result<&[Member]> {
    let Json::Object(members) = json else {
        return decode_error("Expected a JSON object.", at);
    };

    match Json::twice(members) {
        Some(again) => Err(Error::decode(
            "The name is given more than once in the object.",
            again.name_at,
        )
        .in_member(&again.name)),
        None => Ok(members),
    }
}

fn time_error<T>(at: usize, result: Result<T>) -> Result<T> {
    result.map_err(|_| Error::decode("Expected a date or a time.", at))
}

/// What the item of an enumeration at `index`, of those defined, is
/// written as: its name, or the text TEXT gives it (X.697 22.2).
fn item_text<'t>(
    root: &'t [(String, i64)],
    additions: &'t Option<Vec<(String, i64)>>,
    jer: Option<&'t Jer>,
    index: usize,
) -> &'t str {
    match jer
        .and_then(|jer| jer.text.as_ref())
        .and_then(|text| text.get(index))
    {
        Some(text) => text,
        None => names(root, additions)
            .nth(index)
            .map(|(name, _)| name.as_str())
            .unwrap_or_default(),
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Bytes in base64, with the alphabet of RFC 4648 4, and `=` to make the
/// length a multiple of 4, in one line however long (X.697 25.2, RFC
/// 2045 6.8).
fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);

    for chunk in bytes.chunks(3) {
        let word = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));

        for index in 0..4 {
            match index <= chunk.len() {
                true => out.push(char::from(BASE64[(word >> (18 - 6 * index)) as usize & 63])),
                false => out.push('='),
            }
        }
    }

    out
}

/// The bytes of base64 as [`base64_encode`] writes it, and nothing else:
/// no other character, as a line break, and the bits past the bytes 0.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.as_bytes();

    if !text.len().is_multiple_of(4) {
        return None;
    }

    let mut out = Vec::with_capacity(text.len() / 4 * 3);

    for (index, chunk) in text.chunks(4).enumerate() {
        let last = index == text.len() / 4 - 1;
        let padding = chunk.iter().rev().take_while(|c| **c == b'=').count();

        if padding > 2 || (padding > 0 && !last) {
            return None;
        }

        let mut word = 0u32;

        for c in &chunk[..4 - padding] {
            let value = BASE64.iter().position(|b| b == c)?;

            word = (word << 6) | value as u32;
        }

        word <<= 6 * padding as u32;

        let bytes = [(word >> 16) as u8, (word >> 8) as u8, word as u8];
        let count = 3 - padding;

        // The bits past the bytes are 0.
        if bytes[count..].iter().any(|byte| *byte != 0) {
            return None;
        }

        out.extend_from_slice(&bytes[..count]);
    }

    Some(out)
}
