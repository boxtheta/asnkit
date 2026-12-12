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
use crate::types::{Kind, MemberInfo, Members, Missing, TypeId, Types, clean_bits};
use crate::value::Value;
use crate::{Error, Result};

const MAX_DEPTH: usize = 128;

const TOO_LARGE_FOR_REAL: &str = "The number is too large for a REAL, a float of 64 bits here.";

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
                match value {
                    Value::Text(name) if !self.types.numeric_enums => {
                        if !names(root, additions).any(|(candidate, _)| candidate == name) {
                            return encode_error("Expected an enumeration value.");
                        }

                        json::write_string(out, name);
                    }
                    // The name, also of a value given as its number (X.697 22).
                    Value::Integer(number) if self.types.numeric_enums => {
                        let Some((name, _)) = names(root, additions)
                            .find(|(_, candidate)| i128::from(*candidate) == *number)
                        else {
                            return encode_error("Expected an enumeration value.");
                        };

                        json::write_string(out, name);
                    }
                    _ => return encode_error("Expected an enumeration value."),
                }

                Ok(())
            }
            Kind::Sequence(members)
            | Kind::Set(members)
            | Kind::External(members)
            | Kind::CharacterString(members) => self.encode_members(members, value, out, depth),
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
                    json::write_string(out, &time::utc_time_to_string(value, false));

                    Ok(())
                }
                _ => encode_error("Expected data of type datetime.datetime."),
            },
            Kind::Generalized => match value {
                Value::DateTime(value) => {
                    json::write_string(out, &time::generalized_time_to_string(value, false));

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

                out.push('{');
                json::write_string(out, name);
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
                    json::write_string(out, &member.name);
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

    /// Decodes `json`, the value at the offset `at`, as the type `id`.
    fn decode(&self, id: TypeId, json: &Json, at: usize, depth: usize) -> Result<Value<'a>> {
        let decode_error = |what| decode_error(what, at);

        if depth > MAX_DEPTH {
            return decode_error("The data is nested too deeply.");
        }

        let kind = self.types.kind(id);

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
                    .find(|(candidate, _)| candidate == name)
                    .map(|(name, number)| {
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
            Kind::Sequence(members)
            | Kind::Set(members)
            | Kind::External(members)
            | Kind::CharacterString(members) => self.decode_members(members, json, at, depth),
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
                // An object of exactly one member (X.697 31.3.1).
                let given = match object(json, at)? {
                    [] => return decode_error("Expected an alternative of the CHOICE."),
                    [given] => given,
                    _ => return decode_error("Expected one alternative of the CHOICE, not more."),
                };

                match members.all().find(|member| member.name == given.name) {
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
                .find(|given| !members.all().any(|member| member.name == given.name))
        {
            return Err(
                Error::decode("The type has no member of this name.", unknown.name_at)
                    .in_member(&unknown.name),
            );
        }

        let mut map = Vec::new();
        let missing = members.missing(|member| {
            json.member(&member.name)
                .is_some_and(|inner| !self.null_is_absent(member, &inner.value))
        });

        for (member, missing) in members.all().zip(missing) {
            match json.member(&member.name) {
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
            && !matches!(
                self.types.kind(member.ty),
                Kind::Null | Kind::Any | Kind::AnyDefinedBy { .. } | Kind::OpenType
            )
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
