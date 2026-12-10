// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! How many bytes a part of a syntax tree takes on the heap, as near as
//! can be told without the allocator: each block it allocates, a string,
//! the buffer of a list or a box, as an allocator rounds it, with what is
//! in it. What a limit of the compiler counts by is so the memory it
//! guards, whatever the nodes are: a member with a large default weighs
//! what its default does, and one of a constraint `(0..255)` far less than
//! one of `WITH COMPONENTS`. To it is added what the compiler makes of a
//! member, of a named item and of a component of `WITH COMPONENTS` after
//! it is copied, as it is resolved and its constraints worked out, which
//! was measured: so the weight of a member is within a tenth of the
//! memory it comes to, of members of every kind (A3 of review 7).

/// What the compiler makes of a member once it is copied, beyond its
/// blocks.
const MEMBER: usize = 384;

/// What it makes of an item of an `ENUMERATED`, a named number or a
/// named bit.
const NAMED: usize = 128;

/// What it makes of a component of `WITH COMPONENTS`.
const COMPONENT: usize = 256;

use std::mem::size_of;

use crate::ast::{
    Body, Common, ComponentConstraint, Constraint, Element, ElementConstraint, ElementSet,
    EnumItem, Member, MemberItem, NamedConstraint, NamedNumber, ObjectField, Parameter, Tag, Type,
    Value,
};
use crate::data::Data;

/// What an allocator takes for a block of `bytes`: a header and the block
/// rounded to 16 bytes, 32 at least, as the allocator of glibc does.
fn block(bytes: usize) -> usize {
    match bytes {
        0 => 0,
        _ => (bytes + 8).div_ceil(16).max(2) * 16,
    }
}

fn text(text: &str) -> usize {
    block(text.len())
}

fn optional_text(value: &Option<String>) -> usize {
    value.as_deref().map_or(0, text)
}

/// The block of a list of `T`, and what each of them holds.
fn list<T>(items: &[T], each: impl Fn(&T) -> usize) -> usize {
    block(std::mem::size_of_val(items)) + items.iter().map(each).sum::<usize>()
}

/// The block of a box of `T`, and what it holds.
fn boxed<T>(held: usize) -> usize {
    block(size_of::<T>()) + held
}

/// What a value holds on the heap.
pub(crate) fn of_value(value: &Value) -> usize {
    match value {
        Value::Number(number) => text(number.as_str()),
        Value::Str(name)
        | Value::Identifier(name)
        | Value::BinaryString(name)
        | Value::HexString(name)
        | Value::UnresolvedObject(name) => text(name),
        Value::List(values) | Value::ObjectSet(values) => values_of(values),
        Value::NamedValue(name, value) => text(name) + boxed::<Value>(of_value(value)),
        Value::TypedValue(typed) => {
            boxed::<(String, Type, Value)>(text(&typed.0) + of_type(&typed.1) + of_value(&typed.2))
        }
        Value::SequenceValue(members) => {
            list(members, |(name, value)| text(name) + of_value(value))
        }
        Value::Excluded(value) => boxed::<Value>(of_value(value)),
        Value::Range(low, high) => boxed::<Value>(of_value(low)) + boxed::<Value>(of_value(high)),
        Value::Type(type_) => boxed::<Type>(of_type(type_)),
        Value::Component(component) => boxed::<ComponentConstraint>(
            text(&component.name)
                + optional_text(&component.presence)
                + of_element_constraint(&component.constraint),
        ),
        Value::Element(element) => boxed::<ElementConstraint>(of_element_constraint(element)),
        Value::Object(fields) => list(fields, |field: &ObjectField| {
            text(&field.name) + of_value(&field.setting)
        }),
        Value::Bool(_)
        | Value::Null
        | Value::PlusInfinity
        | Value::MinusInfinity
        | Value::NotANumber
        | Value::UnsupportedValue
        | Value::Min
        | Value::Max
        | Value::ExtensionMarker => 0,
    }
}

fn values_of(values: &[Value]) -> usize {
    list(values, of_value)
}

fn optional_values(values: &Option<Vec<Value>>) -> usize {
    values.as_deref().map_or(0, values_of)
}

fn of_data(data: &Data) -> usize {
    match data {
        Data::Int(name) | Data::Word(name) | Data::CString(name) => text(name),
        Data::List(items) => list(items, of_data),
        Data::Pair(name, item) => text(name) + boxed::<Data>(of_data(item)),
        Data::Dict(items) => list(items, |(name, item)| text(name) + of_data(item)),
        Data::None | Data::Bool(_) | Data::Float(_) => 0,
    }
}

fn of_element_constraint(constraint: &ElementConstraint) -> usize {
    optional_values(&constraint.size)
        + optional_values(&constraint.restricted_to)
        + optional_values(&constraint.permitted_alphabet)
        + optional_values(&constraint.with_components)
        + optional_values(&constraint.with_component)
        + optional_values(&constraint.single_values)
        + constraint
            .containing
            .as_ref()
            .map_or(0, |type_| boxed::<Type>(of_type(type_)))
}

fn of_tag(tag: &Tag) -> usize {
    of_value(&tag.number) + optional_text(&tag.tag_class) + optional_text(&tag.mode)
}

fn of_named_number(number: &NamedNumber) -> usize {
    NAMED + text(&number.name) + of_value(&number.number)
}

fn of_table(object_set: &str, component_ids: &Option<Vec<String>>) -> usize {
    text(object_set)
        + component_ids
            .as_deref()
            .map_or(0, |ids| list(ids, |id| text(id)))
}

fn of_constraints(constraints: &Option<Vec<Constraint>>) -> usize {
    constraints
        .as_deref()
        .map_or(0, |constraints| list(constraints, of_constraint))
}

fn of_common(common: &Common) -> usize {
    common.tag.as_ref().map_or(0, of_tag)
        + optional_values(&common.size)
        + optional_values(&common.restricted_to)
        + optional_values(&common.permitted_alphabet)
        + optional_values(&common.with_components)
        + optional_values(&common.with_component)
        + optional_values(&common.single_values)
        + common
            .real_values
            .as_deref()
            .map_or(0, |values| boxed::<Vec<Value>>(values_of(values)))
        + common
            .table
            .as_ref()
            .map_or(0, |table| of_table(&table.object_set, &table.component_ids))
        + common.parameters.as_deref().map_or(0, |parameters| {
            list(parameters, |parameter: &Parameter| {
                text(&parameter.name) + parameter.governor.as_ref().map_or(0, of_type)
            })
        })
        + optional_values(&common.actual_parameters)
        + optional_text(&common.module_name)
        + of_constraints(&common.constraints)
}

/// What a constraint holds on the heap.
pub(crate) fn of_constraint(constraint: &Constraint) -> usize {
    match constraint {
        Constraint::ElementSetSpecs {
            root, additions, ..
        } => of_element_set(root) + additions.as_ref().map_or(0, of_element_set),
        Constraint::Table(table) => of_table(&table.object_set, &table.component_ids),
        Constraint::Contents { type_, encoded_by } => {
            type_
                .as_ref()
                .map_or(0, |type_| boxed::<Type>(of_type(type_)))
                + encoded_by.as_ref().map_or(0, of_value)
        }
        Constraint::UserDefined | Constraint::Unsupported => 0,
    }
}

fn of_element_set(set: &ElementSet) -> usize {
    match set {
        ElementSet::Union(sets) | ElementSet::Intersection(sets) => list(sets, of_element_set),
        ElementSet::Except(set, exclusions) => {
            boxed::<ElementSet>(of_element_set(set))
                + boxed::<ElementSet>(of_element_set(exclusions))
        }
        ElementSet::All(exclusions) => boxed::<ElementSet>(of_element_set(exclusions)),
        ElementSet::Element(element) => of_element(element),
    }
}

fn of_element(element: &Element) -> usize {
    match element {
        Element::Value(value) | Element::Pattern(value) => of_value(value),
        Element::ContainedSubtype { type_, .. } => boxed::<Type>(of_type(type_)),
        Element::Size(constraint)
        | Element::PermittedAlphabet(constraint)
        | Element::InnerType(constraint) => boxed::<Constraint>(of_constraint(constraint)),
        Element::InnerTypes { components, .. } => {
            list(components, |component: &NamedConstraint| {
                COMPONENT
                    + text(&component.name)
                    + optional_text(&component.presence)
                    + of_constraints(&component.constraints)
            })
        }
    }
}

/// What a type holds on the heap.
pub(crate) fn of_type(type_: &Type) -> usize {
    of_common(&type_.common)
        + match &type_.body {
            Body::Builtin(name) | Body::Referenced(name) => text(name),
            Body::Integer(numbers) | Body::BitString(numbers) => numbers
                .as_deref()
                .map_or(0, |numbers| list(numbers, of_named_number)),
            Body::Enumerated(items) => list(items, |item| match item {
                EnumItem::Number(number) => of_named_number(number),
                EnumItem::ExtensionMarker => 0,
            }),
            Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => of_items(items),
            Body::SequenceOf(element, name) | Body::SetOf(element, name) => {
                boxed::<Type>(of_type(element)) + optional_text(name)
            }
            Body::AnyDefinedBy(name, alternatives) => {
                text(name)
                    + list(alternatives, |(value, type_)| {
                        of_value(value) + of_type(type_)
                    })
            }
        }
}

/// What a member holds on the heap.
pub(crate) fn of_member(member: &Member) -> usize {
    MEMBER
        + text(&member.name)
        + of_type(&member.type_)
        + member.default.as_ref().map_or(0, of_value)
        + member
            .raw_default
            .as_ref()
            .map_or(0, |(data, name)| of_data(data) + text(name))
        + list(&member.pragmas, |(key, value)| text(key) + text(value))
        + optional_text(&member.source.written)
        + member
            .source
            .type_
            .as_ref()
            .map_or(0, |type_| boxed::<Type>(of_type(type_)))
}

/// What members hold on the heap, with the block of the list of them.
pub(crate) fn of_items(items: &[MemberItem]) -> usize {
    list(items, |item| match item {
        MemberItem::Member(member) => of_member(member),
        MemberItem::Group(group) => of_items(group),
        MemberItem::ComponentsOf(type_) => boxed::<Type>(of_type(type_)),
        MemberItem::ExtensionMarker => 0,
    })
}
