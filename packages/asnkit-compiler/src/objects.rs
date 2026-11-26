// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! What is done once all of a specification is parsed, as the Python
//! parser does it in `ObjectConverter` and the converter of the syntax
//! tree: the fields of classes are told to be of objects or of object
//! sets, objects are read with their class, and the value assignments
//! are told from the assignments of objects.

use crate::ast::*;
use crate::data::{Data, Where, convert_value_text, is_identifier, value_from_data};
use crate::grammar::{
    ClassReads, Classes, Input, Reader, bare_reference, braced_text, conversion_error_at, read_at,
    read_object, read_object_set, read_setting, read_text, value_set_field,
};
use crate::lookup::{Lookup, Section};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use winnow::ModalResult;

/// Types that are not those of an object class, although they have no
/// lower case letters.
const NOT_CLASS_NAMES: [&str; 40] = [
    "ANY",
    "BMPString",
    "BOOLEAN",
    "CHARACTER STRING",
    "DATE",
    "DATE-TIME",
    "DURATION",
    "EMBEDDED PDV",
    "EXTERNAL",
    "GeneralString",
    "GeneralizedTime",
    "GraphicString",
    "IA5String",
    "ISO646String",
    "NULL",
    "NumericString",
    "OBJECT IDENTIFIER",
    "OCTET STRING",
    "ObjectDescriptor",
    "OpenType",
    "PrintableString",
    "REAL",
    "T61String",
    "TIME-OF-DAY",
    "TeletexString",
    "UTCTime",
    "UTF8String",
    "UniversalString",
    "VideotexString",
    "VisibleString",
    "INTEGER",
    "BIT STRING",
    "ENUMERATED",
    "SEQUENCE",
    "SET",
    "CHOICE",
    "RELATIVE-OID",
    "TIME",
    "OID-IRI",
    "RELATIVE-OID-IRI",
];

fn is_object_class_name(name: &str) -> bool {
    name == name.to_uppercase()
        && !NOT_CLASS_NAMES.contains(&name)
        && !["SEQUENCE OF", "SET OF", "ANY DEFINED BY"].contains(&name)
}

/// The modules of a specification, and where their names are.
pub struct Specification {
    pub modules: Vec<Module>,
    lookup: Lookup,
    reads: ClassReads,
    /// The names of the built-in types found already, by the module and
    /// the name of each type on the way to them, so that a way is
    /// followed once, however many values are read with its types.
    builtins: RefCell<HashMap<(usize, String), Option<String>>>,
}

impl Specification {
    /// Where an assignment of given kind is found, as seen from a module,
    /// following the imports.
    fn find(&self, module: Option<usize>, name: &str, kind: Kind) -> Option<(usize, usize)> {
        let section = match kind {
            Kind::Type => Section::Type,
            Kind::ObjectClass => Section::Class,
        };

        self.lookup.at(module?, section, name)
    }

    fn find_class(&self, module: usize, name: &str) -> Option<&ObjectClassAssignment> {
        self.find(Some(module), name, Kind::ObjectClass)
            .map(|(m, c)| &self.modules[m].object_classes[c])
    }

    /// The name of the built-in type a type is, following references,
    /// each once.
    fn find_builtin_type_name(&self, module: usize, type_name: &str) -> Option<String> {
        let mut way: Vec<(usize, String)> = Vec::new();
        let mut passed: HashSet<(usize, String)> = HashSet::new();
        let mut module = module;
        let mut type_name = type_name.to_string();

        let found = loop {
            let key = (module, type_name.clone());

            if let Some(found) = self.builtins.borrow().get(&key) {
                break found.clone();
            }

            // A type defined by itself is no built-in type.
            if !passed.insert(key.clone()) {
                break None;
            }

            way.push(key);

            let Some((m, t)) = self.find(Some(module), &type_name, Kind::Type) else {
                // A built-in type has no lower case letters, with a few
                // exceptions that are not of interest.
                break (type_name == type_name.to_uppercase()).then_some(type_name);
            };

            module = m;

            let found = &self.modules[m].types[t].type_;

            match &found.body {
                Body::Referenced(name) | Body::Builtin(name) => type_name = name.clone(),
                _ => break Some(found.type_name()),
            }
        };

        let mut builtins = self.builtins.borrow_mut();

        for key in way {
            builtins.insert(key, found.clone());
        }

        found
    }
}

impl Classes for Specification {
    fn class(&self, module: usize, name: &str) -> Option<(usize, &ObjectClassAssignment)> {
        self.find(Some(module), name, Kind::ObjectClass)
            .map(|(m, c)| (m, &self.modules[m].object_classes[c]))
    }

    fn builtin_type_name(&self, module: usize, type_name: &str) -> Option<String> {
        self.find_builtin_type_name(module, type_name)
    }

    fn reads(&self) -> &ClassReads {
        &self.reads
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Type,
    ObjectClass,
}

/// `convert_object_identifier_value()`: a name and a value in braces are
/// two components of an object identifier, or one member of a sequence.
/// Only the type tells which.
fn convert_object_identifier_value(
    specification: &Specification,
    module: usize,
    data: Data,
    type_name: &str,
) -> Data {
    object_identifier_value(
        data,
        specification
            .find_builtin_type_name(module, type_name)
            .as_deref(),
    )
}

/// `convert_object_identifier_value()`, with the name of the built-in
/// type that the type of the value is, if it is found.
pub(crate) fn object_identifier_value(data: Data, builtin: Option<&str>) -> Data {
    let Data::Dict(members) = &data else {
        return data;
    };

    if members.len() != 1 {
        return data;
    }

    let (name, component) = &members[0];

    if name.starts_with('&')
        || matches!(
            component,
            Data::Bool(_) | Data::Float(_) | Data::List(_) | Data::Dict(_)
        )
    {
        return data;
    }

    let is_object_identifier = match builtin {
        None => matches!(component, Data::Int(_)),
        Some(builtin) => builtin == "OBJECT IDENTIFIER" || builtin == "RELATIVE-OID",
    };

    if is_object_identifier && !matches!(component, Data::None) {
        Data::List(vec![Data::Word(name.clone()), component.clone()])
    } else {
        data
    }
}

fn convert_members(specification: &Specification, module: usize, members: &mut [MemberItem]) {
    for item in members {
        match item {
            MemberItem::Member(member) => {
                convert_type(specification, module, &mut member.type_);

                if let Some((data, type_name)) = member.raw_default.take() {
                    let data =
                        convert_object_identifier_value(specification, module, data, &type_name);
                    member.default = Some(value_from_data(
                        &data,
                        Where::Value,
                        Some(&type_name),
                        false,
                    ));
                }
            }
            MemberItem::Group(group) => convert_members(specification, module, group),
            _ => {}
        }
    }
}

fn convert_type(specification: &Specification, module: usize, type_: &mut Type) {
    convert_actual_parameters(specification, module, type_);

    match &mut type_.body {
        Body::Sequence(members) | Body::Set(members) | Body::Choice(members) => {
            convert_members(specification, module, members)
        }
        Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
            convert_type(specification, module, element)
        }
        _ => {}
    }
}

/// The actual parameters of a parameterized type that are objects or
/// object sets of a class are read with the syntax of the class.
fn convert_actual_parameters(specification: &Specification, module: usize, type_: &mut Type) {
    let Body::Referenced(name) = &type_.body else {
        return;
    };

    let name = name.clone();
    let Some(actual_parameters) = type_.common.actual_parameters.as_mut() else {
        return;
    };

    let found = specification.find(Some(module), &name, Kind::Type);
    let governors: Vec<Option<String>> = match found {
        Some((m, t)) => specification.modules[m].types[t]
            .type_
            .common
            .parameters
            .as_ref()
            .map(|parameters| {
                parameters
                    .iter()
                    .map(|parameter| parameter.governor.as_ref().map(Type::type_name))
                    .collect()
            })
            .unwrap_or_default(),
        None => Vec::new(),
    };
    let parameterized_module = found.map(|(m, _)| m).unwrap_or(module);

    for (index, parameter) in actual_parameters.iter_mut().enumerate() {
        if let Value::Type(inner) = parameter {
            convert_type(specification, module, inner);
        }

        let Some(Some(governor)) = governors.get(index) else {
            continue;
        };

        let Some(class) = specification.find_class(parameterized_module, governor) else {
            continue;
        };

        let class_name = class.name.clone();

        match parameter {
            Value::List(items) => {
                let members = items
                    .iter()
                    .map(|item| match item {
                        Value::Identifier(name) => Value::Str(name.clone()),
                        other => other.clone(),
                    })
                    .collect();

                *parameter = Value::ObjectSet(members);
            }
            Value::UnresolvedObject(text) => {
                if let Some(fields) =
                    convert_object(specification, parameterized_module, &class_name, text)
                {
                    *parameter = Value::Object(fields);
                }
            }
            Value::ObjectSet(members) => {
                for member in members.iter_mut() {
                    if let Value::UnresolvedObject(text) = member {
                        if let Some(fields) =
                            convert_object(specification, parameterized_module, &class_name, text)
                        {
                            *member = Value::Object(fields);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Reads an object, as its text was found, with its class.
fn convert_object(
    specification: &Specification,
    module: usize,
    class: &str,
    text: &str,
) -> Option<Vec<ObjectField>> {
    let (module, class) = specification.class(module, class)?;
    let mut reader = Reader::new(specification);

    read_text(&format!("{{{text}}}"), |i| {
        read_object(i, &mut reader, module, class)
    })
}

/// Tells whether the name after each field of a class that is a name
/// alone is that of a class, and so whether the field is of objects or
/// of object sets, by looking it up as seen from the module of the
/// class. A name that is not found is that of a class only if it is
/// after `&Objects`, which a type can not be, as value-set fields are
/// not supported.
fn tell_fields(i: &mut Input, specification: &mut Specification) -> ModalResult<()> {
    for index in 0..specification.modules.len() {
        for c in 0..specification.modules[index].object_classes.len() {
            for f in 0..specification.modules[index].object_classes[c].fields.len() {
                let class = &specification.modules[index].object_classes[c];
                let field = &class.fields[f];
                let Some(name) = bare_reference(&field.type_) else {
                    continue;
                };

                let is_class = specification
                    .find(Some(index), &name, Kind::ObjectClass)
                    .is_some();
                let is_type = specification.find(Some(index), &name, Kind::Type).is_some();
                let is_upper = field.kind() == FieldKind::Type;

                let is_class = if is_upper {
                    if is_type || (!is_class && !is_object_class_reference(&name)) {
                        let class_name = class.name.clone();

                        return value_set_field(i, field, &class_name);
                    }

                    true
                } else {
                    is_class
                };

                if !is_class {
                    continue;
                }

                if field.unique {
                    let message = format!(
                        "Field '{}' of class '{}' is an object field, which cannot be UNIQUE",
                        field.name, class.name
                    );

                    return conversion_error_at(
                        i,
                        message,
                        field.source.offset.unwrap_or_default(),
                    );
                }

                specification.modules[index].object_classes[c].fields[f].class_name = Some(name);
            }
        }
    }

    Ok(())
}

/// `[A-Z][A-Z0-9-]*`, as the name of a class is (X.681 7.1).
fn is_object_class_reference(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
}

/// Reads again the default of each value field with the type of the
/// field, and of each object field and object-set field with its class,
/// which were read without them.
fn read_defaults(i: &mut Input, specification: &mut Specification) {
    let mut defaults = Vec::new();

    for (index, module) in specification.modules.iter().enumerate() {
        for (c, class) in module.object_classes.iter().enumerate() {
            for (f, field) in class.fields.iter().enumerate() {
                if !matches!(
                    field.kind(),
                    FieldKind::Value | FieldKind::Object | FieldKind::ObjectSet
                ) {
                    continue;
                }

                let Some(offset) = field.source.default_offset else {
                    continue;
                };

                let mut reader = Reader::new(specification);

                // A value is read with the type of its field, as a value
                // setting is.
                if let Some(default) =
                    read_at(i, offset, |i| read_setting(i, &mut reader, index, field))
                {
                    defaults.push((index, c, f, default));
                }
            }
        }
    }

    for (index, c, f, default) in defaults {
        specification.modules[index].object_classes[c].fields[f].default = Some(default);
    }
}

pub fn finish(i: &mut Input, modules: Vec<Module>) -> ModalResult<Vec<Module>> {
    let lookup = Lookup::new(&modules);
    let mut specification = Specification {
        modules,
        lookup,
        reads: ClassReads::default(),
        builtins: RefCell::new(HashMap::new()),
    };
    let count = specification.modules.len();

    tell_fields(i, &mut specification)?;
    read_defaults(i, &mut specification);

    for index in 0..count {
        // The members of the object sets.
        let sets = specification.modules[index].object_sets.clone();
        let mut converted_sets = Vec::new();

        for mut set in sets {
            let read = set.source.offset.and_then(|offset| {
                specification.class(index, &set.class_name)?;
                let mut reader = Reader::new(&specification);

                read_at(i, offset, |i| {
                    read_object_set(i, &mut reader, index, &set.class_name)
                })
            });

            if let Some(members) = read {
                set.members = members;
                converted_sets.push(set);

                continue;
            }

            for member in set.members.iter_mut() {
                if let Value::UnresolvedObject(text) = member {
                    if let Some(fields) =
                        convert_object(&specification, index, &set.class_name, text)
                    {
                        *member = Value::Object(fields);
                    }
                }
            }

            converted_sets.push(set);
        }

        specification.modules[index].object_sets = converted_sets;

        // The values and the objects.
        let raw_values = std::mem::take(&mut specification.modules[index].raw_values);
        let mut values = Vec::new();
        let mut objects = Vec::new();

        for raw in raw_values {
            let mut data = raw.value;

            // An object in braces is read again with its class.
            let read = raw.source.offset.and_then(|offset| {
                let (module, class) = specification.class(index, &raw.type_name)?;
                let mut reader = Reader::new(&specification);

                read_at(i, offset, |i| read_object(i, &mut reader, module, class))
            });

            if let Some(fields) = read {
                data = RawData::Fields(fields);
            }

            if let RawData::DefinedSyntax(text) = &data {
                let is_class_name = is_object_class_name(&raw.type_name)
                    && specification
                        .find(Some(index), &raw.type_name, Kind::Type)
                        .is_none();

                if is_class_name {
                    if let Some(fields) =
                        convert_object(&specification, index, &raw.type_name, text)
                    {
                        data = RawData::Fields(fields);
                    }
                } else {
                    data = RawData::Data(convert_value_text(&format!("{{{text}}}")));
                }
            }

            // An object of a class given with actual parameters, as
            // `p PC{INTEGER} ::= { ... }`, that its class does not read:
            // its text, as of an object.
            if raw.actual_parameters.is_some()
                && !matches!(data, RawData::Fields(_))
                && let Some(offset) = raw.source.offset
                && specification
                    .find(Some(index), &raw.type_name, Kind::ObjectClass)
                    .is_some()
                && specification
                    .find(Some(index), &raw.type_name, Kind::Type)
                    .is_none()
                && let Some(text) = read_at(i, offset, braced_text)
            {
                data = RawData::DefinedSyntax(text);
            }

            if let RawData::Data(value) = data {
                data = RawData::Data(convert_object_identifier_value(
                    &specification,
                    index,
                    value,
                    &raw.type_name,
                ));
            }

            let is_object = match &data {
                RawData::Fields(_) | RawData::DefinedSyntax(_) => true,
                RawData::Data(value) => {
                    let identifier_like = match value {
                        Data::None => true,
                        Data::Word(word) => is_identifier(word),
                        _ => false,
                    };

                    identifier_like
                        && specification
                            .find(Some(index), &raw.type_name, Kind::ObjectClass)
                            .is_some()
                }
            };

            if is_object {
                let object = match data {
                    RawData::Fields(fields) => Value::Object(fields),
                    RawData::DefinedSyntax(text) => Value::UnresolvedObject(text),
                    RawData::Data(Data::None) => Value::UnsupportedValue,
                    RawData::Data(Data::Word(word)) => Value::Identifier(word),
                    RawData::Data(_) => Value::UnsupportedValue,
                };

                objects.push(ObjectAssignment {
                    parameters: raw.parameters,
                    actual_parameters: raw.actual_parameters,
                    name: raw.name,
                    class_name: raw.type_name,
                    object,
                    location: raw.location,
                    pragmas: raw.pragmas,
                    source: raw.source,
                });
            } else {
                let RawData::Data(value) = data else {
                    continue;
                };

                values.push(ValueAssignment {
                    name: raw.name,
                    value: value_from_data(&value, Where::Value, Some(&raw.type_name), false),
                    type_: raw.type_name,
                    location: raw.location,
                    pragmas: raw.pragmas,
                    source: Source {
                        type_: raw.source.type_,
                        parameterized: raw.source.parameterized,
                        ..Source::default()
                    },
                });
            }
        }

        specification.modules[index].values = values;
        specification.modules[index].objects = objects;

        // The default values of members.
        let mut types = specification.modules[index].types.clone();

        for assignment in types.iter_mut() {
            convert_type(&specification, index, &mut assignment.type_);
        }

        specification.modules[index].types = types;
    }

    Ok(specification.modules)
}
