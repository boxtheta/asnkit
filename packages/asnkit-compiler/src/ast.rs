// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The nodes of a syntax tree. `to_tree()` gives a node in the readable
//! form (see `docs/file_formats.md`): a map with the name of its kind
//! as `kind` and its fields by name, where a field that is `None` is
//! left out and any other is there.

use serde_json::{Map, Number, Value as Json};
use std::cell::Cell;

/// What a tree is written for: a syntax tree, with the constraints as
/// they are written, or a compiled specification, with what the compiler
/// made of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    SyntaxTree,
    Compiled,
}

thread_local! {
    static FORM: Cell<Form> = const { Cell::new(Form::SyntaxTree) };
}

/// Writes trees for `form` while `write` runs.
pub fn with_form<T>(form: Form, write: impl FnOnce() -> T) -> T {
    let before = FORM.with(|cell| cell.replace(form));
    let result = write();

    FORM.with(|cell| cell.set(before));

    result
}

fn form() -> Form {
    FORM.with(Cell::get)
}

thread_local! {
    static COMPACT_VALUES: Cell<bool> = const { Cell::new(false) };
}

/// Writes each node of a tree, and each value but a number, a boolean, a
/// string and an empty list, in the compact form while `write` runs, as a
/// node that `compact::to_compact()` takes as it is: the readable form of
/// a large value or type, a map for each node, took several times what the
/// compact form does, and was held whole until it was made compact.
pub fn with_compact_values<T>(write: impl FnOnce() -> T) -> T {
    let before = COMPACT_VALUES.with(|cell| cell.replace(true));
    let result = write();

    COMPACT_VALUES.with(|cell| cell.set(before));

    result
}

/// The index of the file, the line and the column, counted from 0 for the
/// file and from 1 for the others.
pub type Location = (usize, usize, usize);

fn node(kind: &str, fields: Vec<(&str, Option<Json>)>) -> Json {
    // In the compact form at once, of what is in it in the compact form
    // already, while a compiled specification is written: the readable
    // form of a large type, held whole until it was made compact, took
    // several times what the compact form does.
    if COMPACT_VALUES.with(Cell::get) {
        let fields = fields
            .into_iter()
            .map(|(name, value)| (name, value.map(crate::compact::into_compact)))
            .collect();

        return crate::compact::compacted(crate::compact::compact_node(kind, fields));
    }

    let mut map = Map::new();
    map.insert("kind".to_string(), Json::String(kind.to_string()));

    for (name, value) in fields {
        if let Some(value) = value {
            map.insert(name.to_string(), value);
        }
    }

    Json::Object(map)
}

fn text(value: &str) -> Option<Json> {
    Some(Json::String(value.to_string()))
}

fn opt_text(value: &Option<String>) -> Option<Json> {
    value.as_deref().and_then(text)
}

fn list<T>(items: &[T], to_tree: impl Fn(&T) -> Json) -> Option<Json> {
    Some(Json::Array(items.iter().map(to_tree).collect()))
}

fn opt_list<T>(items: &Option<Vec<T>>, to_tree: impl Fn(&T) -> Json) -> Option<Json> {
    items.as_ref().and_then(|items| list(items, to_tree))
}

fn location(location: &Option<Location>) -> Option<Json> {
    location.map(|(file, line, column)| {
        Json::Array(vec![Json::from(file), Json::from(line), Json::from(column)])
    })
}

/// The pragmas of a module, an assignment, a member or a field of an
/// object class, each a key and its value, in the order they are written
/// (see `docs/file_formats.md`).
pub type Pragmas = Vec<(String, String)>;

/// The pragmas as a field: a list of pairs, left out when there are none
/// and in a compiled specification, which has none.
fn pragmas(pragmas: &Pragmas) -> Option<Json> {
    if pragmas.is_empty() || form() == Form::Compiled {
        return None;
    }

    Some(Json::Array(
        pragmas
            .iter()
            .map(|(key, value)| Json::Array(vec![text(key).unwrap(), Json::String(value.clone())]))
            .collect(),
    ))
}

/// A value, or anything else found where one is: the bound of a range,
/// an element of a constraint, an actual parameter, the setting of a
/// field of an object.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(Number),
    Bool(bool),
    /// A character string.
    Str(String),
    List(Vec<Value>),
    Identifier(String),
    BinaryString(String),
    HexString(String),
    Null,
    PlusInfinity,
    MinusInfinity,
    NotANumber,
    UnsupportedValue,
    Min,
    Max,
    ExtensionMarker,
    NamedValue(String, Box<Value>),
    /// A value of an open type, `T : v` (X.681 14.6), of which the type
    /// is known: the type as it is written, the type, as a runtime finds
    /// it, and the value. Only the compiler makes it, in a default. Boxed
    /// whole, so that a value is no larger for it.
    TypedValue(Box<(String, Type, Value)>),
    SequenceValue(Vec<(String, Value)>),
    Excluded(Box<Value>),
    Range(Box<Value>, Box<Value>),
    Type(Box<Type>),
    Component(Box<ComponentConstraint>),
    Element(Box<ElementConstraint>),
    Object(Vec<ObjectField>),
    UnresolvedObject(String),
    ObjectSet(Vec<Value>),
}

impl Value {
    pub fn int(value: i64) -> Value {
        Value::Number(Number::from(value))
    }

    pub fn to_tree(&self) -> Json {
        let simple = matches!(self, Value::Number(_) | Value::Bool(_) | Value::Str(_))
            || matches!(self, Value::List(items) if items.is_empty());

        if !simple && COMPACT_VALUES.with(Cell::get) {
            return crate::compact::compacted(self.to_compact());
        }

        match self {
            Value::Number(number) => Json::Number(number.clone()),
            Value::Bool(value) => Json::Bool(*value),
            Value::Str(value) => Json::String(value.clone()),
            Value::List(items) => Json::Array(items.iter().map(Value::to_tree).collect()),
            Value::Identifier(name) => node("Identifier", vec![("name", text(name))]),
            Value::BinaryString(bits) => node("BinaryString", vec![("bits", text(bits))]),
            Value::HexString(digits) => node("HexString", vec![("digits", text(digits))]),
            Value::Null => node("Null", vec![]),
            Value::PlusInfinity => node("PlusInfinity", vec![]),
            Value::MinusInfinity => node("MinusInfinity", vec![]),
            Value::NotANumber => node("NotANumber", vec![]),
            Value::UnsupportedValue => node("UnsupportedValue", vec![]),
            Value::Min => node("Min", vec![]),
            Value::Max => node("Max", vec![]),
            Value::ExtensionMarker => node("ExtensionMarker", vec![]),
            Value::NamedValue(name, value) => node(
                "NamedValue",
                vec![("name", text(name)), ("value", Some(value.to_tree()))],
            ),
            Value::TypedValue(typed) => node(
                "NamedValue",
                vec![
                    ("name", text(&typed.0)),
                    ("value", Some(typed.2.to_tree())),
                    ("type", Some(typed.1.to_tree())),
                ],
            ),
            Value::SequenceValue(members) => node(
                "SequenceValue",
                vec![(
                    "members",
                    list(members, |(name, value)| {
                        node(
                            "NamedValue",
                            vec![("name", text(name)), ("value", Some(value.to_tree()))],
                        )
                    }),
                )],
            ),
            Value::Excluded(value) => node("Excluded", vec![("value", Some(value.to_tree()))]),
            Value::Range(lower, upper) => node(
                "Range",
                vec![
                    ("lower", Some(lower.to_tree())),
                    ("upper", Some(upper.to_tree())),
                ],
            ),
            Value::Type(type_) => type_.to_tree(),
            Value::Component(component) => component.to_tree(),
            Value::Element(element) => element.to_tree(),
            Value::Object(fields) => node(
                "Object",
                vec![("fields", list(fields, ObjectField::to_tree))],
            ),
            Value::UnresolvedObject(source) => {
                node("UnresolvedObject", vec![("source", text(source))])
            }
            Value::ObjectSet(members) => node(
                "ObjectSet",
                vec![("members", list(members, Value::to_tree))],
            ),
        }
    }
}

impl Value {
    /// The value in the compact form, as `compact::to_compact()` makes of
    /// `to_tree()`, without the readable form of what is in it.
    pub(crate) fn to_compact(&self) -> Json {
        use crate::compact::compact_node;

        let text = |value: &str| Some(Json::String(value.to_string()));
        let list = |items: Vec<Json>| {
            let mut compact = Vec::with_capacity(items.len() + 1);

            compact.push(Json::from(0));
            compact.extend(items);

            Some(Json::Array(compact))
        };

        match self {
            Value::Number(number) => Json::Number(number.clone()),
            Value::Bool(value) => Json::Bool(*value),
            Value::Str(value) => Json::String(value.clone()),
            Value::List(items) => list(items.iter().map(Value::to_compact).collect()).unwrap(),
            Value::Identifier(name) => compact_node("Identifier", vec![("name", text(name))]),
            Value::BinaryString(bits) => compact_node("BinaryString", vec![("bits", text(bits))]),
            Value::HexString(digits) => compact_node("HexString", vec![("digits", text(digits))]),
            Value::Null => compact_node("Null", vec![]),
            Value::PlusInfinity => compact_node("PlusInfinity", vec![]),
            Value::MinusInfinity => compact_node("MinusInfinity", vec![]),
            Value::NotANumber => compact_node("NotANumber", vec![]),
            Value::UnsupportedValue => compact_node("UnsupportedValue", vec![]),
            Value::Min => compact_node("Min", vec![]),
            Value::Max => compact_node("Max", vec![]),
            Value::ExtensionMarker => compact_node("ExtensionMarker", vec![]),
            Value::NamedValue(name, value) => compact_node(
                "NamedValue",
                vec![("name", text(name)), ("value", Some(value.to_compact()))],
            ),
            Value::TypedValue(typed) => compact_node(
                "NamedValue",
                vec![
                    ("name", text(&typed.0)),
                    ("value", Some(typed.2.to_compact())),
                    (
                        "type",
                        Some(crate::compact::into_compact(typed.1.to_tree())),
                    ),
                ],
            ),
            Value::SequenceValue(members) => compact_node(
                "SequenceValue",
                vec![(
                    "members",
                    list(
                        members
                            .iter()
                            .map(|(name, value)| {
                                compact_node(
                                    "NamedValue",
                                    vec![("name", text(name)), ("value", Some(value.to_compact()))],
                                )
                            })
                            .collect(),
                    ),
                )],
            ),
            Value::Excluded(value) => {
                compact_node("Excluded", vec![("value", Some(value.to_compact()))])
            }
            Value::Range(lower, upper) => compact_node(
                "Range",
                vec![
                    ("lower", Some(lower.to_compact())),
                    ("upper", Some(upper.to_compact())),
                ],
            ),
            Value::Type(type_) => crate::compact::into_compact(type_.to_tree()),
            Value::Component(component) => crate::compact::into_compact(component.to_tree()),
            Value::Element(element) => crate::compact::into_compact(element.to_tree()),
            Value::Object(fields) => compact_node(
                "Object",
                vec![(
                    "fields",
                    list(
                        fields
                            .iter()
                            .map(|field| crate::compact::into_compact(field.to_tree()))
                            .collect(),
                    ),
                )],
            ),
            Value::UnresolvedObject(source) => {
                compact_node("UnresolvedObject", vec![("source", text(source))])
            }
            Value::ObjectSet(members) => compact_node(
                "ObjectSet",
                vec![(
                    "members",
                    list(members.iter().map(Value::to_compact).collect()),
                )],
            ),
        }
    }
}

/// Where the parser found something, which it reads again once all
/// modules are parsed, and what it found of it that the syntax tree does
/// not have. It is not part of the tree: `to_tree()` leaves it out, and
/// two nodes that differ only in it are equal. What is made other than
/// by the parser has `Source::default()`.
#[derive(Debug, Clone, Default)]
pub struct Source {
    /// Of a member taken in by `COMPONENTS OF` from another module, that
    /// module, in which the names in it are looked up (X.680 25.5).
    pub(crate) module: Option<usize>,
    /// Where it is: the name of a field of a class, the brace that opens
    /// the members of an object set, a value in braces.
    pub(crate) offset: Option<usize>,
    /// Where the value after `DEFAULT` of a field of a class is.
    pub(crate) default_offset: Option<usize>,
    /// The type of a value assignment, as it is written, of which the
    /// syntax tree has the name alone.
    pub(crate) type_: Option<Box<Type>>,
    /// Whether a value assignment is parameterized, which the syntax
    /// tree does not tell.
    pub(crate) parameterized: bool,
    /// Of a member, whether `COMPONENTS OF` took it in, which does not keep
    /// automatic tagging from the list it is taken into (X.680 25.4 NOTE).
    pub(crate) taken_in: bool,
    /// Of a member, whether its tag was given it by automatic tagging, and
    /// not written, which a copy of it taken in keeps (25.10 NOTE 2, NOTE
    /// 3), but where automatic tagging of the list it is taken into gives
    /// it another (25.8).
    pub(crate) automatic: bool,
    /// Of a member, whether its type was written as a dummy parameter, of
    /// which a tag is explicit (X.680 31.2.7 c) once the type is given its
    /// actual parameters.
    pub(crate) dummy_typed: bool,
    /// The value of a value assignment or of a `DEFAULT` of a member, as
    /// it is written, of which the tree may have an `UnsupportedValue`.
    pub(crate) written: Option<String>,
}

impl PartialEq for Source {
    /// Always: where a node was written does not tell it from another.
    fn eq(&self, _: &Source) -> bool {
        true
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectField {
    pub name: String,
    pub setting: Value,
}

impl ObjectField {
    /// A field of an object and its setting.
    pub fn new(name: String, setting: Value) -> ObjectField {
        ObjectField { name, setting }
    }

    pub fn to_tree(&self) -> Json {
        node(
            "ObjectField",
            vec![
                ("name", text(&self.name)),
                ("setting", Some(self.setting.to_tree())),
            ],
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub number: Value,
    pub tag_class: Option<String>,
    pub mode: Option<String>,
}

impl Tag {
    pub fn to_tree(&self) -> Json {
        node(
            "Tag",
            vec![
                ("number", Some(self.number.to_tree())),
                ("tag_class", opt_text(&self.tag_class)),
                ("mode", opt_text(&self.mode)),
            ],
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NamedNumber {
    pub name: String,
    pub number: Value,
    /// Where its name is written, to tell it in a message.
    pub(crate) location: Placed,
}

/// Where something is written, which is not part of the tree: two nodes
/// that differ only in it are equal.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Placed(pub(crate) Option<Location>);

impl PartialEq for Placed {
    /// Always: where a node was written does not tell it from another.
    fn eq(&self, _: &Placed) -> bool {
        true
    }
}

impl NamedNumber {
    /// A named number, a named bit or an item of an enumeration, of no
    /// place.
    pub fn new(name: String, number: Value) -> NamedNumber {
        NamedNumber {
            name,
            number,
            location: Placed::default(),
        }
    }

    pub fn to_tree(&self) -> Json {
        node(
            "NamedNumber",
            vec![
                ("name", text(&self.name)),
                ("number", Some(self.number.to_tree())),
            ],
        )
    }
}

/// The categories of the JER encoding instructions, each of which a type
/// has one of at most (X.697 9.1, 9.7, 9.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JerCategory {
    Array,
    Base64,
    Name,
    Object,
    Text,
    Unwrapped,
}

impl JerCategory {
    /// The keyword the instruction is written with.
    pub fn keyword(self) -> &'static str {
        match self {
            JerCategory::Array => "ARRAY",
            JerCategory::Base64 => "BASE64",
            JerCategory::Name => "NAME",
            JerCategory::Object => "OBJECT",
            JerCategory::Text => "TEXT",
            JerCategory::Unwrapped => "UNWRAPPED",
        }
    }
}

/// What NAME and TEXT make a name or a text of: a string, or a keyword
/// that tells how the case of the identifier is changed, as `UPPERCASED`
/// (X.697 16.1.1, 18.1.1).
#[derive(Debug, Clone, PartialEq)]
pub enum NewName {
    Text(String),
    Keyword(String),
}

impl NewName {
    fn fields(&self) -> [(&'static str, Option<Json>); 2] {
        match self {
            NewName::Text(value) => [("text", text(value)), ("keyword", None)],
            NewName::Keyword(keyword) => [("text", None), ("keyword", text(keyword))],
        }
    }
}

/// An item of the list of a TEXT instruction: an identifier of an item of
/// the enumeration, or `ALL` if there is none, and what it is written as
/// (X.697 18.1.1).
#[derive(Debug, Clone, PartialEq)]
pub struct TextChange {
    pub identifier: Option<String>,
    pub to: NewName,
}

/// A JER encoding instruction, as written (X.697 9.1).
#[derive(Debug, Clone, PartialEq)]
pub struct JerInstruction {
    pub category: JerCategory,
    /// If it is a negating instruction, `NOT ...` (X.697 13.2).
    pub negated: bool,
    /// The new name of `NAME AS`.
    pub name: Option<NewName>,
    /// The list of `TEXT`.
    pub changes: Vec<TextChange>,
    pub location: Option<Location>,
}

impl JerInstruction {
    pub fn to_tree(&self) -> Json {
        let [(_, name_text), (_, name_keyword)] = match &self.name {
            Some(name) => name.fields(),
            None => [("text", None), ("keyword", None)],
        };

        node(
            "JerInstruction",
            vec![
                ("instruction", text(self.category.keyword())),
                ("negated", Some(Json::Bool(self.negated))),
                ("name", name_text),
                ("keyword", name_keyword),
                (
                    "changes",
                    match self.changes.is_empty() {
                        true => None,
                        false => list(&self.changes, |change| {
                            let mut fields = vec![("identifier", opt_text(&change.identifier))];

                            fields.extend(change.to.fields());
                            node("JerTextChange", fields)
                        }),
                    },
                ),
                ("location", location(&self.location)),
            ],
        )
    }
}

/// What a targeted JER encoding instruction is assigned to (X.697 12).
#[derive(Debug, Clone, PartialEq)]
pub enum JerTarget {
    /// `ALL`: the types of the type assignments of the module (12.2).
    All,
    /// A built-in type, as `SET OF`: all of them written in the module
    /// (12.3).
    Builtin(String),
    /// `ALL IMPORTS FROM` a module: the types imported from it (12.4).
    ImportsFrom(String),
}

/// An instruction of a JER encoding control section and its targets
/// (X.697 11.1).
#[derive(Debug, Clone, PartialEq)]
pub struct TargetedInstruction {
    pub instruction: JerInstruction,
    pub targets: Vec<JerTarget>,
}

impl TargetedInstruction {
    pub fn to_tree(&self) -> Json {
        let names = |imports: bool| -> Vec<String> {
            self.targets
                .iter()
                .filter_map(|target| match (target, imports) {
                    (JerTarget::All, false) => Some("ALL".to_string()),
                    (JerTarget::Builtin(name), false) => Some(name.clone()),
                    (JerTarget::ImportsFrom(module), true) => Some(module.clone()),
                    _ => None,
                })
                .collect()
        };

        node(
            "JerTargetedInstruction",
            vec![
                ("instruction", Some(self.instruction.to_tree())),
                (
                    "targets",
                    list(&names(false), |name| Json::String(name.clone())),
                ),
                (
                    "imports_from",
                    list(&names(true), |name| Json::String(name.clone())),
                ),
            ],
        )
    }
}

/// The final JER encoding instructions of a type, as a compiled
/// specification has them (X.697 6.6, 13).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JerFinal {
    /// UNWRAPPED, with the kinds of JSON values each alternative is
    /// written as, in the order of the members, as bits: 1 null, 2 a
    /// boolean, 4 a number, 8 a string, 16 an array, 32 an object.
    pub unwrapped: Option<Vec<u8>>,
    pub object: bool,
    pub array: bool,
    pub base64: bool,
    /// The name of the member of the type, of NAME.
    pub name: Option<String>,
    /// What each item of the enumeration is written as, in their order,
    /// of TEXT.
    pub text: Option<Vec<String>>,
}

impl JerFinal {
    pub fn to_tree(&self) -> Json {
        node(
            "JerInstructions",
            vec![
                (
                    "unwrapped",
                    self.unwrapped
                        .as_ref()
                        .and_then(|kinds| list(kinds, |kind| Json::from(*kind))),
                ),
                ("object", Some(Json::Bool(self.object))),
                ("array", Some(Json::Bool(self.array))),
                ("base64", Some(Json::Bool(self.base64))),
                ("name", opt_text(&self.name)),
                (
                    "text",
                    opt_list(&self.text, |value| Json::String(value.clone())),
                ),
            ],
        )
    }
}

/// The constraints any type has, and what a parameterized type is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Common {
    pub tag: Option<Tag>,
    pub size: Option<Vec<Value>>,
    pub restricted_to: Option<Vec<Value>>,
    pub permitted_alphabet: Option<Vec<Value>>,
    pub with_components: Option<Vec<Value>>,
    pub with_component: Option<Vec<Value>>,
    pub table: Option<TableConstraint>,
    pub parameters: Option<Vec<Parameter>>,
    pub actual_parameters: Option<Vec<Value>>,
    pub module_name: Option<String>,
    /// The constraints as they are written, each applied to the type with
    /// those before it (X.680 49.1, 50.11). Only in a syntax tree: a compiled
    /// specification has what the compiler made of them in the fields
    /// above.
    pub constraints: Option<Vec<Constraint>>,
    /// The single values a restricted character string type is
    /// constrained to, of a compiled specification (version 2.2).
    pub single_values: Option<Vec<Value>>,
    /// The values a REAL may have, as the compiler works them out, of a
    /// compiled specification (version 2.2), for the schemas. Boxed, as
    /// few types have them and every type has the field.
    pub real_values: Option<Box<Vec<Value>>>,
    /// The JER encoding instructions of the type, boxed, as few types have
    /// them and every type has the field.
    pub encoding: Option<Box<Encoding>>,
}

/// The JER encoding instructions of a type.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Encoding {
    /// Those of the encoding prefixes of the type, as written, the
    /// outermost first (X.680 31.3, X.697 10). Only in a syntax tree
    /// (version 1.3).
    pub prefixes: Vec<JerInstruction>,
    /// Those assigned to the type, in the order they are (X.697 13.1): of
    /// the imports, of the encoding control section, and of the prefixes,
    /// the innermost first. Only while the compiler works.
    pub(crate) assigned: Vec<JerInstruction>,
    /// The final ones, of a compiled specification (version 3.0).
    pub jer: Option<JerFinal>,
}

impl Common {
    /// The JER encoding instructions of the type, made if it has none.
    pub(crate) fn encoding_mut(&mut self) -> &mut Encoding {
        self.encoding.get_or_insert_with(Box::default)
    }

    /// The JER encoding instructions assigned to the type.
    pub(crate) fn jer_assigned(&self) -> &[JerInstruction] {
        self.encoding
            .as_ref()
            .map(|encoding| encoding.assigned.as_slice())
            .unwrap_or_default()
    }

    /// Drops what is left of the JER encoding instructions if it is
    /// nothing.
    pub(crate) fn tidy_encoding(&mut self) {
        if self.encoding.as_deref() == Some(&Encoding::default()) {
            self.encoding = None;
        }
    }
}

impl Common {
    fn fields(&self) -> Vec<(&'static str, Option<Json>)> {
        if form() == Form::SyntaxTree {
            return vec![
                ("tag", self.tag.as_ref().map(Tag::to_tree)),
                ("parameters", opt_list(&self.parameters, Parameter::to_tree)),
                (
                    "actual_parameters",
                    opt_list(&self.actual_parameters, Value::to_tree),
                ),
                ("module_name", opt_text(&self.module_name)),
                (
                    "constraints",
                    opt_list(&self.constraints, Constraint::to_tree),
                ),
                (
                    "encoding_prefixes",
                    self.encoding
                        .as_ref()
                        .filter(|encoding| !encoding.prefixes.is_empty())
                        .and_then(|encoding| list(&encoding.prefixes, JerInstruction::to_tree)),
                ),
            ];
        }

        vec![
            ("tag", self.tag.as_ref().map(Tag::to_tree)),
            ("size", opt_list(&self.size, Value::to_tree)),
            (
                "restricted_to",
                opt_list(&self.restricted_to, Value::to_tree),
            ),
            (
                "permitted_alphabet",
                opt_list(&self.permitted_alphabet, Value::to_tree),
            ),
            (
                "with_components",
                opt_list(&self.with_components, Value::to_tree),
            ),
            (
                "with_component",
                opt_list(&self.with_component, Value::to_tree),
            ),
            ("table", self.table.as_ref().map(TableConstraint::to_tree)),
            ("parameters", opt_list(&self.parameters, Parameter::to_tree)),
            (
                "actual_parameters",
                opt_list(&self.actual_parameters, Value::to_tree),
            ),
            ("module_name", opt_text(&self.module_name)),
            (
                "single_values",
                opt_list(&self.single_values, Value::to_tree),
            ),
            (
                "real_values",
                self.real_values
                    .as_ref()
                    .and_then(|values| list(values, Value::to_tree)),
            ),
            (
                "jer",
                self.encoding
                    .as_ref()
                    .and_then(|encoding| encoding.jer.as_ref())
                    .map(JerFinal::to_tree),
            ),
        ]
    }
}

/// A constraint, as written in parentheses after a type (X.680 49.6).
#[derive(Debug, Clone, PartialEq)]
pub enum Constraint {
    /// Sets of values: the root, and if it is extensible, the additions.
    ElementSetSpecs {
        root: ElementSet,
        extensible: bool,
        additions: Option<ElementSet>,
    },
    /// `{ObjectSet}` or `{ObjectSet}{@component}` (X.682 10).
    Table(TableConstraint),
    /// `CONTAINING Type` and `ENCODED BY value` (X.682 11).
    Contents {
        type_: Option<Box<Type>>,
        encoded_by: Option<Value>,
    },
    /// `CONSTRAINED BY { ... }` (X.682 9).
    UserDefined,
    /// A table constraint of a set of objects that is not given by name,
    /// which is not supported.
    Unsupported,
}

impl Constraint {
    pub fn to_tree(&self) -> Json {
        match self {
            Constraint::ElementSetSpecs {
                root,
                extensible,
                additions,
            } => node(
                "ElementSetSpecs",
                vec![
                    ("root", Some(root.to_tree())),
                    ("extensible", Some(Json::Bool(*extensible))),
                    ("additions", additions.as_ref().map(ElementSet::to_tree)),
                ],
            ),
            Constraint::Table(table) => table.to_tree(),
            Constraint::Contents { type_, encoded_by } => node(
                "ContentsConstraint",
                vec![
                    ("type", type_.as_ref().map(|type_| type_.to_tree())),
                    ("encoded_by", encoded_by.as_ref().map(Value::to_tree)),
                ],
            ),
            Constraint::UserDefined => node("UserDefinedConstraint", vec![]),
            Constraint::Unsupported => node("UnsupportedConstraint", vec![]),
        }
    }
}

/// A set of values of a constraint (X.680 50).
#[derive(Debug, Clone, PartialEq)]
pub enum ElementSet {
    Union(Vec<ElementSet>),
    Intersection(Vec<ElementSet>),
    /// The values of the first set but those of the second.
    Except(Box<ElementSet>, Box<ElementSet>),
    /// `ALL EXCEPT` the values of a set.
    All(Box<ElementSet>),
    Element(Element),
}

impl ElementSet {
    pub fn to_tree(&self) -> Json {
        match self {
            ElementSet::Union(sets) => {
                node("Union", vec![("elements", list(sets, ElementSet::to_tree))])
            }
            ElementSet::Intersection(sets) => node(
                "Intersection",
                vec![("elements", list(sets, ElementSet::to_tree))],
            ),
            ElementSet::Except(set, exclusions) => node(
                "Except",
                vec![
                    ("elements", Some(set.to_tree())),
                    ("exclusions", Some(exclusions.to_tree())),
                ],
            ),
            ElementSet::All(exclusions) => {
                node("All", vec![("exclusions", Some(exclusions.to_tree()))])
            }
            ElementSet::Element(element) => element.to_tree(),
        }
    }
}

/// An element of a set of values of a constraint (X.680 51).
#[derive(Debug, Clone, PartialEq)]
pub enum Element {
    /// A single value, or a range as a `Range` value.
    Value(Value),
    /// A contained subtype, with `INCLUDES` or not.
    ContainedSubtype {
        type_: Box<Type>,
        includes: bool,
    },
    Size(Box<Constraint>),
    PermittedAlphabet(Box<Constraint>),
    Pattern(Value),
    /// `WITH COMPONENT`.
    InnerType(Box<Constraint>),
    /// `WITH COMPONENTS`, of which a partial one starts with `...`.
    InnerTypes {
        partial: bool,
        components: Vec<NamedConstraint>,
    },
}

impl Element {
    pub fn to_tree(&self) -> Json {
        match self {
            Element::Value(value) => value.to_tree(),
            Element::ContainedSubtype { type_, includes } => node(
                "ContainedSubtype",
                vec![
                    ("type", Some(type_.to_tree())),
                    ("includes", Some(Json::Bool(*includes))),
                ],
            ),
            Element::Size(constraint) => node(
                "SizeConstraint",
                vec![("constraint", Some(constraint.to_tree()))],
            ),
            Element::PermittedAlphabet(constraint) => node(
                "PermittedAlphabet",
                vec![("constraint", Some(constraint.to_tree()))],
            ),
            Element::Pattern(value) => {
                node("PatternConstraint", vec![("value", Some(value.to_tree()))])
            }
            Element::InnerType(constraint) => node(
                "InnerTypeConstraint",
                vec![("constraint", Some(constraint.to_tree()))],
            ),
            Element::InnerTypes {
                partial,
                components,
            } => node(
                "InnerTypeConstraints",
                vec![
                    ("partial", Some(Json::Bool(*partial))),
                    ("components", list(components, NamedConstraint::to_tree)),
                ],
            ),
        }
    }
}

/// A component in `WITH COMPONENTS`, with its constraints, each applied
/// with those before it, and its presence.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedConstraint {
    pub name: String,
    pub constraints: Option<Vec<Constraint>>,
    pub presence: Option<String>,
}

impl NamedConstraint {
    pub fn to_tree(&self) -> Json {
        node(
            "NamedConstraint",
            vec![
                ("name", text(&self.name)),
                (
                    "constraints",
                    opt_list(&self.constraints, Constraint::to_tree),
                ),
                ("presence", opt_text(&self.presence)),
            ],
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TableConstraint {
    pub object_set: String,
    pub component_ids: Option<Vec<String>>,
}

impl TableConstraint {
    pub fn to_tree(&self) -> Json {
        node(
            "TableConstraint",
            vec![
                ("object_set", text(&self.object_set)),
                (
                    "component_ids",
                    opt_list(&self.component_ids, |id| Json::String(id.clone())),
                ),
            ],
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub name: String,
    pub governor: Option<Type>,
}

impl Parameter {
    pub fn to_tree(&self) -> Json {
        node(
            "Parameter",
            vec![
                ("name", text(&self.name)),
                ("governor", self.governor.as_ref().map(Type::to_tree)),
            ],
        )
    }
}

/// The constraints of the elements of a `SEQUENCE OF` in `WITH
/// COMPONENT`, and of a component in `WITH COMPONENTS`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ElementConstraint {
    pub size: Option<Vec<Value>>,
    pub restricted_to: Option<Vec<Value>>,
    pub permitted_alphabet: Option<Vec<Value>>,
    pub with_components: Option<Vec<Value>>,
    pub with_component: Option<Vec<Value>>,
    pub containing: Option<Box<Type>>,
    /// The single values of a restricted character string type, as
    /// `Common::single_values`.
    pub single_values: Option<Vec<Value>>,
}

impl ElementConstraint {
    fn fields(&self) -> Vec<(&'static str, Option<Json>)> {
        vec![
            ("size", opt_list(&self.size, Value::to_tree)),
            (
                "restricted_to",
                opt_list(&self.restricted_to, Value::to_tree),
            ),
            (
                "permitted_alphabet",
                opt_list(&self.permitted_alphabet, Value::to_tree),
            ),
            (
                "with_components",
                opt_list(&self.with_components, Value::to_tree),
            ),
            (
                "with_component",
                opt_list(&self.with_component, Value::to_tree),
            ),
            ("containing", self.containing.as_ref().map(|t| t.to_tree())),
            (
                "single_values",
                opt_list(&self.single_values, Value::to_tree),
            ),
        ]
    }

    pub fn to_tree(&self) -> Json {
        node("ElementConstraint", self.fields())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ComponentConstraint {
    pub name: String,
    pub presence: Option<String>,
    pub constraint: ElementConstraint,
}

impl ComponentConstraint {
    pub fn to_tree(&self) -> Json {
        let mut fields = vec![
            ("name", text(&self.name)),
            ("presence", opt_text(&self.presence)),
        ];
        fields.extend(self.constraint.fields());

        node("ComponentConstraint", fields)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Builtin(String),
    Referenced(String),
    Integer(Option<Vec<NamedNumber>>),
    BitString(Option<Vec<NamedNumber>>),
    Enumerated(Vec<EnumItem>),
    Sequence(Vec<MemberItem>),
    Set(Vec<MemberItem>),
    Choice(Vec<MemberItem>),
    SequenceOf(Box<Type>, Option<String>),
    SetOf(Box<Type>, Option<String>),
    AnyDefinedBy(String, Vec<(Value, Type)>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum EnumItem {
    Number(NamedNumber),
    ExtensionMarker,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MemberItem {
    Member(Member),
    /// `COMPONENTS OF` a type, by its name, with the actual parameters it
    /// is given.
    ComponentsOf(Box<Type>),
    ExtensionMarker,
    Group(Vec<MemberItem>),
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct Type {
    pub body: Body,
    pub common: Common,
    /// The enumeration the parser read, if the type is one with an item
    /// numbered by reference, to be numbered again once all is parsed.
    pub(crate) numbering: Numbering,
}

/// What the parser read of an enumeration with an item numbered by
/// reference, which this node, and every copy of it, is: the items are
/// numbered again by it, and by nothing else that looks the same; or of a
/// type given for a dummy parameter that `COMPONENTS OF` names, the name
/// of that dummy, as a message tells it. It is not part of the tree, and
/// two nodes that differ only in it are equal.
#[derive(Debug, Clone, Default)]
pub(crate) struct Numbering(pub(crate) Option<std::sync::Arc<Note>>);

/// What `Numbering` holds.
#[derive(Debug)]
pub(crate) enum Note {
    Enumeration(std::sync::Arc<crate::grammar::Enumeration>),
    GivenFor(String),
}

impl Numbering {
    /// The enumeration it is of, if it is one.
    pub(crate) fn enumeration(&self) -> Option<&std::sync::Arc<crate::grammar::Enumeration>> {
        match self.0.as_deref() {
            Some(Note::Enumeration(enumeration)) => Some(enumeration),
            _ => None,
        }
    }

    /// The dummy parameter the type was given for, if it was.
    pub(crate) fn given_for(&self) -> Option<&str> {
        match self.0.as_deref() {
            Some(Note::GivenFor(dummy)) => Some(dummy),
            _ => None,
        }
    }
}

impl PartialEq for Numbering {
    /// Always: how a node was numbered does not tell it from another.
    fn eq(&self, _: &Numbering) -> bool {
        true
    }
}

impl Type {
    /// The name of the type as the Python parser gives it.
    pub fn type_name(&self) -> String {
        match &self.body {
            Body::Builtin(name) | Body::Referenced(name) => name.clone(),
            Body::Integer(_) => "INTEGER".to_string(),
            Body::BitString(_) => "BIT STRING".to_string(),
            Body::Enumerated(_) => "ENUMERATED".to_string(),
            Body::Sequence(_) => "SEQUENCE".to_string(),
            Body::Set(_) => "SET".to_string(),
            Body::Choice(_) => "CHOICE".to_string(),
            Body::SequenceOf(..) => "SEQUENCE OF".to_string(),
            Body::SetOf(..) => "SET OF".to_string(),
            Body::AnyDefinedBy(..) => "ANY DEFINED BY".to_string(),
        }
    }

    pub fn new(body: Body) -> Type {
        Type {
            body,
            common: Common::default(),
            numbering: Numbering::default(),
        }
    }

    pub fn to_tree(&self) -> Json {
        let mut fields: Vec<(&str, Option<Json>)> = Vec::new();

        let kind = match &self.body {
            Body::Builtin(name) => {
                fields.push(("name", text(name)));
                "BuiltinType"
            }
            Body::Referenced(name) => {
                fields.push(("name", text(name)));
                "ReferencedType"
            }
            Body::Integer(numbers) => {
                fields.push(("named_numbers", opt_list(numbers, NamedNumber::to_tree)));
                "IntegerType"
            }
            Body::BitString(bits) => {
                fields.push(("named_bits", opt_list(bits, NamedNumber::to_tree)));
                "BitStringType"
            }
            Body::Enumerated(items) => {
                fields.push((
                    "values",
                    list(items, |item| match item {
                        EnumItem::Number(number) => number.to_tree(),
                        EnumItem::ExtensionMarker => node("ExtensionMarker", vec![]),
                    }),
                ));
                "EnumeratedType"
            }
            Body::Sequence(members) => {
                fields.push(("members", list(members, MemberItem::to_tree)));
                "SequenceType"
            }
            Body::Set(members) => {
                fields.push(("members", list(members, MemberItem::to_tree)));
                "SetType"
            }
            Body::Choice(members) => {
                fields.push(("members", list(members, MemberItem::to_tree)));
                "ChoiceType"
            }
            Body::SequenceOf(element, name) => {
                fields.push(("element", Some(element.to_tree())));
                fields.push(("element_name", opt_text(name)));
                "SequenceOfType"
            }
            Body::SetOf(element, name) => {
                fields.push(("element", Some(element.to_tree())));
                fields.push(("element_name", opt_text(name)));
                "SetOfType"
            }
            Body::AnyDefinedBy(value, choices) => {
                fields.push(("value", text(value)));
                fields.push((
                    "choices",
                    list(choices, |(value, type_)| {
                        node(
                            "AnyDefinedByChoice",
                            vec![
                                ("value", Some(value.to_tree())),
                                ("type", Some(type_.to_tree())),
                            ],
                        )
                    }),
                ));
                "AnyDefinedByType"
            }
        };

        fields.extend(self.common.fields());

        node(kind, fields)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub name: String,
    pub type_: Type,
    pub optional: bool,
    pub default: Option<Value>,
    /// What the default was before it was made a value, and the name of
    /// the type it is a default of, for the conversions that need to know
    /// the types of the whole specification.
    pub raw_default: Option<(crate::data::Data, String)>,
    pub location: Option<Location>,
    pub pragmas: Pragmas,
    /// What the parser found of it that the tree does not have.
    pub source: Source,
}

impl MemberItem {
    pub fn to_tree(&self) -> Json {
        match self {
            MemberItem::Member(member) => node(
                "Member",
                vec![
                    ("name", text(&member.name)),
                    ("type", Some(member.type_.to_tree())),
                    ("optional", Some(Json::Bool(member.optional))),
                    ("default", member.default.as_ref().map(Value::to_tree)),
                    ("location", location(&member.location)),
                    ("pragmas", pragmas(&member.pragmas)),
                ],
            ),
            MemberItem::ComponentsOf(type_) => node(
                "ComponentsOf",
                vec![("type_name", text(&type_.type_name()))],
            ),
            MemberItem::ExtensionMarker => node("ExtensionMarker", vec![]),
            MemberItem::Group(members) => node(
                "ExtensionAdditionGroup",
                vec![("members", list(members, MemberItem::to_tree))],
            ),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeAssignment {
    pub name: String,
    pub type_: Type,
    pub location: Option<Location>,
    pub pragmas: Pragmas,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ValueAssignment {
    pub name: String,
    pub type_: String,
    pub value: Value,
    pub location: Option<Location>,
    pub pragmas: Pragmas,
    /// What the parser found of it that the tree does not have.
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectAssignment {
    pub name: String,
    pub class_name: String,
    pub object: Value,
    pub location: Option<Location>,
    pub pragmas: Pragmas,
    /// Its dummy parameters (X.683 8), as `po{C:x}` has.
    pub parameters: Option<Vec<Parameter>>,
    /// The actual parameters its class is given, as `p PC{INTEGER}` has.
    pub actual_parameters: Option<Vec<Value>>,
    /// Where it was found, which is not part of the tree.
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectClassField {
    pub name: String,
    /// The type of a value field, `OpenType` for a type field, and the
    /// `ReferencedType` that names the class for an object field or an
    /// object-set field.
    pub type_: Type,
    pub location: Option<Location>,
    pub pragmas: Pragmas,
    /// The name of the governing class of an object field or an
    /// object-set field, and `None` for any other field.
    pub class_name: Option<String>,
    pub optional: bool,
    pub unique: bool,
    /// What `DEFAULT` gives: a `Value::Type` for a type field, a value
    /// for a value field, and an object or an object set for the
    /// others.
    pub default: Option<Value>,
    /// Where it was found, which is not part of the tree.
    pub source: Source,
}

/// What a field of a class is (X.681 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// `&Type`
    Type,
    /// `&value Type`
    Value,
    /// `&object CLASS`
    Object,
    /// `&Objects CLASS`
    ObjectSet,
}

impl ObjectClassField {
    /// What the field is: told by its class, if it has one, and by its
    /// type.
    pub fn kind(&self) -> FieldKind {
        let upper = self.name[1..].starts_with(|c: char| c.is_ascii_uppercase());

        match (&self.class_name, upper) {
            (Some(_), true) => FieldKind::ObjectSet,
            (Some(_), false) => FieldKind::Object,
            (None, true) => FieldKind::Type,
            (None, false) => FieldKind::Value,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SyntaxToken {
    Word(String),
    Optional(Vec<SyntaxToken>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectClassAssignment {
    pub name: String,
    pub fields: Vec<ObjectClassField>,
    pub syntax: Option<Vec<SyntaxToken>>,
    pub location: Option<Location>,
    pub pragmas: Pragmas,
    /// Its dummy parameters (X.683 8), as `PC{T}` has. A compiled
    /// specification never has them.
    pub parameters: Option<Vec<Parameter>>,
    /// Where it was found, which is not part of the tree.
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObjectSetAssignment {
    pub name: String,
    pub class_name: String,
    pub members: Vec<Value>,
    pub location: Option<Location>,
    pub pragmas: Pragmas,
    /// Its dummy parameters (X.683 8), as `Set{C:x}` has.
    pub parameters: Option<Vec<Parameter>>,
    /// The actual parameters its class is given, as `Set PC{INTEGER}`
    /// has.
    pub actual_parameters: Option<Vec<Value>>,
    /// Where it was found, with the brace that opens its members, which
    /// is not part of the tree.
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Import {
    pub module: String,
    pub symbols: Vec<String>,
}

/// A value assignment, or an object assignment, as it was found. Which it
/// is is told once the whole specification is known.
#[derive(Debug, Clone, PartialEq)]
pub struct RawValue {
    pub name: String,
    pub type_name: String,
    pub value: RawData,
    pub location: Option<Location>,
    pub pragmas: Pragmas,
    /// Its dummy parameters, as `po{C:x}` has.
    pub parameters: Option<Vec<Parameter>>,
    /// The actual parameters its type is given, as `p PC{INTEGER}` has.
    pub actual_parameters: Option<Vec<Value>>,
    /// Where it was found, with the value if it is in braces, to read it
    /// again as an object once its class is known.
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RawData {
    Data(crate::data::Data),
    /// An object given with the fields of its class, `{&id 1, &Type X}`.
    Fields(Vec<ObjectField>),
    /// An object given with the syntax of its class, or anything else in
    /// braces: its text.
    DefinedSyntax(String),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Module {
    pub name: String,
    pub raw_values: Vec<RawValue>,
    pub tags: Option<String>,
    pub extensibility_implied: bool,
    pub imports: Vec<Import>,
    pub types: Vec<TypeAssignment>,
    pub values: Vec<ValueAssignment>,
    pub objects: Vec<ObjectAssignment>,
    pub object_classes: Vec<ObjectClassAssignment>,
    pub object_sets: Vec<ObjectSetAssignment>,
    pub location: Option<Location>,
    pub pragmas: Pragmas,
    /// The default encoding reference, `JER INSTRUCTIONS`, if it is not
    /// TAG (X.680 13.5).
    pub encoding_default: Option<String>,
    /// The instructions of the JER encoding control section, in their
    /// order (X.680 54, X.697 11).
    pub encoding_control: Vec<TargetedInstruction>,
}

fn syntax_tree(tokens: &[SyntaxToken]) -> Json {
    Json::Array(
        tokens
            .iter()
            .map(|token| match token {
                SyntaxToken::Word(word) => Json::String(word.clone()),
                SyntaxToken::Optional(tokens) => {
                    node("OptionalGroup", vec![("tokens", Some(syntax_tree(tokens)))])
                }
            })
            .collect(),
    )
}

impl Module {
    pub fn to_tree(&self) -> Json {
        node(
            "Module",
            vec![
                ("name", text(&self.name)),
                ("tags", opt_text(&self.tags)),
                (
                    "extensibility_implied",
                    Some(Json::Bool(self.extensibility_implied)),
                ),
                (
                    "imports",
                    list(&self.imports, |import| {
                        node(
                            "Import",
                            vec![
                                ("module", text(&import.module)),
                                (
                                    "symbols",
                                    list(&import.symbols, |s| Json::String(s.clone())),
                                ),
                            ],
                        )
                    }),
                ),
                ("types", list(&self.types, TypeAssignment::to_tree)),
                (
                    "values",
                    list(&self.values, |v| {
                        node(
                            "ValueAssignment",
                            vec![
                                ("name", text(&v.name)),
                                ("type", text(&v.type_)),
                                ("value", Some(v.value.to_tree())),
                                ("location", location(&v.location)),
                                ("pragmas", pragmas(&v.pragmas)),
                            ],
                        )
                    }),
                ),
                (
                    "objects",
                    list(&self.objects, |o| {
                        node(
                            "ObjectAssignment",
                            vec![
                                ("name", text(&o.name)),
                                ("class_name", text(&o.class_name)),
                                ("object", Some(o.object.to_tree())),
                                ("location", location(&o.location)),
                                ("pragmas", pragmas(&o.pragmas)),
                                ("parameters", opt_list(&o.parameters, Parameter::to_tree)),
                                (
                                    "actual_parameters",
                                    opt_list(&o.actual_parameters, Value::to_tree),
                                ),
                            ],
                        )
                    }),
                ),
                (
                    "object_classes",
                    list(&self.object_classes, ObjectClassAssignment::to_tree),
                ),
                (
                    "object_sets",
                    list(&self.object_sets, |s| {
                        node(
                            "ObjectSetAssignment",
                            vec![
                                ("name", text(&s.name)),
                                ("class_name", text(&s.class_name)),
                                ("members", list(&s.members, Value::to_tree)),
                                ("location", location(&s.location)),
                                ("pragmas", pragmas(&s.pragmas)),
                                ("parameters", opt_list(&s.parameters, Parameter::to_tree)),
                                (
                                    "actual_parameters",
                                    opt_list(&s.actual_parameters, Value::to_tree),
                                ),
                            ],
                        )
                    }),
                ),
                ("location", location(&self.location)),
                ("pragmas", pragmas(&self.pragmas)),
                ("encoding_default", opt_text(&self.encoding_default)),
                (
                    "encoding_control",
                    match self.encoding_control.is_empty() {
                        true => None,
                        false => list(&self.encoding_control, TargetedInstruction::to_tree),
                    },
                ),
            ],
        )
    }
}

impl TypeAssignment {
    /// The assignment as a node in the readable form.
    pub fn to_tree(&self) -> Json {
        node(
            "TypeAssignment",
            vec![
                ("name", text(&self.name)),
                ("type", Some(self.type_.to_tree())),
                ("location", location(&self.location)),
                ("pragmas", pragmas(&self.pragmas)),
            ],
        )
    }
}

impl ObjectClassAssignment {
    /// The assignment as a node in the readable form.
    pub fn to_tree(&self) -> Json {
        let c = self;

        node(
            "ObjectClassAssignment",
            vec![
                ("name", text(&c.name)),
                (
                    "fields",
                    list(&c.fields, |f| {
                        node(
                            "ObjectClassField",
                            vec![
                                ("name", text(&f.name)),
                                ("type", Some(f.type_.to_tree())),
                                ("location", location(&f.location)),
                                ("pragmas", pragmas(&f.pragmas)),
                                ("class_name", opt_text(&f.class_name)),
                                ("optional", Some(Json::Bool(f.optional))),
                                ("unique", Some(Json::Bool(f.unique))),
                                ("default", f.default.as_ref().map(Value::to_tree)),
                            ],
                        )
                    }),
                ),
                ("syntax", c.syntax.as_ref().map(|s| syntax_tree(s))),
                ("location", location(&c.location)),
                ("pragmas", pragmas(&c.pragmas)),
                ("parameters", opt_list(&c.parameters, Parameter::to_tree)),
            ],
        )
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SyntaxTree {
    pub modules: Vec<Module>,
}

impl SyntaxTree {
    pub fn to_tree(&self) -> Json {
        node(
            "SyntaxTree",
            vec![("modules", list(&self.modules, Module::to_tree))],
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::{Input, parse_tree};

    #[test]
    fn nodes_read_in_other_places_are_equal_but_for_their_locations() {
        // The same class, object and set, further down in a text: the
        // offsets and the text the parser keeps are not compared.
        let text = "M DEFINITIONS ::= BEGIN\nC ::= CLASS { &id INTEGER DEFAULT 1, &o C OPTIONAL }\n\
                    o C ::= { &id 2 }\np C ::= { &o o }\nS C ::= { o | p }\nEND\n";
        let modules = |text: String| parse_tree(&Input::String(text)).unwrap().0.modules;
        let (first, mut moved) = (modules(text.to_string()), modules(format!("\n\n  {text}")));

        assert_ne!(first, moved);

        for module in moved.iter_mut() {
            module.location = first[0].location;

            for class in module.object_classes.iter_mut() {
                class.location = first[0].object_classes[0].location;

                for (field, before) in class
                    .fields
                    .iter_mut()
                    .zip(&first[0].object_classes[0].fields)
                {
                    field.location = before.location;
                }
            }

            for (object, before) in module.objects.iter_mut().zip(&first[0].objects) {
                object.location = before.location;
            }

            for (set, before) in module.object_sets.iter_mut().zip(&first[0].object_sets) {
                set.location = before.location;
            }
        }

        assert_eq!(first, moved);
    }
}
