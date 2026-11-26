// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The information object classes, the objects and the object sets of a
//! specification (X.681), with the work of reading them done: names
//! followed through imports, defaults applied, values converted by the
//! types of their fields, and object sets flattened.
//!
//! [`information_objects()`](crate::information_objects) gives them.
//!
//! **Not yet stable.** This module and the function that gives it may
//! change in a minor release, until the packages for RPC that use them
//! are stable.
//!
//! What could not be resolved is told, for each object and each set, in
//! its `unresolved`, with a reason and a place: what the compiler does not
//! support (parameterized classes and objects, `EXCEPT` in object sets,
//! forms it does not read), and what is wrong in the specification,
//! which the compiler also warns of. An object or a set is resolved if
//! its `unresolved` is empty, which also tells of what is in it.

use crate::Warning;
use crate::ast::{self, Body, FieldKind, Location, Module, Type};
use crate::compile::{Compiler, cycles, is_builtin_type_name};
use crate::data::{Data, Where, value_from_data};
use crate::grammar::{Classes, Reader, read_object, read_text};
use serde_json::Value as Json;
use std::collections::{HashMap, HashSet};

/// The kinds of the warnings told of objects.
const UNKNOWN_OBJECT_CLASS: &str = "UnknownObjectClass";
const OBJECT_NOT_OF_SYNTAX: &str = "ObjectNotOfSyntax";
const UNKNOWN_TYPE: &str = "UnknownType";
const SETTING_OF_WRONG_KIND: &str = "SettingOfWrongKind";
const VALUE_NOT_OF_TYPE: &str = "ValueNotOfType";
const MISSING_SETTING: &str = "MissingSetting";
const UNKNOWN_OBJECT: &str = "UnknownObject";

/// How deep objects and sets in objects and sets are followed.
const DEPTH: usize = 64;

/// How many names a message of a cycle lists.
const LISTED: usize = 5;

/// How many value references are followed to a value.
const REFERENCES: usize = 32;

/// The classes, objects and object sets of a specification, in the order
/// of the modules and, in a module, of their assignments.
///
/// **Not yet stable**: see the [module](self).
#[derive(Debug, Clone, PartialEq)]
pub struct InformationObjects {
    pub classes: Vec<ObjectClass>,
    /// The object assignments.
    pub objects: Vec<Object>,
    /// The object-set assignments. A value set, as `Codes MY-INT ::= {
    /// 1 | 2 }` where `MY-INT` is a type, is not one.
    pub object_sets: Vec<ObjectSet>,
}

impl InformationObjects {
    /// The class `name` defined in `module`.
    pub fn class(&self, module: &str, name: &str) -> Option<&ObjectClass> {
        self.classes
            .iter()
            .find(|class| class.name.is(module, name))
    }

    /// The object `name` assigned in `module`.
    pub fn object(&self, module: &str, name: &str) -> Option<&Object> {
        self.objects
            .iter()
            .find(|object| object.name.as_ref().is_some_and(|n| n.is(module, name)))
    }

    /// The object set `name` assigned in `module`.
    pub fn object_set(&self, module: &str, name: &str) -> Option<&ObjectSet> {
        self.object_sets
            .iter()
            .find(|set| set.name.as_ref().is_some_and(|n| n.is(module, name)))
    }
}

/// The name of an assignment, with the module it is in: the module that
/// defines it, past the imports.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Name {
    pub module: String,
    pub name: String,
}

impl Name {
    fn new(module: &str, name: &str) -> Name {
        Name {
            module: module.to_string(),
            name: name.to_string(),
        }
    }

    fn is(&self, module: &str, name: &str) -> bool {
        self.module == module && self.name == name
    }
}

/// Where something is: the file, if the input is files, the line and the
/// column, counted from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub file: Option<String>,
    pub line: usize,
    pub column: usize,
}

/// Something that could not be resolved, why, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unresolved {
    pub reason: String,
    pub place: Option<Place>,
}

/// An information object class (X.681 9).
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectClass {
    pub name: Name,
    pub place: Option<Place>,
    pub fields: Vec<Field>,
    /// What of the defaults of its fields could not be resolved.
    pub unresolved: Vec<Unresolved>,
}

impl ObjectClass {
    /// The field `name`, as `&code`.
    pub fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.name == name)
    }
}

/// A field of a class.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// Its name, with its `&`.
    pub name: String,
    pub kind: FieldKind,
    /// The type of a value field, as written.
    pub type_: Option<Type>,
    /// The class of an object field or an object-set field.
    pub class: Option<Name>,
    pub optional: bool,
    pub unique: bool,
    /// Its default, resolved as a setting is.
    pub default: Option<Setting>,
}

/// An information object.
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    /// The name of an object assignment, and `None` for an object written
    /// where it is used, in a set or in a setting.
    pub name: Option<Name>,
    /// Where it is assigned, or, for an object written in place, where
    /// the assignment it is in is.
    pub place: Option<Place>,
    /// Its class. If the class is not found, its module is that of the
    /// object, and the object is not resolved.
    pub class: Name,
    /// A setting for each field of its class that has one, in the order
    /// of the fields, with the defaults of the class where the object
    /// gives none.
    pub settings: Vec<FieldSetting>,
    /// What of it could not be resolved, also in the objects and sets in
    /// it.
    pub unresolved: Vec<Unresolved>,
}

impl Object {
    /// Whether all of it is resolved.
    pub fn is_resolved(&self) -> bool {
        self.unresolved.is_empty()
    }

    /// The setting of the field `name`, as `&code`.
    pub fn setting(&self, name: &str) -> Option<&Setting> {
        self.settings
            .iter()
            .find(|setting| setting.field == name)
            .map(|setting| &setting.setting)
    }

    /// Whether it was told only by what is left of an object that could
    /// not be read.
    fn is_stub(&self) -> bool {
        self.settings.is_empty() && !self.unresolved.is_empty()
    }
}

/// The setting of a field of an object.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldSetting {
    /// The name of the field, with its `&`.
    pub field: String,
    pub setting: Setting,
    /// Whether it is the default of the class, as the object gives none.
    pub from_default: bool,
}

/// What a field is set to.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    Type(TypeSetting),
    Value(SettingValue),
    Object(Box<Object>),
    ObjectSet(ObjectSet),
    /// A setting that could not be resolved, as the syntax tree has it.
    /// The `unresolved` of the object tells why.
    Unresolved(ast::Value),
}

/// The setting of a type field.
#[derive(Debug, Clone, PartialEq)]
pub enum TypeSetting {
    /// A reference to a type assignment and nothing more, as `T` or
    /// `M.T`: the module the type is defined in, past imports, and its
    /// name.
    Reference(Name),
    /// A reference to a type assignment with more than its name: actual
    /// parameters, as `P{T}`, constraints, as `T (SIZE (1..8))`, or a tag.
    ReferenceWith {
        reference: Name,
        /// Whether actual parameters are given.
        actual_parameters: bool,
        /// The type as written.
        type_: Type,
    },
    /// Any other type, as written: a built-in type, a type written in
    /// place, a field of a class as `OP.&Result`.
    Other(Type),
}

impl TypeSetting {
    /// The type assignment it refers to, with or without more.
    pub fn reference(&self) -> Option<&Name> {
        match self {
            TypeSetting::Reference(name) => Some(name),
            TypeSetting::ReferenceWith { reference, .. } => Some(reference),
            TypeSetting::Other(_) => None,
        }
    }

    /// The type assignment it refers to if it is that reference and
    /// nothing more.
    pub fn plain_reference(&self) -> Option<&Name> {
        match self {
            TypeSetting::Reference(name) => Some(name),
            _ => None,
        }
    }
}

/// The setting of a value field: its value, with value references
/// followed, and converted by the type of the field.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingValue {
    Boolean(bool),
    Integer(i128),
    /// The identifier of an item of an ENUMERATED.
    Enumerated(String),
    /// A value of a character string type.
    String(String),
    Null,
    /// A value of any other type, as the syntax tree has it, read with
    /// the type of the field: an OBJECT IDENTIFIER, a REAL, a BIT
    /// STRING, a SEQUENCE.
    Other(ast::Value),
}

/// An object set, flattened: its objects and those of the sets in it,
/// each once.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectSet {
    /// The name of an object-set assignment, and `None` for the setting
    /// of an object-set field.
    pub name: Option<Name>,
    /// Where it is assigned, or, for a setting, where the assignment it
    /// is in is.
    pub place: Option<Place>,
    /// Its class, as that of an object.
    pub class: Name,
    pub objects: Vec<Object>,
    /// Whether it, or a set in it, has an extension marker.
    pub extensible: bool,
    /// What of it could not be resolved, also in its objects.
    pub unresolved: Vec<Unresolved>,
}

impl ObjectSet {
    /// Whether all of it is resolved.
    pub fn is_resolved(&self) -> bool {
        self.unresolved.is_empty()
    }
}

// ----------------------------------------------------------------------
// Looking up names in the syntax tree

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Section {
    Type,
    Value,
    Object,
    ObjectSet,
    Class,
}

impl Section {
    fn what(self) -> &'static str {
        match self {
            Section::Type => "a type",
            Section::Value => "a value",
            Section::Object => "an object",
            Section::ObjectSet => "an object set",
            Section::Class => "a class",
        }
    }
}

/// Where a name is found.
enum Found {
    At(usize, usize),
    /// Imported from a module that is not in the input, which may well
    /// have it.
    Elsewhere(String),
    /// Not defined, and not imported or imported from a module of the
    /// input that does not have it.
    Nowhere,
}

/// What a value field takes, as its type tells.
enum Simple {
    Boolean,
    Integer {
        named: Vec<(String, i128)>,
        /// The ranges of each type on the way, as the compiler worked
        /// them out.
        constraints: Vec<Vec<ast::Value>>,
    },
    Enumerated(Vec<String>),
    Text(String),
    Null,
    /// Any other type, by its name if it is built in.
    Other(Option<String>),
}

impl Simple {
    fn name(&self) -> &str {
        match self {
            Simple::Boolean => "BOOLEAN",
            Simple::Integer { .. } => "INTEGER",
            Simple::Enumerated(_) => "ENUMERATED",
            Simple::Text(name) => name,
            Simple::Null => "NULL",
            Simple::Other(name) => name.as_deref().unwrap_or("its type"),
        }
    }
}

/// A value as it is written, before it is converted by a type.
enum Raw {
    Bool(bool),
    /// An integer, or `None` if it is too large.
    Int(Option<i128>),
    Float,
    Text(String),
    /// An identifier: a value reference, or the name of an item or a
    /// number.
    Word(String),
    Null,
    Other(ast::Value),
}

/// Why a value could not be resolved.
enum Problem {
    /// The value, as told, is surely not one of the type, for the reason
    /// told after it.
    NotOfType(String, String),
    /// The compiler can not tell.
    Unresolved(String),
}

/// Where a setting is, for what is told of it.
#[derive(Clone)]
struct Context {
    module: usize,
    location: Option<Location>,
    /// What it is of, as `object 'op1' in module 'M'`.
    owner: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Item {
    Object(usize, usize),
    ObjectSet(usize, usize),
    Default(usize, usize, usize),
}

struct Builder<'a> {
    modules: &'a [Module],
    compiler: &'a Compiler,
    files: Option<&'a [String]>,
    objects: HashMap<(usize, usize), Object>,
    sets: HashMap<(usize, usize), ObjectSet>,
    defaults: HashMap<(usize, usize, usize), (Setting, Vec<Unresolved>)>,
    /// What is being resolved, to tell a cycle.
    stack: Vec<(Item, String)>,
    /// The warnings of what is being resolved.
    warnings: Vec<Warning>,
    /// The warnings of each object, set and default, told in the order
    /// of the assignments.
    told: HashMap<Item, Vec<Warning>>,
}

/// The classes, objects and sets of `modules`, the syntax tree, as
/// `compiler`, which resolved them, tells of their types, and the
/// warnings, or an error of what is surely wrong.
pub(crate) fn build(
    modules: &[Module],
    compiler: &Compiler,
) -> Result<(InformationObjects, Vec<Warning>), String> {
    let mut builder = Builder {
        modules,
        compiler,
        files: compiler.files.as_deref(),
        objects: HashMap::new(),
        sets: HashMap::new(),
        defaults: HashMap::new(),
        stack: Vec::new(),
        warnings: Vec::new(),
        told: HashMap::new(),
    };

    // What others name first, so that nothing is followed far.
    for item in builder.order()? {
        match item {
            Item::Object(m, o) => {
                builder.named_object(m, o, 0)?;
            }
            Item::ObjectSet(m, s) => {
                builder.named_set(m, s, 0)?;
            }
            Item::Default(..) => {}
        }
    }

    let mut classes = Vec::new();
    let mut objects = Vec::new();
    let mut object_sets = Vec::new();
    // The order the warnings are told in: that of the assignments.
    let mut items = Vec::new();

    for (m, module) in modules.iter().enumerate() {
        for (c, class) in module.object_classes.iter().enumerate() {
            classes.push(builder.object_class(m, c)?);
            items.extend((0..class.fields.len()).map(|f| Item::Default(m, c, f)));
        }

        for o in 0..module.objects.len() {
            objects.push(builder.named_object(m, o, 0)?);
            items.push(Item::Object(m, o));
        }

        for s in 0..module.object_sets.len() {
            if let Some(set) = builder.named_set(m, s, 0)? {
                object_sets.push(set);
                items.push(Item::ObjectSet(m, s));
            }
        }
    }

    let mut warnings = Vec::new();
    let mut told = HashSet::new();

    for item in items {
        for warning in builder.told.remove(&item).unwrap_or_default() {
            if told.insert(warning.message.clone()) {
                warnings.push(warning);
            }
        }
    }

    Ok((
        InformationObjects {
            classes,
            objects,
            object_sets,
        },
        warnings,
    ))
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();

    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// `[a-z][a-zA-Z0-9]*(-[a-zA-Z0-9]+)*`
fn is_identifier(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_lowercase())
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !text.ends_with('-')
        && !text.contains("--")
}

/// The classes of X.681 Annex A, which the compiler does not define.
fn is_builtin_class(name: &str) -> bool {
    matches!(name, "TYPE-IDENTIFIER" | "ABSTRACT-SYNTAX")
}

/// The restricted character string types (X.680 41).
fn is_string_type(name: &str) -> bool {
    matches!(
        name,
        "BMPString"
            | "GeneralString"
            | "GraphicString"
            | "IA5String"
            | "ISO646String"
            | "NumericString"
            | "PrintableString"
            | "T61String"
            | "TeletexString"
            | "UTF8String"
            | "UniversalString"
            | "VideotexString"
            | "VisibleString"
    )
}

fn integer_of(number: &serde_json::Number) -> Option<i128> {
    number
        .as_i64()
        .map(i128::from)
        .or_else(|| number.as_u64().map(i128::from))
}

/// Whether `number` is in a constraint the compiler worked out, or
/// `None` if that can not be told, as of an extensible one.
fn in_constraint(number: i128, values: &[ast::Value]) -> Option<bool> {
    let mut within = false;

    for value in values {
        let (lower, upper) = match value {
            ast::Value::Number(n) => (Some(integer_of(n)?), Some(integer_of(n)?)),
            ast::Value::Range(lower, upper) => {
                let bound = |value: &ast::Value| match value {
                    ast::Value::Min | ast::Value::Max => Some(None),
                    ast::Value::Number(n) => integer_of(n).map(Some),
                    _ => None,
                };

                (bound(lower)?, bound(upper)?)
            }
            _ => return None,
        };

        if lower.is_none_or(|lower| lower <= number) && upper.is_none_or(|upper| number <= upper) {
            within = true;
        }
    }

    Some(within)
}

/// A tree without the places in it, to compare what is written in two
/// places.
fn without_places(tree: Json) -> Json {
    match tree {
        Json::Object(map) => Json::Object(
            map.into_iter()
                .filter(|(key, _)| key != "location")
                .map(|(key, value)| (key, without_places(value)))
                .collect(),
        ),
        Json::Array(items) => Json::Array(items.into_iter().map(without_places).collect()),
        other => other,
    }
}

/// What tells an object from another that is not the same: what each
/// of its settings is, of a class. Two objects that are the same are one
/// in a set, as an object given twice is.
fn content_key(object: &Object) -> Json {
    Json::Array(vec![
        Json::from(object.class.module.as_str()),
        Json::from(object.class.name.as_str()),
        Json::Array(
            object
                .settings
                .iter()
                .map(|setting| {
                    Json::Array(vec![
                        Json::from(setting.field.as_str()),
                        setting_key(&setting.setting),
                    ])
                })
                .collect(),
        ),
    ])
}

fn setting_key(setting: &Setting) -> Json {
    let type_key = |type_: &Type| without_places(type_.to_tree());

    match setting {
        Setting::Type(TypeSetting::Reference(name)) => {
            serde_json::json!(["reference", name.module, name.name])
        }
        Setting::Type(TypeSetting::ReferenceWith { type_, .. })
        | Setting::Type(TypeSetting::Other(type_)) => {
            serde_json::json!(["type", setting_reference(setting), type_key(type_)])
        }
        Setting::Value(value) => serde_json::json!(["value", value_key(value)]),
        Setting::Object(object) => serde_json::json!(["object", content_key(object)]),
        Setting::ObjectSet(set) => serde_json::json!([
            "set",
            set.extensible,
            set.objects.iter().map(content_key).collect::<Vec<_>>()
        ]),
        Setting::Unresolved(value) => {
            serde_json::json!(["unresolved", without_places(value.to_tree())])
        }
    }
}

fn setting_reference(setting: &Setting) -> Json {
    match setting {
        Setting::Type(type_) => match type_.reference() {
            Some(name) => serde_json::json!([name.module, name.name]),
            None => Json::Null,
        },
        _ => Json::Null,
    }
}

/// What tells a value from another, which is the value of a UNIQUE
/// field told of.
fn value_key(value: &SettingValue) -> Json {
    match value {
        SettingValue::Boolean(value) => serde_json::json!(["boolean", value]),
        SettingValue::Integer(number) => serde_json::json!(["integer", number.to_string()]),
        SettingValue::Enumerated(name) => serde_json::json!(["enumerated", name]),
        SettingValue::String(text) => serde_json::json!(["string", text]),
        SettingValue::Null => serde_json::json!(["null"]),
        SettingValue::Other(value) => serde_json::json!(["other", without_places(value.to_tree())]),
    }
}

/// How a value is told in a message.
fn describe(raw: &Raw) -> String {
    match raw {
        Raw::Bool(true) => "TRUE".to_string(),
        Raw::Bool(false) => "FALSE".to_string(),
        Raw::Int(Some(number)) => number.to_string(),
        Raw::Int(None) => "an integer".to_string(),
        Raw::Float => "a real number".to_string(),
        Raw::Text(text) => format!("\"{text}\""),
        Raw::Word(word) => format!("'{word}'"),
        Raw::Null => "NULL".to_string(),
        Raw::Other(_) => "a value".to_string(),
    }
}

fn describe_value(value: &SettingValue) -> String {
    match value {
        SettingValue::Boolean(true) => "TRUE".to_string(),
        SettingValue::Boolean(false) => "FALSE".to_string(),
        SettingValue::Integer(number) => number.to_string(),
        SettingValue::Enumerated(name) => name.clone(),
        SettingValue::String(text) => format!("\"{text}\""),
        SettingValue::Null => "NULL".to_string(),
        SettingValue::Other(value) => value.to_tree().to_string(),
    }
}

/// The data of a value as it was read, before it is converted.
fn raw_of_data(data: Data, builtin: Option<&str>) -> Raw {
    match data {
        Data::Bool(value) => Raw::Bool(value),
        Data::Int(digits) => Raw::Int(digits.parse().ok()),
        Data::Float(_) => Raw::Float,
        Data::CString(text) => Raw::Text(text),
        Data::Word(word) if word == "NULL" => Raw::Null,
        Data::Word(word) if is_identifier(&word) => Raw::Word(word),
        data => Raw::Other(value_from_data(&data, Where::Value, builtin, false)),
    }
}

/// A value as the syntax tree has it, of a value assignment.
fn raw_of_value(value: &ast::Value) -> Raw {
    match value {
        ast::Value::Bool(value) => Raw::Bool(*value),
        ast::Value::Number(number) if number.is_f64() => Raw::Float,
        ast::Value::Number(number) => Raw::Int(integer_of(number)),
        ast::Value::Str(text) => Raw::Text(text.clone()),
        ast::Value::Identifier(name) => Raw::Word(name.clone()),
        ast::Value::Null => Raw::Null,
        other => Raw::Other(other.clone()),
    }
}

impl Classes for Builder<'_> {
    fn class(&self, module: usize, name: &str) -> Option<(usize, &ast::ObjectClassAssignment)> {
        self.find_class(module, name)
            .map(|(m, c)| (m, &self.modules[m].object_classes[c]))
    }
}

impl<'a> Builder<'a> {
    // ------------------------------------------------------------------
    // Names and places

    fn module_index(&self, name: &str) -> Option<usize> {
        self.modules.iter().position(|module| module.name == name)
    }

    fn position(&self, module: usize, section: Section, name: &str) -> Option<usize> {
        let module = &self.modules[module];

        match section {
            Section::Type => module.types.iter().position(|t| t.name == name),
            Section::Value => module.values.iter().position(|v| v.name == name),
            Section::Object => module.objects.iter().position(|o| o.name == name),
            Section::ObjectSet => module.object_sets.iter().position(|s| s.name == name),
            Section::Class => module.object_classes.iter().position(|c| c.name == name),
        }
    }

    /// Where `name` is, as seen from `module`, through its imports.
    fn find(&self, module: usize, name: &str, section: Section) -> Found {
        let mut module = module;
        let mut through = Vec::new();

        loop {
            if let Some(index) = self.position(module, section, name) {
                return Found::At(module, index);
            }

            if through.contains(&module) {
                return Found::Nowhere;
            }

            through.push(module);

            let Some(import) = self.modules[module]
                .imports
                .iter()
                .find(|import| import.symbols.iter().any(|symbol| symbol == name))
            else {
                return Found::Nowhere;
            };

            match self.module_index(&import.module) {
                Some(from) => module = from,
                None => return Found::Elsewhere(import.module.clone()),
            }
        }
    }

    /// What else than `section` a name is, if it is found.
    fn found_as(&self, module: usize, name: &str, sections: &[Section]) -> Option<Section> {
        sections
            .iter()
            .copied()
            .find(|section| matches!(self.find(module, name, *section), Found::At(..)))
    }

    fn place(&self, location: Option<Location>) -> Option<Place> {
        location.map(|(source, line, column)| Place {
            file: self.files.and_then(|files| files.get(source)).cloned(),
            line,
            column,
        })
    }

    /// Where something is, as a message tells it after what it is.
    fn place_text(&self, location: Option<Location>) -> String {
        let Some((source, line, column)) = location else {
            return String::new();
        };
        let file = self
            .files
            .and_then(|files| files.get(source))
            .map(|name| format!("in '{name}' "))
            .unwrap_or_default();

        format!(", {file}at line {line}, column {column}")
    }

    fn unresolved(&self, reason: String, context: &Context) -> Unresolved {
        Unresolved {
            reason,
            place: self.place(context.location),
        }
    }

    fn warn(&mut self, kind: &str, message: String, context: &Context) {
        let message = format!("{message}{}.", self.place_text(context.location));

        self.warnings.push(Warning {
            kind: kind.to_string(),
            message,
        });
    }

    /// Runs `resolve`, and keeps the warnings it gives as those of
    /// `item`.
    fn telling<T>(&mut self, item: Item, resolve: impl FnOnce(&mut Self) -> T) -> T {
        let before = std::mem::take(&mut self.warnings);
        let result = resolve(self);
        let warnings = std::mem::replace(&mut self.warnings, before);

        self.told.entry(item).or_default().extend(warnings);

        result
    }

    fn class_name(&self, (module, class): (usize, usize)) -> Name {
        Name::new(
            &self.modules[module].name,
            &self.modules[module].object_classes[class].name,
        )
    }

    /// The class `name`, as seen from `module`.
    fn find_class(&self, module: usize, name: &str) -> Option<(usize, usize)> {
        match self.find(module, name, Section::Class) {
            Found::At(m, c) => Some((m, c)),
            _ => None,
        }
    }

    // ------------------------------------------------------------------
    // Cycles

    fn enter(&mut self, item: Item, name: String, context: &Context) -> Result<(), String> {
        let Some(start) = self.stack.iter().position(|(i, _)| *i == item) else {
            self.stack.push((item, name));

            return Ok(());
        };
        let names: Vec<String> = self.stack[start + 1..]
            .iter()
            .map(|(_, name)| format!("'{name}'"))
            .collect();
        let through = match names.len() {
            0 => String::new(),
            1 => format!(", through {}", names[0]),
            _ => format!(
                ", through {} and {}",
                names[..names.len() - 1].join(", "),
                names[names.len() - 1]
            ),
        };
        let (what, refers) = match item {
            Item::Object(..) => ("Object", "refers to itself"),
            Item::ObjectSet(..) => ("Object set", "contains itself"),
            Item::Default(..) => ("The default of field", "refers to itself"),
        };

        Err(format!(
            "{what} '{}' in module '{}' {refers}{through}{}.",
            self.stack[start].1,
            self.modules[context.module].name,
            self.place_text(context.location)
        ))
    }

    fn leave(&mut self) {
        self.stack.pop();
    }

    // ------------------------------------------------------------------
    // The names objects and sets have of one another

    /// Whether object-set assignment `s` of module `m` is a set of values
    /// of a type, as `Codes MY-INT ::= { 1 | 2 }`.
    fn is_value_set(&self, m: usize, s: usize) -> bool {
        self.find_class_of_set(m, s).is_none()
            && matches!(
                self.find(m, &self.modules[m].object_sets[s].class_name, Section::Type),
                Found::At(..)
            )
    }

    /// The object or the set a member of a set names, as seen from
    /// `module`: a set first if its name is upper case, as names of sets
    /// are.
    fn member_item(&self, module: usize, name: &str) -> Option<Item> {
        let sections = match name.starts_with(|c: char| c.is_ascii_uppercase()) {
            true => [Section::ObjectSet, Section::Object],
            false => [Section::Object, Section::ObjectSet],
        };

        sections
            .into_iter()
            .find_map(|section| match self.find(module, name, section) {
                Found::At(m, o) if section == Section::Object => Some(Item::Object(m, o)),
                Found::At(m, s) if !self.is_value_set(m, s) => Some(Item::ObjectSet(m, s)),
                _ => None,
            })
    }

    /// The objects and sets an object names, in its settings, in the
    /// objects written in it and in the defaults of its class.
    fn object_names(
        &self,
        value: &ast::Value,
        class: Option<(usize, usize)>,
        module: usize,
        defaults: &mut HashSet<(usize, usize, usize)>,
        out: &mut Vec<Item>,
    ) {
        match value {
            ast::Value::Identifier(name) => {
                if let Found::At(m, o) = self.find(module, name, Section::Object) {
                    out.push(Item::Object(m, o));
                }
            }
            ast::Value::Object(fields) => {
                let Some((cm, cc)) = class else {
                    return;
                };

                for (f, field) in self.modules[cm].object_classes[cc]
                    .fields
                    .iter()
                    .enumerate()
                {
                    let (setting, module) = match fields.iter().find(|g| g.name == field.name) {
                        Some(given) => (&given.setting, module),
                        None => match &field.default {
                            Some(default) if defaults.insert((cm, cc, f)) => (default, cm),
                            _ => continue,
                        },
                    };
                    let class = self.field_class(cm, cc, f);

                    match (field.kind(), setting) {
                        (FieldKind::Object, _) => {
                            self.object_names(setting, class, module, defaults, out);
                        }
                        (FieldKind::ObjectSet, ast::Value::ObjectSet(members)) => {
                            self.set_names(members, class, module, defaults, out);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    /// The objects and sets the members of a set name.
    fn set_names(
        &self,
        members: &[ast::Value],
        class: Option<(usize, usize)>,
        module: usize,
        defaults: &mut HashSet<(usize, usize, usize)>,
        out: &mut Vec<Item>,
    ) {
        for member in members {
            match member {
                ast::Value::Str(name) => out.extend(self.member_item(module, name)),
                ast::Value::Object(_) => self.object_names(member, class, module, defaults, out),
                _ => {}
            }
        }
    }

    /// The object assignments and object-set assignments, in an order in
    /// which each comes after those it names, or an error if one names
    /// itself, through others or not.
    fn order(&self) -> Result<Vec<Item>, String> {
        let mut items = Vec::new();

        for (m, module) in self.modules.iter().enumerate() {
            items.extend((0..module.objects.len()).map(|o| Item::Object(m, o)));
            items.extend(
                (0..module.object_sets.len())
                    .filter(|s| !self.is_value_set(m, *s))
                    .map(|s| Item::ObjectSet(m, s)),
            );
        }

        let ids: HashMap<Item, usize> = items
            .iter()
            .enumerate()
            .map(|(id, item)| (*item, id))
            .collect();
        let edges: Vec<Vec<usize>> = items
            .iter()
            .map(|item| {
                let mut names = Vec::new();
                let defaults = &mut HashSet::new();

                match *item {
                    Item::Object(m, o) => {
                        let object = &self.modules[m].objects[o];
                        let class = self.find_class(m, &object.class_name);

                        self.object_names(&object.object, class, m, defaults, &mut names);
                    }
                    Item::ObjectSet(m, s) => {
                        let set = &self.modules[m].object_sets[s];
                        let class = self.find_class(m, &set.class_name);

                        self.set_names(&set.members, class, m, defaults, &mut names);
                    }
                    Item::Default(..) => {}
                }

                names
                    .iter()
                    .filter_map(|name| ids.get(name).copied())
                    .collect()
            })
            .collect();

        if let Some(cycle) = cycles(&edges).first() {
            return Err(self.cycle_error(&items, &edges, cycle));
        }

        // Each after those it names: depth first, from each in turn.
        let mut order = Vec::new();
        let mut done = vec![false; items.len()];

        for root in 0..items.len() {
            if done[root] {
                continue;
            }

            done[root] = true;
            let mut work = vec![(root, 0)];

            while let Some(&(node, next)) = work.last() {
                match edges[node].get(next) {
                    Some(&target) => {
                        work.last_mut().unwrap().1 += 1;

                        if !done[target] {
                            done[target] = true;
                            work.push((target, 0));
                        }
                    }
                    None => {
                        order.push(items[node]);
                        work.pop();
                    }
                }
            }
        }

        Ok(order)
    }

    /// The error of a group of objects and sets that name one another,
    /// told from the first of them, through the others on the way back
    /// to it.
    fn cycle_error(&self, items: &[Item], edges: &[Vec<usize>], cycle: &[usize]) -> String {
        let start = cycle[0];
        // The shortest way from the first back to it, within the group.
        let mut from: HashMap<usize, usize> = HashMap::new();
        let mut queue = std::collections::VecDeque::from([start]);
        let mut last = start;

        'search: while let Some(node) = queue.pop_front() {
            for &target in &edges[node] {
                if target == start {
                    last = node;
                    break 'search;
                }

                if cycle.contains(&target) && !from.contains_key(&target) {
                    from.insert(target, node);
                    queue.push_back(target);
                }
            }
        }

        let mut way = Vec::new();

        while last != start {
            way.push(last);
            last = from[&last];
        }

        way.reverse();

        let name = |item: Item| match item {
            Item::Object(m, o) => self.modules[m].objects[o].name.clone(),
            Item::ObjectSet(m, s) => self.modules[m].object_sets[s].name.clone(),
            Item::Default(..) => String::new(),
        };
        let names: Vec<String> = way
            .iter()
            .map(|id| format!("'{}'", name(items[*id])))
            .collect();
        let through = match names.len() {
            0 => String::new(),
            1 => format!(", through {}", names[0]),
            count if count > LISTED => format!(
                ", through {} and {} more",
                names[..LISTED].join(", "),
                count - LISTED
            ),
            count => format!(
                ", through {} and {}",
                names[..count - 1].join(", "),
                names[count - 1]
            ),
        };
        let (what, refers, m, location) = match items[start] {
            Item::Object(m, o) => (
                "Object",
                "refers to itself",
                m,
                self.modules[m].objects[o].location,
            ),
            Item::ObjectSet(m, s) => (
                "Object set",
                "contains itself",
                m,
                self.modules[m].object_sets[s].location,
            ),
            Item::Default(m, ..) => ("", "", m, None),
        };

        format!(
            "{what} '{}' in module '{}' {refers}{through}{}.",
            name(items[start]),
            self.modules[m].name,
            self.place_text(location)
        )
    }

    // ------------------------------------------------------------------
    // Classes

    fn object_class(&mut self, m: usize, c: usize) -> Result<ObjectClass, String> {
        let class = &self.modules[m].object_classes[c];
        let mut fields = Vec::new();
        let mut unresolved = Vec::new();

        for (f, field) in class.fields.iter().enumerate() {
            let default = match field.default {
                Some(_) => {
                    let (setting, problems) = self.default(m, c, f, 0)?;

                    unresolved.extend(problems);

                    Some(setting)
                }
                None => None,
            };

            fields.push(Field {
                name: field.name.clone(),
                kind: field.kind(),
                type_: (field.kind() == FieldKind::Value).then(|| field.type_.clone()),
                class: field
                    .class_name
                    .as_deref()
                    .and_then(|name| self.find_class(m, name))
                    .map(|found| self.class_name(found)),
                optional: field.optional,
                unique: field.unique,
                default,
            });
        }

        Ok(ObjectClass {
            name: Name::new(&self.modules[m].name, &class.name),
            place: self.place(class.location),
            fields,
            unresolved,
        })
    }

    /// The default of field `f` of class `c` of module `m`, resolved
    /// once, and what of it is not.
    fn default(
        &mut self,
        m: usize,
        c: usize,
        f: usize,
        depth: usize,
    ) -> Result<(Setting, Vec<Unresolved>), String> {
        if let Some(default) = self.defaults.get(&(m, c, f)) {
            return Ok(default.clone());
        }

        let class = &self.modules[m].object_classes[c];
        let field = &class.fields[f];
        let context = Context {
            module: m,
            location: field.location.or(class.location),
            owner: format!(
                "class '{}' in module '{}'",
                class.name, self.modules[m].name
            ),
        };
        let subject = format!("The default of field '{}' of {}", field.name, context.owner);
        let value = field
            .default
            .clone()
            .unwrap_or(ast::Value::UnsupportedValue);
        let text = field.source.default_text.clone();

        self.enter(
            Item::Default(m, c, f),
            format!("{}.{}", class.name, field.name),
            &context,
        )?;

        let mut problems = Vec::new();
        let setting = self.telling(Item::Default(m, c, f), |builder| {
            builder.setting(
                &value,
                text.as_deref(),
                (m, c),
                f,
                &context,
                &subject,
                depth,
                &mut problems,
            )
        });

        self.leave();

        let default = (setting?, problems);

        self.defaults.insert((m, c, f), default.clone());

        Ok(default)
    }

    // ------------------------------------------------------------------
    // Objects

    /// The object assignment `o` of module `m`.
    fn named_object(&mut self, m: usize, o: usize, depth: usize) -> Result<Object, String> {
        if let Some(object) = self.objects.get(&(m, o)) {
            return Ok(object.clone());
        }

        let assignment = &self.modules[m].objects[o];
        let context = Context {
            module: m,
            location: assignment.location,
            owner: format!(
                "object '{}' in module '{}'",
                assignment.name, self.modules[m].name
            ),
        };
        let name = Name::new(&self.modules[m].name, &assignment.name);

        self.enter(Item::Object(m, o), assignment.name.clone(), &context)?;

        let object = self.telling(Item::Object(m, o), |builder| {
            let class = builder.class_of(m, &assignment.class_name, &context);

            builder.object(&assignment.object, class, Some(name), &context, depth + 1)
        });

        self.leave();

        let object = object?;

        self.objects.insert((m, o), object.clone());

        Ok(object)
    }

    /// The class `name` of an object or a set, as seen from `module`, or
    /// its name and why it is not found.
    fn class_of(
        &mut self,
        module: usize,
        name: &str,
        context: &Context,
    ) -> Result<(usize, usize), (Name, String)> {
        let not_found = |reason: String| Err((Name::new(&self.modules[module].name, name), reason));

        match self.find(module, name, Section::Class) {
            Found::At(m, c) => Ok((m, c)),
            Found::Elsewhere(from) => not_found(format!(
                "its class '{name}' is imported from module '{from}', which is not given"
            )),
            Found::Nowhere if is_builtin_class(name) => not_found(format!(
                "its class '{name}' is one of X.681 Annex A, which is not supported"
            )),
            Found::Nowhere => {
                let subject = capitalize(&context.owner);

                self.warn(
                    UNKNOWN_OBJECT_CLASS,
                    format!("{subject} is of class '{name}', which is not defined or imported"),
                    context,
                );

                not_found(format!("its class '{name}' is not found"))
            }
        }
    }

    /// An object of `class`, as the syntax tree has it.
    fn object(
        &mut self,
        value: &ast::Value,
        class: Result<(usize, usize), (Name, String)>,
        name: Option<Name>,
        context: &Context,
        depth: usize,
    ) -> Result<Object, String> {
        let class_name = match &class {
            Ok(found) => self.class_name(*found),
            Err((name, _)) => name.clone(),
        };
        let mut object = Object {
            name,
            place: self.place(context.location),
            class: class_name,
            settings: Vec::new(),
            unresolved: Vec::new(),
        };

        let (m, c) = match class {
            Ok(found) => found,
            Err((_, reason)) => {
                object.unresolved.push(self.unresolved(reason, context));

                return Ok(object);
            }
        };

        if depth > DEPTH {
            object.unresolved.push(self.unresolved(
                format!("it is nested more than {DEPTH} levels deep"),
                context,
            ));

            return Ok(object);
        }

        let class = &self.modules[m].object_classes[c];
        let subject = capitalize(&context.owner);

        let fields = match value {
            ast::Value::Object(fields) => fields,
            ast::Value::UnresolvedObject(text) if self.reads_as_object(text, (m, c)) => {
                // Left unread for how deep it is, as an object in many
                // others.
                object
                    .unresolved
                    .push(self.unresolved("it is nested too deep to be read".to_string(), context));

                return Ok(object);
            }
            ast::Value::UnresolvedObject(_) => {
                let how = match class.syntax {
                    Some(_) => "the syntax of its class",
                    None => "the fields of its class",
                };

                self.warn(
                    OBJECT_NOT_OF_SYNTAX,
                    format!("{subject} does not follow {how} '{}'", class.name),
                    context,
                );
                object.unresolved.push(self.unresolved(
                    format!("it does not follow {how} '{}'", class.name),
                    context,
                ));

                return Ok(object);
            }
            ast::Value::Identifier(other) => {
                // An object that is another, `a OP ::= b`.
                let mut problems = Vec::new();
                let setting =
                    self.object_by_name(other, (m, c), context, &subject, depth, &mut problems)?;

                object.unresolved.extend(problems);

                if let Setting::Object(other) = setting {
                    object.settings = other.settings;
                }

                return Ok(object);
            }
            _ => {
                object
                    .unresolved
                    .push(self.unresolved("it is not read".to_string(), context));

                return Ok(object);
            }
        };

        // A field the class does not have: the object was read without
        // its class, and nothing else of it is told.
        if let Some(field) = fields
            .iter()
            .find(|field| !class.fields.iter().any(|f| f.name == field.name))
        {
            self.warn(
                OBJECT_NOT_OF_SYNTAX,
                format!(
                    "{subject} gives field '{}', which its class '{}' does not have",
                    field.name, class.name
                ),
                context,
            );
            object.unresolved.push(self.unresolved(
                format!(
                    "it gives field '{}', which its class does not have",
                    field.name
                ),
                context,
            ));

            return Ok(object);
        }

        for (f, field) in class.fields.iter().enumerate() {
            let given = fields.iter().find(|given| given.name == field.name);

            match given {
                Some(given) => {
                    let subject = format!("Setting '{}' of {}", field.name, context.owner);
                    let mut problems = Vec::new();
                    let setting = self.setting(
                        &given.setting,
                        given.text.as_deref(),
                        (m, c),
                        f,
                        context,
                        &subject,
                        depth,
                        &mut problems,
                    )?;

                    object.unresolved.extend(problems);
                    object.settings.push(FieldSetting {
                        field: field.name.clone(),
                        setting,
                        from_default: false,
                    });
                }
                None if field.default.is_some() => {
                    let (setting, problems) = self.default(m, c, f, depth)?;

                    object
                        .unresolved
                        .extend(problems.into_iter().map(|problem| Unresolved {
                            reason: format!("the default of '{}': {}", field.name, problem.reason),
                            place: problem.place,
                        }));
                    object.settings.push(FieldSetting {
                        field: field.name.clone(),
                        setting,
                        from_default: true,
                    });
                }
                None if field.optional => {}
                None => {
                    self.warn(
                        MISSING_SETTING,
                        format!(
                            "{subject} has no setting of field '{}', which is not OPTIONAL \
                             and has no DEFAULT",
                            field.name
                        ),
                        context,
                    );
                    object.unresolved.push(self.unresolved(
                        format!("it has no setting of field '{}'", field.name),
                        context,
                    ));
                }
            }
        }

        Ok(object)
    }

    /// The setting of field `f` of `class`, as the syntax tree has it,
    /// with the text of a value as written. What is not resolved is put
    /// in `problems`.
    #[allow(clippy::too_many_arguments)]
    fn setting(
        &mut self,
        value: &ast::Value,
        text: Option<&str>,
        (m, c): (usize, usize),
        f: usize,
        context: &Context,
        subject: &str,
        depth: usize,
        problems: &mut Vec<Unresolved>,
    ) -> Result<Setting, String> {
        let field = &self.modules[m].object_classes[c].fields[f];
        let field_name = field.name.clone();
        let unresolved = |builder: &Self, problems: &mut Vec<Unresolved>, reason: String| {
            problems.push(builder.unresolved(format!("setting '{field_name}': {reason}"), context));

            Ok(Setting::Unresolved(value.clone()))
        };
        let wrong_kind = |builder: &mut Self, problems: &mut Vec<Unresolved>, what: &str| {
            let expected = match field.kind() {
                FieldKind::Type => "a type",
                FieldKind::Value => "a value",
                FieldKind::Object => "an object",
                FieldKind::ObjectSet => "an object set in braces",
            };

            builder.warn(
                SETTING_OF_WRONG_KIND,
                format!("{subject} is {what}, where its field takes {expected}"),
                context,
            );

            unresolved(builder, problems, format!("it is {what}, not {expected}"))
        };

        match field.kind() {
            FieldKind::Type => match value {
                ast::Value::Type(type_) => {
                    let mut inner = Vec::new();
                    let setting = self.type_setting(type_, context, subject, &mut inner);

                    self.nested_problems(&field_name, &inner, problems);

                    Ok(setting)
                }
                ast::Value::Number(_)
                | ast::Value::Bool(_)
                | ast::Value::Str(_)
                | ast::Value::Identifier(_) => wrong_kind(self, problems, "a value"),
                _ => unresolved(self, problems, "it is not read".to_string()),
            },
            FieldKind::Value => {
                let raw = match value {
                    // An object read without its class reads a word as a
                    // type.
                    ast::Value::Type(type_)
                        if matches!(type_.body, Body::Referenced(_))
                            && type_.common == ast::Common::default() =>
                    {
                        let Body::Referenced(word) = &type_.body else {
                            unreachable!()
                        };

                        match word.as_str() {
                            "TRUE" => Raw::Bool(true),
                            "FALSE" => Raw::Bool(false),
                            "NULL" => Raw::Null,
                            _ => return unresolved(self, problems, "it is not read".to_string()),
                        }
                    }
                    ast::Value::Type(_) => return wrong_kind(self, problems, "a type"),
                    _ => self.raw(value, text, m, c, f),
                };

                match self.value(raw, m, c, f, context.module, 0) {
                    Ok(value) => Ok(Setting::Value(value)),
                    Err(Problem::NotOfType(value, why)) => {
                        self.warn(
                            VALUE_NOT_OF_TYPE,
                            format!("{subject} is {value}, which {why}"),
                            context,
                        );

                        unresolved(self, problems, format!("it is {value}, which {why}"))
                    }
                    Err(Problem::Unresolved(why)) => unresolved(self, problems, why),
                }
            }
            FieldKind::Object => {
                let Some(class) = self.field_class(m, c, f) else {
                    return unresolved(self, problems, "its class is not found".to_string());
                };

                match value {
                    ast::Value::Identifier(name) => {
                        let mut inner = Vec::new();
                        let setting =
                            self.object_by_name(name, class, context, subject, depth, &mut inner)?;

                        self.nested_problems(&field_name, &inner, problems);

                        Ok(setting)
                    }
                    ast::Value::Object(_) | ast::Value::UnresolvedObject(_) => {
                        let inner = Context {
                            owner: format!("the object of {}", lower(subject)),
                            ..context.clone()
                        };
                        let object = self.object(value, Ok(class), None, &inner, depth + 1)?;

                        self.nested_problems(&field_name, &object.unresolved, problems);

                        Ok(Setting::Object(Box::new(object)))
                    }
                    ast::Value::Type(_) => wrong_kind(self, problems, "a type"),
                    ast::Value::Number(_) | ast::Value::Bool(_) | ast::Value::Str(_) => {
                        wrong_kind(self, problems, "a value")
                    }
                    _ => unresolved(self, problems, "it is not read".to_string()),
                }
            }
            FieldKind::ObjectSet => {
                let Some(class) = self.field_class(m, c, f) else {
                    return unresolved(self, problems, "its class is not found".to_string());
                };

                match value {
                    ast::Value::ObjectSet(members) => {
                        let inner = Context {
                            owner: lower(subject),
                            ..context.clone()
                        };
                        let set = self.set(members, Ok(class), None, &inner, depth + 1)?;

                        self.nested_problems(&field_name, &set.unresolved, problems);

                        Ok(Setting::ObjectSet(set))
                    }
                    ast::Value::Type(_) | ast::Value::Identifier(_) => {
                        wrong_kind(self, problems, "a name")
                    }
                    ast::Value::Number(_) | ast::Value::Bool(_) | ast::Value::Str(_) => {
                        wrong_kind(self, problems, "a value")
                    }
                    _ => unresolved(self, problems, "it is not read".to_string()),
                }
            }
        }
    }

    /// Tells in `problems` what is not resolved in a setting.
    fn nested_problems(&self, field: &str, nested: &[Unresolved], problems: &mut Vec<Unresolved>) {
        problems.extend(nested.iter().map(|problem| Unresolved {
            reason: format!("setting '{field}': {}", problem.reason),
            place: problem.place.clone(),
        }));
    }

    /// Whether the text of an object that was left unread is an object
    /// of class `c` of module `m`, read again from where it begins, as
    /// one left unread only for how deep it is in others is.
    fn reads_as_object(&self, text: &str, (m, c): (usize, usize)) -> bool {
        let class = &self.modules[m].object_classes[c];
        let mut reader = Reader::new(self);

        read_text(&format!("{{{text}}}"), |i| {
            read_object(i, &mut reader, m, class)
        })
        .is_some()
    }

    /// The class of an object field or an object-set field.
    fn field_class(&self, m: usize, c: usize, f: usize) -> Option<(usize, usize)> {
        let name = self.modules[m].object_classes[c].fields[f]
            .class_name
            .as_deref()?;

        self.find_class(m, name)
    }

    /// The object `name` set to a field of class `class`.
    fn object_by_name(
        &mut self,
        name: &str,
        class: (usize, usize),
        context: &Context,
        subject: &str,
        depth: usize,
        problems: &mut Vec<Unresolved>,
    ) -> Result<Setting, String> {
        let unresolved = |builder: &Self, problems: &mut Vec<Unresolved>, reason: String| {
            problems.push(builder.unresolved(reason, context));

            Ok(Setting::Unresolved(ast::Value::Identifier(
                name.to_string(),
            )))
        };

        match self.find(context.module, name, Section::Object) {
            Found::At(m, o) => {
                let object = self.named_object(m, o, depth)?;
                let expected = self.class_name(class);

                if object.class != expected && self.find_class_of_object(m, o).is_some() {
                    self.warn(
                        SETTING_OF_WRONG_KIND,
                        format!(
                            "{subject} is object '{name}', which is of class '{}', not of \
                             class '{}'",
                            object.class.name, expected.name
                        ),
                        context,
                    );

                    return unresolved(
                        self,
                        problems,
                        format!(
                            "object '{name}' is of class '{}', not '{}'",
                            object.class.name, expected.name
                        ),
                    );
                }

                problems.extend(object.unresolved.iter().map(|problem| Unresolved {
                    reason: format!("object '{name}': {}", problem.reason),
                    place: problem.place.clone(),
                }));

                Ok(Setting::Object(Box::new(object)))
            }
            Found::Elsewhere(from) => unresolved(
                self,
                problems,
                format!("object '{name}' is imported from module '{from}', which is not given"),
            ),
            Found::Nowhere => {
                let others = [
                    Section::ObjectSet,
                    Section::Value,
                    Section::Type,
                    Section::Class,
                ];

                match self.found_as(context.module, name, &others) {
                    Some(section) => {
                        self.warn(
                            SETTING_OF_WRONG_KIND,
                            format!(
                                "{subject} is '{name}', which is {}, not an object",
                                section.what()
                            ),
                            context,
                        );

                        unresolved(
                            self,
                            problems,
                            format!("'{name}' is {}, not an object", section.what()),
                        )
                    }
                    None => {
                        self.warn(
                            UNKNOWN_OBJECT,
                            format!("{subject} is '{name}', which names no object"),
                            context,
                        );

                        unresolved(self, problems, format!("'{name}' names no object"))
                    }
                }
            }
        }
    }

    /// The class of object assignment `o` of module `m`, if it is found.
    fn find_class_of_object(&self, m: usize, o: usize) -> Option<(usize, usize)> {
        self.find_class(m, &self.modules[m].objects[o].class_name)
    }

    /// The class of object-set assignment `s` of module `m`, if it is
    /// found.
    fn find_class_of_set(&self, m: usize, s: usize) -> Option<(usize, usize)> {
        self.find_class(m, &self.modules[m].object_sets[s].class_name)
    }

    // ------------------------------------------------------------------
    // Types

    fn type_setting(
        &mut self,
        type_: &Type,
        context: &Context,
        subject: &str,
        problems: &mut Vec<Unresolved>,
    ) -> Setting {
        let Body::Referenced(name) = &type_.body else {
            return Setting::Type(TypeSetting::Other(type_.clone()));
        };

        // A field of a class, `OP.&Result`, and a type that is built in.
        if name.contains('.') || name.contains('&') || is_builtin_type_name(name) {
            return Setting::Type(TypeSetting::Other(type_.clone()));
        }

        let unresolved = |builder: &Self, problems: &mut Vec<Unresolved>, reason: String| {
            problems.push(builder.unresolved(reason, context));

            Setting::Unresolved(ast::Value::Type(Box::new(type_.clone())))
        };

        let found = match &type_.common.module_name {
            Some(module) => match self.module_index(module) {
                Some(index) => self.find(index, name, Section::Type),
                None => Found::Elsewhere(module.clone()),
            },
            None => self.find(context.module, name, Section::Type),
        };

        match found {
            Found::At(m, t) => {
                let reference = Name::new(&self.modules[m].name, &self.modules[m].types[t].name);
                let common = &type_.common;

                if common.actual_parameters.is_some()
                    || common.constraints.is_some()
                    || common.tag.is_some()
                {
                    Setting::Type(TypeSetting::ReferenceWith {
                        reference,
                        actual_parameters: common.actual_parameters.is_some(),
                        type_: type_.clone(),
                    })
                } else {
                    Setting::Type(TypeSetting::Reference(reference))
                }
            }
            Found::Elsewhere(from) => unresolved(
                self,
                problems,
                format!("type '{name}' is imported from module '{from}', which is not given"),
            ),
            Found::Nowhere => {
                let module = match &type_.common.module_name {
                    Some(module) => format!(" in module '{module}'"),
                    None => String::new(),
                };

                self.warn(
                    UNKNOWN_TYPE,
                    format!(
                        "{subject} names type '{name}'{module}, which is not defined or imported"
                    ),
                    context,
                );

                unresolved(self, problems, format!("type '{name}' is not found"))
            }
        }
    }

    // ------------------------------------------------------------------
    // Values

    /// What the value field `f` of class `c` of module `m` takes, as the
    /// compiler resolved its type.
    fn simple(&self, m: usize, c: usize, f: usize) -> Simple {
        let class = &self.modules[m].object_classes[c];
        let field = &class.fields[f];
        let compiler = self.compiler;
        let Some(resolved) = compiler
            .modules
            .get(m)
            .and_then(|module| module.object_classes.iter().find(|c| c.name == class.name))
            .and_then(|class| class.fields.iter().find(|f| f.name == field.name))
        else {
            return Simple::Other(None);
        };
        let mut type_ = &resolved.type_;
        let mut module = m;
        let mut constraints = Vec::new();

        for _ in 0..REFERENCES {
            if let Some(values) = &type_.common.restricted_to {
                constraints.push(values.clone());
            }

            let context = type_
                .common
                .module_name
                .as_deref()
                .and_then(|name| compiler.modules.iter().position(|m| m.name == name))
                .unwrap_or(module);

            let builtin = |name: &str| match name {
                "BOOLEAN" => Simple::Boolean,
                "NULL" => Simple::Null,
                name if is_string_type(name) => Simple::Text(name.to_string()),
                name => Simple::Other(Some(name.to_string())),
            };

            match &type_.body {
                Body::Builtin(name) => return builtin(name),
                Body::Integer(named) => {
                    let named = named
                        .iter()
                        .flatten()
                        .filter_map(|n| match &n.number {
                            ast::Value::Number(number) => {
                                Some((n.name.clone(), integer_of(number)?))
                            }
                            _ => None,
                        })
                        .collect();

                    return Simple::Integer { named, constraints };
                }
                Body::Enumerated(items) => {
                    return Simple::Enumerated(
                        items
                            .iter()
                            .filter_map(|item| match item {
                                ast::EnumItem::Number(n) => Some(n.name.clone()),
                                ast::EnumItem::ExtensionMarker => None,
                            })
                            .collect(),
                    );
                }
                Body::BitString(_) => return Simple::Other(Some("BIT STRING".to_string())),
                Body::Referenced(name) if is_builtin_type_name(name) => return builtin(name),
                Body::Referenced(name) if !name.contains('&') => {
                    match compiler.lookup_type(name, context) {
                        Ok((found, t)) => {
                            type_ = &compiler.modules[found].types[t].type_;
                            module = found;
                        }
                        Err(_) => return Simple::Other(None),
                    }
                }
                _ => return Simple::Other(None),
            }
        }

        Simple::Other(None)
    }

    /// A value as it is written: its text read again, or what the
    /// syntax tree has.
    fn raw(&self, value: &ast::Value, text: Option<&str>, m: usize, c: usize, f: usize) -> Raw {
        let simple = self.simple(m, c, f);
        let builtin = match &simple {
            Simple::Other(Some(name)) => Some(name.as_str()),
            _ => None,
        };
        let oid = builtin.filter(|name| matches!(*name, "OBJECT IDENTIFIER" | "RELATIVE-OID"));

        if text == Some("NULL") {
            return Raw::Null;
        }

        if let Some(data) = text.and_then(|text| crate::grammar::value_data(text, oid)) {
            return raw_of_data(data, builtin);
        }

        raw_of_value(value)
    }

    /// A value of the value field `f` of class `c` of module `m`, written
    /// in module `module`, converted by the type of the field.
    fn value(
        &self,
        raw: Raw,
        m: usize,
        c: usize,
        f: usize,
        module: usize,
        references: usize,
    ) -> Result<SettingValue, Problem> {
        let simple = self.simple(m, c, f);
        let not_of_type = |raw: &Raw| {
            Err(Problem::NotOfType(
                describe(raw),
                format!("is not a value of {}", simple.name()),
            ))
        };
        let not_read = || Err(Problem::Unresolved("its value is not read".to_string()));

        if let Raw::Word(name) = &raw {
            match &simple {
                Simple::Enumerated(items) if items.contains(name) => {
                    return Ok(SettingValue::Enumerated(name.clone()));
                }
                Simple::Integer { named, .. } => {
                    if let Some((_, number)) = named.iter().find(|(n, _)| n == name) {
                        return self.value(Raw::Int(Some(*number)), m, c, f, module, references);
                    }
                }
                _ => {}
            }

            if references >= REFERENCES {
                return Err(Problem::Unresolved(format!(
                    "value '{name}' refers to more than {REFERENCES} other values"
                )));
            }

            return match self.find(module, name, Section::Value) {
                Found::At(found, v) => {
                    let raw = raw_of_value(&self.modules[found].values[v].value);

                    self.value(raw, m, c, f, found, references + 1)
                        .map_err(|problem| match problem {
                            Problem::NotOfType(value, why) => {
                                Problem::NotOfType(format!("'{name}' ({value})"), why)
                            }
                            other => other,
                        })
                }
                Found::Elsewhere(from) => Err(Problem::Unresolved(format!(
                    "value '{name}' is imported from module '{from}', which is not given"
                ))),
                Found::Nowhere => match simple {
                    Simple::Enumerated(_) => Err(Problem::NotOfType(
                        format!("'{name}'"),
                        "is not an item of its type, ENUMERATED, and names no value".to_string(),
                    )),
                    Simple::Other(_) => {
                        Err(Problem::Unresolved(format!("'{name}' names no value")))
                    }
                    _ => Err(Problem::NotOfType(
                        format!("'{name}'"),
                        format!("names no value of {}", simple.name()),
                    )),
                },
            };
        }

        match (&simple, raw) {
            (_, Raw::Other(ast::Value::UnsupportedValue)) => not_read(),
            (Simple::Boolean, Raw::Bool(value)) => Ok(SettingValue::Boolean(value)),
            (Simple::Integer { constraints, .. }, Raw::Int(Some(number))) => {
                for values in constraints {
                    if in_constraint(number, values) == Some(false) {
                        return Err(Problem::NotOfType(
                            number.to_string(),
                            "the constraints of its type, INTEGER, do not permit".to_string(),
                        ));
                    }
                }

                Ok(SettingValue::Integer(number))
            }
            (Simple::Integer { .. }, Raw::Int(None)) => Err(Problem::Unresolved(
                "its value is too large to be read".to_string(),
            )),
            (Simple::Text(_), Raw::Text(text)) => Ok(SettingValue::String(text)),
            (Simple::Null, Raw::Null) => Ok(SettingValue::Null),
            (Simple::Other(_), raw) => Ok(SettingValue::Other(match raw {
                Raw::Bool(value) => ast::Value::Bool(value),
                Raw::Int(Some(number)) => match i64::try_from(number) {
                    Ok(number) => ast::Value::int(number),
                    Err(_) => return not_read(),
                },
                Raw::Text(text) => ast::Value::Str(text),
                Raw::Null => ast::Value::Null,
                Raw::Other(value) => value,
                Raw::Int(None) | Raw::Float | Raw::Word(_) => return not_read(),
            })),
            (_, Raw::Other(_)) => not_read(),
            (_, raw) => not_of_type(&raw),
        }
    }

    // ------------------------------------------------------------------
    // Object sets

    /// The object-set assignment `s` of module `m`, or `None` if it is a
    /// value set, of a type.
    fn named_set(&mut self, m: usize, s: usize, depth: usize) -> Result<Option<ObjectSet>, String> {
        if let Some(set) = self.sets.get(&(m, s)) {
            return Ok(Some(set.clone()));
        }

        let assignment = &self.modules[m].object_sets[s];

        if self.is_value_set(m, s) {
            return Ok(None);
        }

        let context = Context {
            module: m,
            location: assignment.location,
            owner: format!(
                "object set '{}' in module '{}'",
                assignment.name, self.modules[m].name
            ),
        };
        let name = Name::new(&self.modules[m].name, &assignment.name);

        self.enter(Item::ObjectSet(m, s), assignment.name.clone(), &context)?;

        let set = self.telling(Item::ObjectSet(m, s), |builder| {
            let class = builder.class_of(m, &assignment.class_name, &context);

            builder.set(&assignment.members, class, Some(name), &context, depth + 1)
        });

        self.leave();

        let set = set?;

        self.sets.insert((m, s), set.clone());

        Ok(Some(set))
    }

    /// A set of the members `members`, flattened, of `class`.
    fn set(
        &mut self,
        members: &[ast::Value],
        class: Result<(usize, usize), (Name, String)>,
        name: Option<Name>,
        context: &Context,
        depth: usize,
    ) -> Result<ObjectSet, String> {
        let class_name = match &class {
            Ok(found) => self.class_name(*found),
            Err((name, _)) => name.clone(),
        };
        let mut set = ObjectSet {
            name,
            place: self.place(context.location),
            class: class_name,
            objects: Vec::new(),
            extensible: false,
            unresolved: Vec::new(),
        };

        let class = match class {
            Ok(found) => found,
            Err((_, reason)) => {
                set.unresolved.push(self.unresolved(reason, context));

                return Ok(set);
            }
        };

        if depth > DEPTH {
            set.unresolved.push(self.unresolved(
                format!("it is nested more than {DEPTH} levels deep"),
                context,
            ));

            return Ok(set);
        }

        let keys = &mut HashSet::new();

        for member in members {
            match member {
                ast::Value::ExtensionMarker => set.extensible = true,
                ast::Value::Str(name) => {
                    self.member_by_name(name, class, &mut set, keys, context, depth)?;
                }
                ast::Value::Object(_) | ast::Value::UnresolvedObject(_) => {
                    let inner = Context {
                        owner: format!("an object in {}", context.owner),
                        ..context.clone()
                    };
                    let object = self.object(member, Ok(class), None, &inner, depth + 1)?;

                    set.unresolved
                        .extend(object.unresolved.iter().map(|problem| Unresolved {
                            reason: format!("an object in it: {}", problem.reason),
                            place: problem.place.clone(),
                        }));
                    push(&mut set.objects, keys, object);
                }
                ast::Value::UnsupportedValue => set.unresolved.push(
                    self.unresolved(
                        "it has EXCEPT, ALL EXCEPT, ^ or INTERSECTION, which are not supported"
                            .to_string(),
                        context,
                    ),
                ),
                _ => set
                    .unresolved
                    .push(self.unresolved("a member of it is not read".to_string(), context)),
            }
        }

        self.check_unique(&set, class, context)?;

        Ok(set)
    }

    /// A member of a set that is a name, of an object or of a set.
    fn member_by_name(
        &mut self,
        name: &str,
        class: (usize, usize),
        set: &mut ObjectSet,
        keys: &mut HashSet<String>,
        context: &Context,
        depth: usize,
    ) -> Result<(), String> {
        let subject = capitalize(&context.owner);
        let sections = match name.starts_with(|c: char| c.is_ascii_uppercase()) {
            true => [Section::ObjectSet, Section::Object],
            false => [Section::Object, Section::ObjectSet],
        };
        let expected = self.class_name(class);
        let mut elsewhere = None;

        for section in sections {
            let found = self.find(context.module, name, section);
            let (m, index) = match found {
                Found::At(m, index) => (m, index),
                Found::Elsewhere(from) => {
                    elsewhere = Some(from);
                    continue;
                }
                Found::Nowhere => continue,
            };

            let (other_class, objects, extensible, unresolved) = match section {
                Section::Object => {
                    let object = self.named_object(m, index, depth)?;
                    let class = self.find_class_of_object(m, index);

                    (class, vec![object.clone()], false, object.unresolved)
                }
                _ => {
                    let Some(other) = self.named_set(m, index, depth)? else {
                        continue;
                    };
                    let class = self.find_class_of_set(m, index);

                    (class, other.objects, other.extensible, other.unresolved)
                }
            };

            if other_class.is_some_and(|other| self.class_name(other) != expected) {
                let other = self.class_name(other_class.unwrap());
                let what = match section {
                    Section::Object => "an object",
                    _ => "an object set",
                };

                self.warn(
                    SETTING_OF_WRONG_KIND,
                    format!(
                        "{subject} has '{name}', which is {what} of class '{}', not of class '{}'",
                        other.name, expected.name
                    ),
                    context,
                );
                set.unresolved.push(self.unresolved(
                    format!(
                        "'{name}' is {what} of class '{}', not '{}'",
                        other.name, expected.name
                    ),
                    context,
                ));

                return Ok(());
            }

            set.extensible |= extensible;
            set.unresolved
                .extend(unresolved.into_iter().map(|problem| Unresolved {
                    reason: format!("'{name}': {}", problem.reason),
                    place: problem.place,
                }));

            for object in objects {
                push(&mut set.objects, keys, object);
            }

            return Ok(());
        }

        if let Some(from) = elsewhere {
            set.unresolved.push(self.unresolved(
                format!("'{name}' is imported from module '{from}', which is not given"),
                context,
            ));

            return Ok(());
        }

        match self.found_as(
            context.module,
            name,
            &[Section::Value, Section::Type, Section::Class],
        ) {
            Some(section) => {
                self.warn(
                    SETTING_OF_WRONG_KIND,
                    format!(
                        "{subject} has '{name}', which is {}, not an object or an object set",
                        section.what()
                    ),
                    context,
                );
                set.unresolved.push(self.unresolved(
                    format!(
                        "'{name}' is {}, not an object or an object set",
                        section.what()
                    ),
                    context,
                ));
            }
            None => {
                self.warn(
                    UNKNOWN_OBJECT,
                    format!("{subject} has '{name}', which names no object or object set"),
                    context,
                );
                set.unresolved.push(
                    self.unresolved(format!("'{name}' names no object or object set"), context),
                );
            }
        }

        Ok(())
    }

    /// Fails if two objects of a set have the same value of a field that
    /// is UNIQUE (X.681 9.19), when both values are resolved.
    fn check_unique(
        &self,
        set: &ObjectSet,
        (m, c): (usize, usize),
        context: &Context,
    ) -> Result<(), String> {
        for field in self.modules[m].object_classes[c]
            .fields
            .iter()
            .filter(|field| field.unique)
        {
            let mut seen: HashMap<String, &Object> = HashMap::new();

            for object in &set.objects {
                let Some(Setting::Value(value)) = object.setting(&field.name) else {
                    continue;
                };
                let key = value_key(value).to_string();

                if let Some(first) = seen.get(&key) {
                    let label = |object: &Object| match &object.name {
                        Some(name) => format!("'{}'", name.name),
                        None => "an object written in it".to_string(),
                    };
                    let (a, b) = (label(first), label(object));
                    let objects = match a == b {
                        true => "two objects written in it".to_string(),
                        false => format!("objects {a} and {b}"),
                    };

                    return Err(format!(
                        "{} has {objects} with the same value {} of field '{}', which is \
                         UNIQUE{}.",
                        capitalize(&context.owner),
                        describe_value(value),
                        field.name,
                        self.place_text(context.location)
                    ));
                }

                seen.insert(key, object);
            }
        }

        Ok(())
    }
}

/// `subject` to be told after something else.
fn lower(subject: &str) -> String {
    let mut chars = subject.chars();

    match chars.next() {
        Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Adds `object` to `objects` if it is not one of them already: the
/// same assignment, or an object that is the same, as `keys` tells of
/// those before it.
fn push(objects: &mut Vec<Object>, keys: &mut HashSet<String>, object: Object) {
    let name = object
        .name
        .as_ref()
        .map(|name| serde_json::json!(["name", name.module, name.name]).to_string());
    let content = (!object.is_stub()).then(|| content_key(&object).to_string());

    if [&name, &content]
        .into_iter()
        .flatten()
        .any(|key| keys.contains(key))
    {
        return;
    }

    keys.extend(name);
    keys.extend(content);
    objects.push(object);
}
