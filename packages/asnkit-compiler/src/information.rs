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
//! Each object and each set is held once, in
//! [`InformationObjects::objects`] and [`InformationObjects::object_sets`],
//! and is named by its [`ObjectId`] or [`ObjectSetId`] wherever it is
//! used: in a setting, in a set, as the default of a field. An object
//! named in a hundred sets is one object.
//!
//! What could not be resolved is told, for each object and each set, in
//! its `unresolved`, with a reason and a place: what the compiler does not
//! support (parameterized classes and objects, `EXCEPT` in object sets,
//! forms it does not read), what is beyond the limits below, and what is
//! wrong in the specification, which the compiler also warns of. An
//! object or a set that has an object or a set in it that is not resolved
//! tells so in a line of its own, which names it, so an object or a set
//! is resolved if its `unresolved` is empty.
//!
//! The limits, which no specification of the tests and the examples comes
//! near, and which keep a specification made to be slow from being so:
//!
//! - Objects in objects are followed 64 levels deep, by name as when
//!   written in place. An object with objects deeper in it does not have
//!   them: its settings of them are [`Setting::Unresolved`].
//! - The object sets of a specification, with the objects of the sets in
//!   them, have 1 048 576 objects in all at most. A set that would have
//!   more has those it had before, and the values of its `UNIQUE` fields
//!   are not checked.
//! - Two objects of a set with the same value of a `UNIQUE` field are
//!   compared for 1 048 576 steps in all. A set whose objects are not
//!   compared, as the steps are spent, is not checked further.
//!
//! What is beyond a limit is not resolved, with a reason that says so, and
//! the compiler tells nothing of it.

use crate::Warning;
use crate::ast::{self, Body, FieldKind, Form, Location, MemberItem, Module, Type, with_form};
use crate::compile::{
    Compiler, capitalize, cycles, is_builtin_type_name, is_restricted_string_type,
};
use crate::data::{Data, Where, is_identifier, value_from_data};
use crate::grammar::{Classes, DEPTH, Reader, read_object, read_text};
use crate::lookup::{Found, Lookup, Section};
use serde_json::Value as Json;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// The kinds of the warnings told of objects.
const UNKNOWN_OBJECT_CLASS: &str = "UnknownObjectClass";
const OBJECT_NOT_OF_SYNTAX: &str = "ObjectNotOfSyntax";
const UNKNOWN_TYPE: &str = "UnknownType";
const SETTING_OF_WRONG_KIND: &str = "SettingOfWrongKind";
const VALUE_NOT_OF_TYPE: &str = "ValueNotOfType";
const MISSING_SETTING: &str = "MissingSetting";
const UNKNOWN_OBJECT: &str = "UnknownObject";

/// How many names a message of a cycle lists.
const LISTED: usize = 5;

/// How many value references are followed to a value.
const REFERENCES: usize = 32;

/// How many objects the object sets of a specification have in all, with
/// those of the sets in them.
const FLATTENED: usize = 1 << 20;

/// How many steps objects with the same value of a `UNIQUE` field are
/// compared for, in all.
const COMPARED: usize = 1 << 20;

/// An object of [`InformationObjects::objects`], by its place there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(usize);

impl ObjectId {
    /// Its place in [`InformationObjects::objects`].
    pub fn index(self) -> usize {
        self.0
    }
}

/// An object set of [`InformationObjects::object_sets`], by its place
/// there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectSetId(usize);

impl ObjectSetId {
    /// Its place in [`InformationObjects::object_sets`].
    pub fn index(self) -> usize {
        self.0
    }
}

/// The classes, objects and object sets of a specification.
///
/// **Not yet stable**: see the [module](self).
#[derive(Debug, Clone, PartialEq)]
pub struct InformationObjects {
    /// The classes, in the order of the modules and, in a module, of
    /// their assignments.
    pub classes: Vec<ObjectClass>,
    /// Every object, each once: first the object assignments, in the
    /// order of the modules and of their assignments, and then the
    /// objects written in place, in a set, in a setting or as a default,
    /// which have no name. An [`ObjectId`] is a place in it.
    pub objects: Vec<Object>,
    /// Every object set, each once: first the object-set assignments, as
    /// the objects are, and then the settings of object-set fields. A
    /// value set, as `Codes MY-INT ::= { 1 | 2 }` where `MY-INT` is a
    /// type, is not one. An [`ObjectSetId`] is a place in it.
    pub object_sets: Vec<ObjectSet>,
    names: Names,
}

/// The classes, objects and sets that have names, by them.
#[derive(Debug, Clone, PartialEq, Default)]
struct Names {
    classes: HashMap<Name, usize>,
    objects: HashMap<Name, ObjectId>,
    sets: HashMap<Name, ObjectSetId>,
}

impl InformationObjects {
    /// The class `name` defined in `module`.
    pub fn class(&self, module: &str, name: &str) -> Option<&ObjectClass> {
        let index = self.names.classes.get(&Name::new(module, name))?;

        Some(&self.classes[*index])
    }

    /// The object `name` assigned in `module`.
    pub fn object(&self, module: &str, name: &str) -> Option<&Object> {
        let id = self.names.objects.get(&Name::new(module, name))?;

        Some(&self[*id])
    }

    /// The object set `name` assigned in `module`.
    pub fn object_set(&self, module: &str, name: &str) -> Option<&ObjectSet> {
        let id = self.names.sets.get(&Name::new(module, name))?;

        Some(&self[*id])
    }

    /// The objects of `set`.
    pub fn objects_of<'s>(&'s self, set: &'s ObjectSet) -> impl Iterator<Item = &'s Object> + 's {
        set.objects.iter().map(|id| &self[*id])
    }

    /// The object assignments, in the order of the modules and of their
    /// assignments.
    pub fn named_objects(&self) -> impl Iterator<Item = &Object> {
        self.objects
            .iter()
            .take_while(|object| object.name.is_some())
    }

    /// The object-set assignments, in the order of the modules and of
    /// their assignments.
    pub fn named_object_sets(&self) -> impl Iterator<Item = &ObjectSet> {
        self.object_sets.iter().take_while(|set| set.name.is_some())
    }
}

impl std::ops::Index<ObjectId> for InformationObjects {
    type Output = Object;

    fn index(&self, id: ObjectId) -> &Object {
        &self.objects[id.0]
    }
}

impl std::ops::Index<ObjectSetId> for InformationObjects {
    type Output = ObjectSet;

    fn index(&self, id: ObjectSetId) -> &ObjectSet {
        &self.object_sets[id.0]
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
    /// What of it, and of the defaults of its fields, could not be
    /// resolved.
    pub unresolved: Vec<Unresolved>,
}

impl ObjectClass {
    /// The field `name`, as `&code`.
    pub fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.name == name)
    }

    /// Whether all of it is resolved.
    pub fn is_resolved(&self) -> bool {
        self.unresolved.is_empty()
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
    /// where it is used, in a set, in a setting or as a default.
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
    /// What of it could not be resolved, and the objects and sets in it
    /// that are not.
    pub unresolved: Vec<Unresolved>,
}

impl Object {
    /// Whether all of it is resolved, with the objects and sets in it.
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
    /// An object of [`InformationObjects::objects`].
    Object(ObjectId),
    /// An object set of [`InformationObjects::object_sets`].
    ObjectSet(ObjectSetId),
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
    /// STRING, a SEQUENCE. Only its form is checked against the type: a
    /// number, a text, `TRUE` or `NULL` is not a value of an OCTET
    /// STRING, a BIT STRING, an OBJECT IDENTIFIER, a SEQUENCE, a SET or
    /// a CHOICE, and the like. What is in braces is as written, and not
    /// checked: `{ a "x" }` passes for a SEQUENCE whose `a` is an
    /// INTEGER.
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
    /// Its objects, of [`InformationObjects::objects`], each once: an
    /// object named twice, or two objects that are surely the same, are
    /// one.
    pub objects: Vec<ObjectId>,
    /// Whether it, or a set in it, has an extension marker.
    pub extensible: bool,
    /// What of it could not be resolved, and the objects and sets in it
    /// that are not.
    pub unresolved: Vec<Unresolved>,
}

impl ObjectSet {
    /// Whether all of it is resolved, with its objects.
    pub fn is_resolved(&self) -> bool {
        self.unresolved.is_empty()
    }
}

// ----------------------------------------------------------------------
// What the builder keeps of each object and set, to compare them

/// What is told of an object beside what the view has of it.
#[derive(Debug, Clone, Default)]
struct Meta {
    /// What tells it from an object that is not the same, if it is
    /// resolved: two objects of one class with the same key are the
    /// same.
    key: Option<u32>,
    /// How deep the objects in it are, it counting as one.
    depth: usize,
    /// Of each setting, in the order of the settings.
    settings: Vec<SettingMeta>,
}

#[derive(Debug, Clone, Copy, Default)]
struct SettingMeta {
    /// The module the setting is written in, where the names in it are
    /// looked up.
    module: usize,
    /// What tells it from a setting that is not the same.
    key: Option<u32>,
    /// Whether two settings with different keys are surely different,
    /// as two integers are.
    atomic: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct SetMeta {
    key: Option<u32>,
    /// How deep the objects of the set are.
    depth: usize,
}

/// What a comparison of two objects tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Same,
    Different,
    /// The compiler can not tell.
    Unknown,
}

// ----------------------------------------------------------------------
// Reading values

/// What a value field takes, as its type tells.
#[derive(Debug)]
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

    /// Whether it is an OBJECT IDENTIFIER or a RELATIVE-OID.
    fn is_object_identifier(&self) -> bool {
        matches!(self, Simple::Other(Some(name)) if name == "OBJECT IDENTIFIER" || name == "RELATIVE-OID")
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

/// What is resolved once, in an order in which each comes after what it
/// names.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Item {
    Object(usize, usize),
    ObjectSet(usize, usize),
    /// The default of an object field or an object-set field: module,
    /// class, field.
    Default(usize, usize, usize),
}

/// A default of a field, resolved, and what of it is not.
type Default = (Setting, SettingMeta, Vec<Unresolved>);

struct Builder<'a> {
    modules: &'a [Module],
    compiler: &'a Compiler,
    files: Option<&'a [String]>,
    lookup: Lookup,
    objects: Vec<Object>,
    meta: Vec<Meta>,
    sets: Vec<ObjectSet>,
    set_meta: Vec<SetMeta>,
    named_objects: HashMap<(usize, usize), ObjectId>,
    named_sets: HashMap<(usize, usize), ObjectSetId>,
    defaults: HashMap<(usize, usize, usize), Default>,
    simple: HashMap<(usize, usize, usize), Rc<Simple>>,
    /// The keys of objects, settings and sets, each by a number.
    keys: HashMap<String, u32>,
    /// How many objects the sets may still have, in all.
    flattened: usize,
    /// How many steps of comparing objects are left.
    compared: usize,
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
        lookup: Lookup::new(modules),
        objects: Vec::new(),
        meta: Vec::new(),
        sets: Vec::new(),
        set_meta: Vec::new(),
        named_objects: HashMap::new(),
        named_sets: HashMap::new(),
        defaults: HashMap::new(),
        simple: HashMap::new(),
        keys: HashMap::new(),
        flattened: FLATTENED,
        compared: COMPARED,
        warnings: Vec::new(),
        told: HashMap::new(),
    };

    builder.reserve();

    // What others name first, so that each is resolved once and nothing
    // is followed far.
    for item in builder.order()? {
        match item {
            Item::Object(m, o) => builder.named_object(m, o)?,
            Item::ObjectSet(m, s) => builder.named_set(m, s)?,
            Item::Default(m, c, f) => {
                builder.default(m, c, f)?;
            }
        }
    }

    let mut classes = Vec::new();
    let mut names = Names::default();
    // The order the warnings are told in: that of the assignments.
    let mut items = Vec::new();

    for (m, module) in modules.iter().enumerate() {
        for (c, class) in module.object_classes.iter().enumerate() {
            let class = builder.object_class(m, c, class)?;

            names
                .classes
                .entry(class.name.clone())
                .or_insert(classes.len());
            classes.push(class);
            items
                .extend((0..module.object_classes[c].fields.len()).map(|f| Item::Default(m, c, f)));
        }

        for o in 0..module.objects.len() {
            let id = builder.named_objects[&(m, o)];

            names
                .objects
                .entry(Name::new(&module.name, &module.objects[o].name))
                .or_insert(id);
            items.push(Item::Object(m, o));
        }

        for s in 0..module.object_sets.len() {
            if let Some(id) = builder.named_sets.get(&(m, s)) {
                names
                    .sets
                    .entry(Name::new(&module.name, &module.object_sets[s].name))
                    .or_insert(*id);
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
            objects: builder.objects,
            object_sets: builder.sets,
            names,
        },
        warnings,
    ))
}

/// `text` with its first letter in lower case, to be told after
/// something else.
fn lower(text: &str) -> String {
    let mut chars = text.chars();

    match chars.next() {
        Some(first) => first.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The classes of X.681 Annex A, which the compiler does not define.
fn is_builtin_class(name: &str) -> bool {
    matches!(name, "TYPE-IDENTIFIER" | "ABSTRACT-SYNTAX")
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

/// A tree without the places and the pragmas in it, to compare what is
/// written in two places.
fn without_places(tree: &mut Json) {
    match tree {
        Json::Object(map) => {
            map.remove("location");
            map.remove("pragmas");
            map.values_mut().for_each(without_places);
        }
        Json::Array(items) => items.iter_mut().for_each(without_places),
        _ => {}
    }
}

/// Whether a tree names something, as a value by reference does, which
/// would be another thing in another module.
fn has_names(tree: &Json) -> bool {
    match tree {
        Json::Object(map) => {
            matches!(
                map.get("kind").and_then(Json::as_str),
                Some(
                    "Identifier" | "Object" | "ObjectSet" | "UnresolvedObject" | "UnsupportedValue"
                )
            ) || map.values().any(has_names)
        }
        Json::Array(items) => items.iter().any(has_names),
        _ => false,
    }
}

/// The arcs of the OBJECT IDENTIFIERs that X.660 names, under the root
/// and under its first two arcs (X.680 32.3).
fn named_arc(above: &[u128], name: &str) -> Option<u128> {
    let number = match (above, name) {
        ([], "itu-t" | "ccitt") => 0,
        ([], "iso") => 1,
        ([], "joint-iso-itu-t" | "joint-iso-ccitt") => 2,
        ([0], "recommendation") => 0,
        ([0], "question") => 1,
        ([0], "administration") => 2,
        ([0], "network-operator") => 3,
        ([0], "identified-organization") => 4,
        ([1], "standard") => 0,
        ([1], "registration-authority") => 1,
        ([1], "member-body") => 2,
        ([1], "identified-organization") => 3,
        _ => return None,
    };

    Some(number)
}

/// A value as a person writes it, as a message tells it.
fn notation(value: &ast::Value) -> String {
    let components = |items: &[ast::Value]| {
        items.iter().all(|item| {
            matches!(
                item,
                ast::Value::Number(_) | ast::Value::Identifier(_) | ast::Value::NamedValue(..)
            )
        })
    };

    match value {
        ast::Value::Number(number) => number.to_string(),
        ast::Value::Bool(true) => "TRUE".to_string(),
        ast::Value::Bool(false) => "FALSE".to_string(),
        ast::Value::Str(text) => format!("\"{}\"", text.replace('"', "\"\"")),
        ast::Value::Identifier(name) => name.clone(),
        ast::Value::BinaryString(bits) => format!("'{bits}'B"),
        ast::Value::HexString(digits) => format!("'{}'H", digits.to_uppercase()),
        ast::Value::Null => "NULL".to_string(),
        ast::Value::PlusInfinity => "PLUS-INFINITY".to_string(),
        ast::Value::MinusInfinity => "MINUS-INFINITY".to_string(),
        ast::Value::NotANumber => "NOT-A-NUMBER".to_string(),
        ast::Value::List(items) if items.is_empty() => "{ }".to_string(),
        ast::Value::List(items) if components(items) => {
            let items: Vec<String> = items
                .iter()
                .map(|item| match item {
                    ast::Value::NamedValue(name, number) => format!("{name}({})", notation(number)),
                    other => notation(other),
                })
                .collect();

            format!("{{ {} }}", items.join(" "))
        }
        ast::Value::List(items) => {
            let items: Vec<String> = items.iter().map(notation).collect();

            format!("{{ {} }}", items.join(", "))
        }
        ast::Value::NamedValue(name, value) => format!("{name} : {}", notation(value)),
        ast::Value::SequenceValue(members) => {
            let members: Vec<String> = members
                .iter()
                .map(|(name, value)| format!("{name} {}", notation(value)))
                .collect();

            format!("{{ {} }}", members.join(", "))
        }
        _ => "a value".to_string(),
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

/// Whether a value may be of the built-in type `name` by its form: a
/// number, a text, `TRUE` or `NULL` where only some types take one. What
/// is in braces is not looked into.
fn of_form(name: &str, raw: &Raw) -> bool {
    let (number, text, boolean, null) = match name {
        "GeneralizedTime" | "UTCTime" | "DATE" | "TIME-OF-DAY" | "DATE-TIME" | "DURATION"
        | "ObjectDescriptor" | "TIME" => (false, true, false, false),
        "REAL" => (true, false, false, false),
        "OCTET STRING" | "BIT STRING" | "OBJECT IDENTIFIER" | "RELATIVE-OID" | "SEQUENCE"
        | "SET" | "SEQUENCE OF" | "SET OF" | "CHOICE" | "EXTERNAL" | "EMBEDDED PDV" => {
            (false, false, false, false)
        }
        _ => return true,
    };

    match raw {
        Raw::Int(_) | Raw::Float => number,
        Raw::Text(_) => text,
        Raw::Bool(_) => boolean,
        Raw::Null => null,
        Raw::Word(_) | Raw::Other(_) => true,
    }
}

/// A type with no more than a name, and the name of a module for it.
fn is_plain(type_: &Type) -> bool {
    let common = ast::Common {
        module_name: type_.common.module_name.clone(),
        ..ast::Common::default()
    };

    type_.common == common
}

/// The built-in type a type is, as far as it tells, to tell two types
/// apart: types of two such kinds are surely different.
fn kind_of(type_: &Type) -> Option<&str> {
    let name = match &type_.body {
        Body::Builtin(name) | Body::Referenced(name) => name.as_str(),
        Body::Integer(_) => "INTEGER",
        Body::BitString(_) => "BIT STRING",
        Body::Enumerated(_) => "ENUMERATED",
        Body::Sequence(_) => "SEQUENCE",
        Body::Set(_) => "SET",
        Body::Choice(_) => "CHOICE",
        Body::SequenceOf(..) => "SEQUENCE OF",
        Body::SetOf(..) => "SET OF",
        Body::AnyDefinedBy(..) => return None,
    };

    match name {
        "ANY" | "OpenType" => None,
        // Names of the same type (X.680 41.1).
        "ISO646String" => Some("VisibleString"),
        "T61String" => Some("TeletexString"),
        name if crate::compile::is_x680_type_name(name) => Some(name),
        _ => None,
    }
}

impl Classes for Builder<'_> {
    fn class(&self, module: usize, name: &str) -> Option<(usize, &ast::ObjectClassAssignment)> {
        self.lookup
            .at(module, Section::Class, name)
            .map(|(m, c)| (m, &self.modules[m].object_classes[c]))
    }
}

impl<'a> Builder<'a> {
    // ------------------------------------------------------------------
    // Names and places

    fn find(&self, module: usize, name: &str, section: Section) -> Found {
        self.lookup.find(module, section, name)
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
        self.lookup.at(module, Section::Class, name)
    }

    /// Whether class `c` of module `m` has dummy parameters, which the
    /// compiler does not resolve.
    fn is_parameterized(&self, (m, c): (usize, usize)) -> bool {
        self.modules[m].object_classes[c].source.parameterized
    }

    /// Why object assignment `o` of module `m` is not resolved for
    /// parameters, if it is not.
    fn object_parameters(&self, m: usize, o: usize) -> Option<String> {
        let assignment = &self.modules[m].objects[o];

        if assignment.source.parameterized {
            return Some("it is parameterized, which is not supported".to_string());
        }

        if assignment.source.class_parameters {
            return Some(format!(
                "its class '{}' is given with actual parameters, which is not supported",
                assignment.class_name
            ));
        }

        None
    }

    fn intern(&mut self, key: String) -> u32 {
        let next = self.keys.len() as u32;

        *self.keys.entry(key).or_insert(next)
    }

    // ------------------------------------------------------------------
    // The objects and sets that have names, and the order they are
    // resolved in

    /// A place in the view for each object assignment and object-set
    /// assignment, in the order of the assignments, filled once each is
    /// resolved.
    fn reserve(&mut self) {
        for (m, module) in self.modules.iter().enumerate() {
            for (o, assignment) in module.objects.iter().enumerate() {
                let id = ObjectId(self.objects.len());

                self.objects.push(Object {
                    name: Some(Name::new(&module.name, &assignment.name)),
                    place: self.place(assignment.location),
                    class: Name::new(&module.name, &assignment.class_name),
                    settings: Vec::new(),
                    unresolved: Vec::new(),
                });
                self.meta.push(Meta::default());
                self.named_objects.insert((m, o), id);
            }

            for (s, assignment) in module.object_sets.iter().enumerate() {
                if self.is_value_set(m, s) {
                    continue;
                }

                let id = ObjectSetId(self.sets.len());

                self.sets.push(ObjectSet {
                    name: Some(Name::new(&module.name, &assignment.name)),
                    place: self.place(assignment.location),
                    class: Name::new(&module.name, &assignment.class_name),
                    objects: Vec::new(),
                    extensible: false,
                    unresolved: Vec::new(),
                });
                self.set_meta.push(SetMeta::default());
                self.named_sets.insert((m, s), id);
            }
        }
    }

    fn push_object(&mut self, object: Object, meta: Meta) -> ObjectId {
        self.objects.push(object);
        self.meta.push(meta);

        ObjectId(self.objects.len() - 1)
    }

    fn push_set(&mut self, set: ObjectSet, meta: SetMeta) -> ObjectSetId {
        self.sets.push(set);
        self.set_meta.push(meta);

        ObjectSetId(self.sets.len() - 1)
    }

    /// Whether object-set assignment `s` of module `m` is a set of values
    /// of a type, as `Codes MY-INT ::= { 1 | 2 }`.
    fn is_value_set(&self, m: usize, s: usize) -> bool {
        let class_name = &self.modules[m].object_sets[s].class_name;

        self.find_class(m, class_name).is_none()
            && matches!(self.find(m, class_name, Section::Type), Found::At(..))
    }

    /// The sections a member of a set that is a name is looked up in, in
    /// turn: a set first if its name is upper case, as names of sets are.
    fn member_sections(name: &str) -> [Section; 2] {
        match name.starts_with(|c: char| c.is_ascii_uppercase()) {
            true => [Section::ObjectSet, Section::Object],
            false => [Section::Object, Section::ObjectSet],
        }
    }

    /// The object or the set a member of a set names, as seen from
    /// `module`.
    fn member_item(&self, module: usize, name: &str) -> Option<Item> {
        Self::member_sections(name).into_iter().find_map(|section| {
            match self.find(module, name, section) {
                Found::At(m, o) if section == Section::Object => Some(Item::Object(m, o)),
                Found::At(m, s) if !self.is_value_set(m, s) => Some(Item::ObjectSet(m, s)),
                _ => None,
            }
        })
    }

    /// Whether the default of field `f` of class `c` of module `m` is
    /// resolved as an item of its own: that of an object field or an
    /// object-set field, which may name objects and sets.
    fn is_default_item(&self, m: usize, c: usize, f: usize) -> bool {
        let field = &self.modules[m].object_classes[c].fields[f];

        !self.is_parameterized((m, c))
            && field.default.is_some()
            && matches!(field.kind(), FieldKind::Object | FieldKind::ObjectSet)
    }

    /// The objects, sets and defaults an object names, in its settings,
    /// in the objects written in it and as the defaults of its class.
    fn object_names(
        &self,
        value: &ast::Value,
        class: Option<(usize, usize)>,
        module: usize,
        out: &mut Vec<Item>,
    ) {
        match value {
            ast::Value::Identifier(name) => {
                if let Found::At(m, o) = self.find(module, name, Section::Object) {
                    out.push(Item::Object(m, o));
                }
            }
            ast::Value::Object(fields) => {
                let Some((cm, cc)) = class.filter(|class| !self.is_parameterized(*class)) else {
                    return;
                };

                for (f, field) in self.modules[cm].object_classes[cc]
                    .fields
                    .iter()
                    .enumerate()
                {
                    let Some(given) = fields.iter().find(|g| g.name == field.name) else {
                        if self.is_default_item(cm, cc, f) {
                            out.push(Item::Default(cm, cc, f));
                        }

                        continue;
                    };
                    let class = self.field_class(cm, cc, f);

                    match (field.kind(), &given.setting) {
                        (FieldKind::Object, setting) => {
                            self.object_names(setting, class, module, out);
                        }
                        (FieldKind::ObjectSet, ast::Value::ObjectSet(members)) => {
                            self.set_names(members, class, module, out);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    /// The objects, sets and defaults the members of a set name.
    fn set_names(
        &self,
        members: &[ast::Value],
        class: Option<(usize, usize)>,
        module: usize,
        out: &mut Vec<Item>,
    ) {
        for member in members {
            match member {
                ast::Value::Str(name) => out.extend(self.member_item(module, name)),
                ast::Value::Object(_) => self.object_names(member, class, module, out),
                _ => {}
            }
        }
    }

    /// What an item names.
    fn names_of(&self, item: Item) -> Vec<Item> {
        let mut names = Vec::new();

        match item {
            // What has parameters names its dummy parameters, which are
            // not what has their names.
            Item::Object(m, o) if self.object_parameters(m, o).is_some() => {}
            Item::ObjectSet(m, s) if self.modules[m].object_sets[s].source.parameterized => {}
            Item::Object(m, o) => {
                let object = &self.modules[m].objects[o];
                let class = self.find_class(m, &object.class_name);

                self.object_names(&object.object, class, m, &mut names);
            }
            Item::ObjectSet(m, s) => {
                let set = &self.modules[m].object_sets[s];
                let class = self.find_class(m, &set.class_name);

                self.set_names(&set.members, class, m, &mut names);
            }
            Item::Default(m, c, f) => {
                let field = &self.modules[m].object_classes[c].fields[f];
                let class = self.field_class(m, c, f);

                match (field.kind(), &field.default) {
                    (FieldKind::Object, Some(value)) => {
                        self.object_names(value, class, m, &mut names)
                    }
                    (FieldKind::ObjectSet, Some(ast::Value::ObjectSet(members))) => {
                        self.set_names(members, class, m, &mut names)
                    }
                    _ => {}
                }
            }
        }

        names
    }

    /// The object assignments, the object-set assignments and the
    /// defaults of object fields and object-set fields, in an order in
    /// which each comes after those it names, or an error if one names
    /// itself, through others or not.
    fn order(&self) -> Result<Vec<Item>, String> {
        let mut items = Vec::new();

        for (m, module) in self.modules.iter().enumerate() {
            items.extend((0..module.objects.len()).map(|o| Item::Object(m, o)));
            items.extend(
                (0..module.object_sets.len())
                    .filter(|s| self.named_sets.contains_key(&(m, *s)))
                    .map(|s| Item::ObjectSet(m, s)),
            );
        }

        for (m, module) in self.modules.iter().enumerate() {
            for (c, class) in module.object_classes.iter().enumerate() {
                items.extend(
                    (0..class.fields.len())
                        .filter(|f| self.is_default_item(m, c, *f))
                        .map(|f| Item::Default(m, c, f)),
                );
            }
        }

        let ids: HashMap<Item, usize> = items
            .iter()
            .enumerate()
            .map(|(id, item)| (*item, id))
            .collect();
        let edges: Vec<Vec<usize>> = items
            .iter()
            .map(|item| {
                self.names_of(*item)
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

    /// The error of a group of objects, sets and defaults that name one
    /// another, told from the first of them, through the objects and
    /// sets on the way back to it.
    fn cycle_error(&self, items: &[Item], edges: &[Vec<usize>], cycle: &[usize]) -> String {
        let start = cycle[0];
        let group: HashSet<usize> = cycle.iter().copied().collect();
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

                if group.contains(&target) && !from.contains_key(&target) {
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
            Item::Default(m, c, f) => {
                let class = &self.modules[m].object_classes[c];

                format!("{}.{}", class.name, class.fields[f].name)
            }
        };
        // The objects and sets on the way, which are what is written.
        let names: Vec<String> = way
            .iter()
            .filter(|id| !matches!(items[**id], Item::Default(..)))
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
            Item::Default(m, c, f) => {
                let class = &self.modules[m].object_classes[c];

                (
                    "The default of field",
                    "refers to itself",
                    m,
                    class.fields[f].location.or(class.location),
                )
            }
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

    fn object_class(
        &mut self,
        m: usize,
        c: usize,
        class: &'a ast::ObjectClassAssignment,
    ) -> Result<ObjectClass, String> {
        let mut fields = Vec::new();
        let mut unresolved = Vec::new();
        let parameterized = self.is_parameterized((m, c));

        if parameterized {
            unresolved.push(Unresolved {
                reason: "it is parameterized, which is not supported".to_string(),
                place: self.place(class.location),
            });
        }

        for (f, field) in class.fields.iter().enumerate() {
            let default = match &field.default {
                // The default may be a dummy parameter.
                Some(default) if parameterized => Some(Setting::Unresolved(default.clone())),
                Some(_) => {
                    let (setting, _, problems) = self.default(m, c, f)?;

                    unresolved.extend(problems.into_iter().map(|problem| Unresolved {
                        reason: format!("the default of '{}': {}", field.name, problem.reason),
                        place: problem.place,
                    }));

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
    fn default(&mut self, m: usize, c: usize, f: usize) -> Result<Default, String> {
        if let Some(default) = self.defaults.get(&(m, c, f)) {
            return Ok(default.clone());
        }

        let modules = self.modules;
        let class = &modules[m].object_classes[c];
        let field = &class.fields[f];
        let context = Context {
            module: m,
            location: field.location.or(class.location),
            owner: format!("class '{}' in module '{}'", class.name, modules[m].name),
        };
        let subject = format!("The default of field '{}' of {}", field.name, context.owner);
        static UNSUPPORTED: ast::Value = ast::Value::UnsupportedValue;
        let value = field.default.as_ref().unwrap_or(&UNSUPPORTED);
        let text = field.source.text.as_deref();
        let mut problems = Vec::new();
        let (setting, meta) = self.telling(Item::Default(m, c, f), |builder| {
            builder.setting(value, text, (m, c), f, &context, &subject, &mut problems)
        })?;
        let default = (setting, meta, problems);

        self.defaults.insert((m, c, f), default.clone());

        Ok(default)
    }

    // ------------------------------------------------------------------
    // Objects

    /// The object assignment `o` of module `m`, in its place.
    fn named_object(&mut self, m: usize, o: usize) -> Result<(), String> {
        let modules = self.modules;
        let assignment = &modules[m].objects[o];
        let context = Context {
            module: m,
            location: assignment.location,
            owner: format!(
                "object '{}' in module '{}'",
                assignment.name, modules[m].name
            ),
        };
        let name = Name::new(&modules[m].name, &assignment.name);
        let (object, meta) = match self.object_parameters(m, o) {
            // Its class may be a dummy parameter, and so may anything in
            // it.
            Some(reason) => {
                let class = self
                    .find_class(m, &assignment.class_name)
                    .map(|found| self.class_name(found))
                    .unwrap_or_else(|| Name::new(&modules[m].name, &assignment.class_name));
                let object = Object {
                    name: Some(name),
                    place: self.place(assignment.location),
                    class,
                    settings: Vec::new(),
                    unresolved: vec![self.unresolved(reason, &context)],
                };

                (object, Meta::default())
            }
            None => self.telling(Item::Object(m, o), |builder| {
                let class = builder.class_of(m, &assignment.class_name, &context);

                builder.object(&assignment.object, class, Some(name), &context)
            })?,
        };
        let id = self.named_objects[&(m, o)];

        self.objects[id.0] = object;
        self.meta[id.0] = meta;

        Ok(())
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
        value: &'a ast::Value,
        class: Result<(usize, usize), (Name, String)>,
        name: Option<Name>,
        context: &Context,
    ) -> Result<(Object, Meta), String> {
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
        let mut meta = Meta {
            key: None,
            depth: 1,
            settings: Vec::new(),
        };

        let (m, c) = match class {
            Ok(found) => found,
            Err((_, reason)) => {
                object.unresolved.push(self.unresolved(reason, context));

                return Ok((object, meta));
            }
        };

        let modules = self.modules;
        let class = &modules[m].object_classes[c];
        let subject = capitalize(&context.owner);

        if self.is_parameterized((m, c)) {
            object.unresolved.push(self.unresolved(
                format!(
                    "its class '{}' is parameterized, which is not supported",
                    class.name
                ),
                context,
            ));

            return Ok((object, meta));
        }

        let fields = match value {
            ast::Value::Object(fields) => fields,
            ast::Value::UnresolvedObject(text) if self.reads_as_object(text, (m, c)) => {
                // Left unread for how deep it is, as an object in many
                // others.
                object
                    .unresolved
                    .push(self.unresolved("it is nested too deep to be read".to_string(), context));

                return Ok((object, meta));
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

                return Ok((object, meta));
            }
            ast::Value::Identifier(other) => {
                // An object that is another, `a OP ::= b`.
                let mut problems = Vec::new();
                let (setting, _) =
                    self.object_by_name(other, (m, c), context, &subject, &mut problems)?;

                object.unresolved.extend(problems);

                if let Setting::Object(other) = setting {
                    object.settings = self.objects[other.0].settings.clone();
                    meta = self.meta[other.0].clone();
                }

                return Ok((object, meta));
            }
            _ => {
                object
                    .unresolved
                    .push(self.unresolved("it is not read".to_string(), context));

                return Ok((object, meta));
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

            return Ok((object, meta));
        }

        // A field given twice (X.681 11.5 has each once).
        if let Some(twice) = fields
            .iter()
            .enumerate()
            .find(|(at, field)| fields[..*at].iter().any(|before| before.name == field.name))
            .map(|(_, field)| &field.name)
        {
            self.warn(
                OBJECT_NOT_OF_SYNTAX,
                format!("{subject} gives field '{twice}' twice"),
                context,
            );
            object
                .unresolved
                .push(self.unresolved(format!("it gives field '{twice}' twice"), context));

            return Ok((object, meta));
        }

        // What each setting is as written, should it not be followed.
        let mut written: Vec<&'a ast::Value> = Vec::new();

        for (f, field) in class.fields.iter().enumerate() {
            let given = fields.iter().find(|given| given.name == field.name);

            match given {
                Some(given) => {
                    let subject = format!("Setting '{}' of {}", field.name, context.owner);
                    let mut problems = Vec::new();
                    let (setting, setting_meta) = self.setting(
                        &given.setting,
                        given.source.text.as_deref(),
                        (m, c),
                        f,
                        context,
                        &subject,
                        &mut problems,
                    )?;

                    object.unresolved.extend(problems);
                    object.settings.push(FieldSetting {
                        field: field.name.clone(),
                        setting,
                        from_default: false,
                    });
                    meta.settings.push(setting_meta);
                    written.push(&given.setting);
                }
                None if field.default.is_some() => {
                    let (setting, setting_meta, problems) = self.default(m, c, f)?;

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
                    meta.settings.push(setting_meta);
                    written.push(field.default.as_ref().unwrap());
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

        self.finish(&mut object, &mut meta, &written, context);

        Ok((object, meta))
    }

    /// Tells how deep the objects in an object are, leaves out those
    /// deeper than `DEPTH`, and gives it its key.
    fn finish(
        &mut self,
        object: &mut Object,
        meta: &mut Meta,
        written: &[&ast::Value],
        context: &Context,
    ) {
        let depth_of = |builder: &Self, setting: &Setting| match setting {
            Setting::Object(id) => builder.meta[id.0].depth,
            Setting::ObjectSet(id) => builder.set_meta[id.0].depth,
            _ => 0,
        };
        let depth = 1 + object
            .settings
            .iter()
            .map(|setting| depth_of(self, &setting.setting))
            .max()
            .unwrap_or(0);

        meta.depth = depth;

        if depth > DEPTH {
            let mut cut = Vec::new();

            for (index, setting) in object.settings.iter_mut().enumerate() {
                if matches!(setting.setting, Setting::Object(_) | Setting::ObjectSet(_)) {
                    setting.setting = Setting::Unresolved(written[index].clone());
                    meta.settings[index].key = None;
                    cut.push(format!("setting '{}': ", setting.field));
                }
            }

            // What told of the objects and sets left out.
            object.unresolved.retain(|problem| {
                !cut.iter().any(|prefix| {
                    problem
                        .reason
                        .strip_prefix(prefix.as_str())
                        .is_some_and(|rest| rest.ends_with(" is not resolved"))
                })
            });

            object.unresolved.push(self.unresolved(
                format!(
                    "it has objects in it more than {DEPTH} levels deep, which are not followed"
                ),
                context,
            ));
            meta.depth = 1;
        }

        meta.key = None;

        if !object.is_resolved() {
            return;
        }

        let mut key = format!("{}.{}", object.class.module, object.class.name);

        for (setting, setting_meta) in object.settings.iter().zip(&meta.settings) {
            let Some(setting_key) = setting_meta.key else {
                return;
            };

            key.push_str(&format!("|{}={setting_key}", setting.field));
        }

        meta.key = Some(self.intern(key));
    }

    /// The setting of field `f` of `class`, as the syntax tree has it,
    /// with the text of a value as written. What is not resolved is put
    /// in `problems`.
    #[allow(clippy::too_many_arguments)]
    fn setting(
        &mut self,
        value: &'a ast::Value,
        text: Option<&str>,
        (m, c): (usize, usize),
        f: usize,
        context: &Context,
        subject: &str,
        problems: &mut Vec<Unresolved>,
    ) -> Result<(Setting, SettingMeta), String> {
        let field = &self.modules[m].object_classes[c].fields[f];
        let field_name = field.name.clone();
        let mut meta = SettingMeta {
            module: context.module,
            key: None,
            atomic: false,
        };
        let unresolved = |builder: &Self, problems: &mut Vec<Unresolved>, reason: String| {
            problems.push(builder.unresolved(format!("setting '{field_name}': {reason}"), context));

            Ok((Setting::Unresolved(value.clone()), meta))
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
        // Tells what is not resolved in an object or a set in a setting.
        let mut inner = Vec::new();

        let result = match field.kind() {
            FieldKind::Type => match value {
                ast::Value::Type(type_) => {
                    let setting = self.type_setting(type_, context, subject, &mut inner);

                    meta.key = self.type_setting_key(&setting, context.module);

                    Ok((setting, meta))
                }
                // A name of what is not a type.
                ast::Value::Identifier(name)
                    if let Some(section) = self.found_as(
                        context.module,
                        name,
                        &[Section::Object, Section::ObjectSet, Section::Value],
                    ) =>
                {
                    let what = section.what();

                    self.warn(
                        SETTING_OF_WRONG_KIND,
                        format!("{subject} is '{name}', which is {what}, not a type"),
                        context,
                    );

                    unresolved(self, problems, format!("'{name}' is {what}, not a type"))
                }
                ast::Value::Number(_)
                | ast::Value::Bool(_)
                | ast::Value::Str(_)
                | ast::Value::Identifier(_)
                | ast::Value::BinaryString(_)
                | ast::Value::HexString(_)
                | ast::Value::PlusInfinity
                | ast::Value::MinusInfinity
                | ast::Value::NotANumber => wrong_kind(self, problems, "a value"),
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
                    Ok(value) => {
                        let (key, atomic) = self.value_key(&value, m, c, f, context.module);

                        meta.key = key.map(|key| self.intern(key));
                        meta.atomic = atomic;

                        Ok((Setting::Value(value), meta))
                    }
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
                        let (setting, key) =
                            self.object_by_name(name, class, context, subject, &mut inner)?;

                        meta.key = key;

                        Ok((setting, meta))
                    }
                    ast::Value::Object(_) | ast::Value::UnresolvedObject(_) => {
                        let context = Context {
                            owner: format!("the object of {}", lower(subject)),
                            ..context.clone()
                        };
                        let (object, object_meta) =
                            self.object(value, Ok(class), None, &context)?;
                        let resolved = object.is_resolved();

                        meta.key = object_meta.key;

                        let id = self.push_object(object, object_meta);

                        if !resolved {
                            inner.push(self.unresolved(
                                "the object in it is not resolved".to_string(),
                                &context,
                            ));
                        }

                        Ok((Setting::Object(id), meta))
                    }
                    // A name that is not of an object, as that of a set.
                    ast::Value::Type(type_)
                        if is_plain(type_) && matches!(type_.body, Body::Referenced(_)) =>
                    {
                        let Body::Referenced(name) = &type_.body else {
                            unreachable!()
                        };
                        let what = self
                            .found_as(
                                context.module,
                                name,
                                &[Section::ObjectSet, Section::Type, Section::Class],
                            )
                            .map(Section::what)
                            .unwrap_or("a type");

                        self.warn(
                            SETTING_OF_WRONG_KIND,
                            format!("{subject} is '{name}', which is {what}, not an object"),
                            context,
                        );

                        unresolved(self, problems, format!("'{name}' is {what}, not an object"))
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
                        let context = Context {
                            owner: lower(subject),
                            ..context.clone()
                        };
                        let (set, set_meta) = self.set(members, Ok(class), None, &context)?;
                        let resolved = set.is_resolved();

                        meta.key = set_meta.key;

                        let id = self.push_set(set, set_meta);

                        if !resolved {
                            inner.push(self.unresolved(
                                "the object set in it is not resolved".to_string(),
                                &context,
                            ));
                        }

                        Ok((Setting::ObjectSet(id), meta))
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
        };

        problems.extend(inner.into_iter().map(|problem| Unresolved {
            reason: format!("setting '{field_name}': {}", problem.reason),
            place: problem.place,
        }));

        result
    }

    /// Whether the text of an object that was left unread is an object
    /// of class `c` of module `m`, read again from where it begins, as
    /// one left unread only for how deep it is in others is, or has in it
    /// what is too deep to be read.
    fn reads_as_object(&self, text: &str, (m, c): (usize, usize)) -> bool {
        let class = &self.modules[m].object_classes[c];
        let mut reader = Reader::new(self);
        let read = read_text(&format!("{{{text}}}"), |i| {
            read_object(i, &mut reader, m, class)
        });

        read.is_some() || reader.unreadable
    }

    /// The class of an object field or an object-set field.
    fn field_class(&self, m: usize, c: usize, f: usize) -> Option<(usize, usize)> {
        let name = self.modules[m].object_classes[c].fields[f]
            .class_name
            .as_deref()?;

        self.find_class(m, name)
    }

    /// The object `name` set to a field of class `class`, and its key.
    fn object_by_name(
        &mut self,
        name: &str,
        class: (usize, usize),
        context: &Context,
        subject: &str,
        problems: &mut Vec<Unresolved>,
    ) -> Result<(Setting, Option<u32>), String> {
        let unresolved = |builder: &Self, problems: &mut Vec<Unresolved>, reason: String| {
            problems.push(builder.unresolved(reason, context));

            Ok((
                Setting::Unresolved(ast::Value::Identifier(name.to_string())),
                None,
            ))
        };

        match self.find(context.module, name, Section::Object) {
            Found::At(m, o) => {
                let id = self.named_objects[&(m, o)];
                let object = &self.objects[id.0];
                let expected = self.class_name(class);

                if object.class != expected && self.find_class_of_object(m, o).is_some() {
                    let other = object.class.name.clone();

                    self.warn(
                        SETTING_OF_WRONG_KIND,
                        format!(
                            "{subject} is object '{name}', which is of class '{other}', not of \
                             class '{}'",
                            expected.name
                        ),
                        context,
                    );

                    return unresolved(
                        self,
                        problems,
                        format!(
                            "object '{name}' is of class '{other}', not '{}'",
                            expected.name
                        ),
                    );
                }

                if !object.is_resolved() {
                    problems
                        .push(self.unresolved(format!("object '{name}' is not resolved"), context));
                }

                Ok((Setting::Object(id), self.meta[id.0].key))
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

        // A field of a class, `OP.&Result`, and a type that is built in,
        // whether the compiler supports it or not.
        if name.contains('.') || name.contains('&') || crate::compile::is_x680_type_name(name) {
            return Setting::Type(TypeSetting::Other(type_.clone()));
        }

        let unresolved = |builder: &Self, problems: &mut Vec<Unresolved>, reason: String| {
            problems.push(builder.unresolved(reason, context));

            Setting::Unresolved(ast::Value::Type(Box::new(type_.clone())))
        };

        let found = match &type_.common.module_name {
            Some(module) => match self.lookup.module(module) {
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

    /// The key of a type setting written in `module`: what tells it from
    /// one that is not the same.
    fn type_setting_key(&mut self, setting: &Setting, module: usize) -> Option<u32> {
        let key = match setting {
            Setting::Type(TypeSetting::Reference(name)) => {
                format!("reference {} {}", name.module, name.name)
            }
            Setting::Type(TypeSetting::ReferenceWith { type_, .. } | TypeSetting::Other(type_)) => {
                format!("type {}", self.type_key(type_, module)?)
            }
            _ => return None,
        };

        Some(self.intern(key))
    }

    /// What tells a type written in `module` from one that is not the
    /// same: its tree with the names in it told with their modules, and
    /// the tagging of the module, or `None` if a name in it is not found
    /// or is of a value.
    fn type_key(&self, type_: &Type, module: usize) -> Option<String> {
        let mut tree = with_form(Form::SyntaxTree, || type_.to_tree());

        self.qualify(&mut tree, module)?;
        without_places(&mut tree);

        let environment = &self.modules[module];

        Some(format!(
            "{:?} {} {tree}",
            environment.tags, environment.extensibility_implied
        ))
    }

    /// Tells the names of types in a tree with the modules that define
    /// them, or `None` if one is not found, or the tree names a value.
    fn qualify(&self, tree: &mut Json, module: usize) -> Option<()> {
        match tree {
            Json::Object(map) => {
                match map.get("kind").and_then(Json::as_str) {
                    Some("ReferencedType") => {
                        if map.get("actual_parameters").is_some_and(|p| !p.is_null()) {
                            return None;
                        }

                        let name = map.get("name")?.as_str()?.to_string();
                        let from = match map.remove("module_name") {
                            Some(Json::String(name)) => self.lookup.module(&name)?,
                            _ => module,
                        };
                        let qualified = if let Some((class, field)) = name.split_once('.') {
                            let (m, c) = self.find_class(from, class)?;

                            format!(
                                "{}.{}.{field}",
                                self.modules[m].name, self.modules[m].object_classes[c].name
                            )
                        } else if crate::compile::is_x680_type_name(&name) {
                            name
                        } else {
                            let (m, t) = self.lookup.at(from, Section::Type, &name)?;

                            format!("{}.{}", self.modules[m].name, self.modules[m].types[t].name)
                        };

                        map.insert("name".to_string(), Json::String(qualified));
                    }
                    Some("ComponentsOf") => {
                        let name = map.get("type_name")?.as_str()?;
                        let (m, t) = self.lookup.at(module, Section::Type, name)?;
                        let qualified =
                            format!("{}.{}", self.modules[m].name, self.modules[m].types[t].name);

                        map.insert("type_name".to_string(), Json::String(qualified));
                    }
                    Some(
                        "Identifier"
                        | "TableConstraint"
                        | "Object"
                        | "ObjectSet"
                        | "UnresolvedObject"
                        | "UnsupportedValue"
                        | "UnsupportedConstraint"
                        | "UserDefinedConstraint",
                    ) => return None,
                    _ => {}
                }

                if map.get("parameters").is_some_and(|p| !p.is_null()) {
                    return None;
                }

                for value in map.values_mut() {
                    self.qualify(value, module)?;
                }

                Some(())
            }
            Json::Array(items) => items
                .iter_mut()
                .try_for_each(|item| self.qualify(item, module)),
            _ => Some(()),
        }
    }

    /// The type a type setting is, and the module it is written in.
    fn type_of_setting<'s>(
        &'s self,
        setting: &'s TypeSetting,
        module: usize,
    ) -> Option<(&'s Type, usize)> {
        match setting {
            TypeSetting::Reference(name) => {
                let m = self.lookup.module(&name.module)?;
                let t = self.lookup.defined(m, Section::Type, &name.name)?;

                Some((&self.modules[m].types[t].type_, m))
            }
            TypeSetting::ReferenceWith { type_, .. } | TypeSetting::Other(type_) => {
                Some((type_, module))
            }
        }
    }

    /// A type past the references with no more than a name that it is,
    /// its module, and the type assignment it is, if it is one.
    fn unfold<'s>(
        &'s self,
        type_: &'s Type,
        module: usize,
    ) -> (&'s Type, usize, Option<(usize, usize)>) {
        let (mut type_, mut module, mut assignment) = (type_, module, None);

        for _ in 0..REFERENCES {
            let Body::Referenced(name) = &type_.body else {
                break;
            };

            if !is_plain(type_)
                || name.contains('.')
                || name.contains('&')
                || crate::compile::is_x680_type_name(name)
            {
                break;
            }

            let from = match &type_.common.module_name {
                Some(name) => match self.lookup.module(name) {
                    Some(from) => from,
                    None => break,
                },
                None => module,
            };
            let Some((m, t)) = self.lookup.at(from, Section::Type, name) else {
                break;
            };

            (type_, module, assignment) = (&self.modules[m].types[t].type_, m, Some((m, t)));
        }

        (type_, module, assignment)
    }

    /// Whether two types are surely different: of different kinds, or
    /// with members of different names, or of types that are. What it
    /// can not tell is not different.
    fn types_differ(
        &self,
        (a, ma): (&Type, usize),
        (b, mb): (&Type, usize),
        steps: &mut usize,
        depth: usize,
    ) -> bool {
        if *steps == 0 || depth > DEPTH {
            return false;
        }

        *steps -= 1;

        let (a, ma, ra) = self.unfold(a, ma);
        let (b, mb, rb) = self.unfold(b, mb);

        if ra.is_some() && ra == rb {
            return false;
        }

        // A tag, a constraint or parameters may or may not make two types
        // the same.
        if !is_plain(a) || !is_plain(b) {
            return false;
        }

        match (kind_of(a), kind_of(b)) {
            (Some(x), Some(y)) if x != y => return true,
            (Some(_), Some(_)) => {}
            _ => return false,
        }

        match (&a.body, &b.body) {
            (Body::Sequence(x), Body::Sequence(y))
            | (Body::Set(x), Body::Set(y))
            | (Body::Choice(x), Body::Choice(y)) => {
                self.members_differ((x, ma), (y, mb), steps, depth)
            }
            (Body::SequenceOf(x, _), Body::SequenceOf(y, _))
            | (Body::SetOf(x, _), Body::SetOf(y, _)) => {
                self.types_differ((x, ma), (y, mb), steps, depth + 1)
            }
            (Body::Enumerated(x), Body::Enumerated(y)) => {
                let names = |items: &[ast::EnumItem]| -> Vec<Option<String>> {
                    items
                        .iter()
                        .map(|item| match item {
                            ast::EnumItem::Number(number) => Some(number.name.clone()),
                            ast::EnumItem::ExtensionMarker => None,
                        })
                        .collect()
                };

                names(x) != names(y)
            }
            _ => false,
        }
    }

    /// Whether the members of two SEQUENCE, SET or CHOICE types are surely
    /// different.
    fn members_differ(
        &self,
        (x, mx): (&[MemberItem], usize),
        (y, my): (&[MemberItem], usize),
        steps: &mut usize,
        depth: usize,
    ) -> bool {
        // What can be compared: members and extension markers.
        let plain = |items: &[MemberItem]| {
            items
                .iter()
                .all(|item| matches!(item, MemberItem::Member(_) | MemberItem::ExtensionMarker))
        };

        if !plain(x) || !plain(y) {
            return false;
        }

        if x.len() != y.len() {
            return true;
        }

        let mut pairs = Vec::new();

        for (a, b) in x.iter().zip(y) {
            match (a, b) {
                (MemberItem::ExtensionMarker, MemberItem::ExtensionMarker) => {}
                (MemberItem::Member(a), MemberItem::Member(b)) => {
                    if a.name != b.name
                        || a.optional != b.optional
                        || a.default.is_some() != b.default.is_some()
                    {
                        return true;
                    }

                    pairs.push((&a.type_, &b.type_));
                }
                _ => return true,
            }
        }

        pairs
            .into_iter()
            .any(|(a, b)| self.types_differ((a, mx), (b, my), steps, depth + 1))
    }

    // ------------------------------------------------------------------
    // Values

    /// What the value field `f` of class `c` of module `m` takes, as the
    /// compiler resolved its type.
    fn simple(&mut self, m: usize, c: usize, f: usize) -> Rc<Simple> {
        if let Some(simple) = self.simple.get(&(m, c, f)) {
            return simple.clone();
        }

        let simple = Rc::new(self.find_simple(m, c, f));

        self.simple.insert((m, c, f), simple.clone());

        simple
    }

    fn find_simple(&self, m: usize, c: usize, f: usize) -> Simple {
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
                name if is_restricted_string_type(name) => Simple::Text(name.to_string()),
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
                Body::Sequence(_)
                | Body::Set(_)
                | Body::Choice(_)
                | Body::SequenceOf(..)
                | Body::SetOf(..) => return Simple::Other(Some(type_.type_name())),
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
    fn raw(&mut self, value: &ast::Value, text: Option<&str>, m: usize, c: usize, f: usize) -> Raw {
        let simple = self.simple(m, c, f);
        let builtin = match &*simple {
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
        &mut self,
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
            match &*simple {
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
                Found::Nowhere => match &*simple {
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

        match (&*simple, raw) {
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
            (Simple::Other(Some(name)), raw) if !of_form(name, &raw) => not_of_type(&raw),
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

    /// What tells a value of field `f` of class `c` of module `m`,
    /// written in `module`, from another: a key, if the value is told
    /// in full, and whether two values with different keys are surely
    /// different.
    fn value_key(
        &mut self,
        value: &SettingValue,
        m: usize,
        c: usize,
        f: usize,
        module: usize,
    ) -> (Option<String>, bool) {
        let key = match value {
            SettingValue::Boolean(value) => format!("boolean {value}"),
            SettingValue::Integer(number) => format!("integer {number}"),
            SettingValue::Enumerated(name) => format!("enumerated {name}"),
            SettingValue::String(text) => format!("string {}", Json::from(text.as_str())),
            SettingValue::Null => "null".to_string(),
            SettingValue::Other(value) => {
                if self.simple(m, c, f).is_object_identifier() {
                    return match self.arcs(value, module, 0) {
                        Some(arcs) => (Some(format!("arcs {arcs:?}")), true),
                        None => (None, false),
                    };
                }

                let mut tree = value.to_tree();

                if has_names(&tree) {
                    return (None, false);
                }

                without_places(&mut tree);

                // The same value written twice is the same; two values
                // written differently may be too.
                return (Some(format!("value {tree}")), false);
            }
        };

        (Some(key), true)
    }

    /// The arcs of an OBJECT IDENTIFIER or a RELATIVE-OID value written
    /// in `module`, with the values it names followed, or `None` if a
    /// name in it is not found.
    fn arcs(&self, value: &ast::Value, module: usize, references: usize) -> Option<Vec<u128>> {
        if references > REFERENCES {
            return None;
        }

        let arc = |value: &ast::Value| match value {
            ast::Value::Number(number) => number.as_u64().map(u128::from),
            _ => None,
        };

        match value {
            ast::Value::Identifier(name) => {
                let (m, v) = self.lookup.at(module, Section::Value, name)?;

                self.arcs(&self.modules[m].values[v].value, m, references + 1)
            }
            ast::Value::List(components) => {
                let mut arcs = Vec::new();

                for (index, component) in components.iter().enumerate() {
                    match component {
                        ast::Value::NamedValue(_, number) => arcs.push(arc(number)?),
                        ast::Value::Identifier(name) => {
                            // A value by reference begins it (X.680 32.3);
                            // a name of X.660 is a number.
                            match self.lookup.at(module, Section::Value, name) {
                                Some((m, v)) if index == 0 => arcs.extend(self.arcs(
                                    &self.modules[m].values[v].value,
                                    m,
                                    references + 1,
                                )?),
                                _ => arcs.push(named_arc(&arcs, name)?),
                            }
                        }
                        other => arcs.push(arc(other)?),
                    }
                }

                Some(arcs)
            }
            _ => None,
        }
    }

    /// How a value of field `f` of class `c` of module `m`, written in
    /// `module`, is told in a message.
    fn describe_value(
        &mut self,
        value: &SettingValue,
        m: usize,
        c: usize,
        f: usize,
        module: usize,
    ) -> String {
        match value {
            SettingValue::Boolean(true) => "TRUE".to_string(),
            SettingValue::Boolean(false) => "FALSE".to_string(),
            SettingValue::Integer(number) => number.to_string(),
            SettingValue::Enumerated(name) => name.clone(),
            SettingValue::String(text) => format!("\"{text}\""),
            SettingValue::Null => "NULL".to_string(),
            SettingValue::Other(value) => {
                if self.simple(m, c, f).is_object_identifier()
                    && let Some(arcs) = self.arcs(value, module, 0)
                {
                    let arcs: Vec<String> = arcs.iter().map(u128::to_string).collect();

                    return format!("{{ {} }}", arcs.join(" "));
                }

                notation(value)
            }
        }
    }

    // ------------------------------------------------------------------
    // Object sets

    /// The object-set assignment `s` of module `m`, in its place.
    fn named_set(&mut self, m: usize, s: usize) -> Result<(), String> {
        let modules = self.modules;
        let assignment = &modules[m].object_sets[s];
        let context = Context {
            module: m,
            location: assignment.location,
            owner: format!(
                "object set '{}' in module '{}'",
                assignment.name, modules[m].name
            ),
        };
        let name = Name::new(&modules[m].name, &assignment.name);
        let (set, meta) = match assignment.source.parameterized {
            // Its class may be a dummy parameter, and so may its members.
            true => {
                let class = self
                    .find_class(m, &assignment.class_name)
                    .map(|found| self.class_name(found))
                    .unwrap_or_else(|| Name::new(&modules[m].name, &assignment.class_name));
                let set = ObjectSet {
                    name: Some(name),
                    place: self.place(assignment.location),
                    class,
                    objects: Vec::new(),
                    extensible: false,
                    unresolved: vec![self.unresolved(
                        "it is parameterized, which is not supported".to_string(),
                        &context,
                    )],
                };

                (set, SetMeta::default())
            }
            false => self.telling(Item::ObjectSet(m, s), |builder| {
                let class = builder.class_of(m, &assignment.class_name, &context);

                builder.set(&assignment.members, class, Some(name), &context)
            })?,
        };
        let id = self.named_sets[&(m, s)];

        self.sets[id.0] = set;
        self.set_meta[id.0] = meta;

        Ok(())
    }

    /// A set of the members `members`, flattened, of `class`.
    fn set(
        &mut self,
        members: &'a [ast::Value],
        class: Result<(usize, usize), (Name, String)>,
        name: Option<Name>,
        context: &Context,
    ) -> Result<(ObjectSet, SetMeta), String> {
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
        let mut meta = SetMeta::default();

        let class = match class {
            Ok(found) => found,
            Err((_, reason)) => {
                set.unresolved.push(self.unresolved(reason, context));

                return Ok((set, meta));
            }
        };

        if self.is_parameterized(class) {
            set.unresolved.push(self.unresolved(
                format!(
                    "its class '{}' is parameterized, which is not supported",
                    set.class.name
                ),
                context,
            ));

            return Ok((set, meta));
        }

        let mut members_of = Members::default();

        for member in members {
            match member {
                ast::Value::ExtensionMarker => set.extensible = true,
                ast::Value::Str(name) => {
                    self.member_by_name(name, class, &mut set, &mut members_of, context)?;
                }
                ast::Value::Object(_) | ast::Value::UnresolvedObject(_) => {
                    let inner = Context {
                        owner: format!("an object in {}", context.owner),
                        ..context.clone()
                    };
                    let (object, object_meta) = self.object(member, Ok(class), None, &inner)?;
                    let resolved = object.is_resolved();
                    let id = self.push_object(object, object_meta);

                    if !resolved {
                        set.unresolved.push(
                            self.unresolved("an object in it is not resolved".to_string(), context),
                        );
                    }

                    self.add(&mut set, &mut members_of, id, context);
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

        if !members_of.over {
            self.check_unique(&mut set, class, context)?;
        }

        meta.depth = set
            .objects
            .iter()
            .map(|id| self.meta[id.0].depth)
            .max()
            .unwrap_or(0);

        if set.is_resolved() {
            let mut keys = Vec::new();

            for id in &set.objects {
                match self.meta[id.0].key {
                    Some(key) => keys.push(key),
                    None => return Ok((set, meta)),
                }
            }

            keys.sort_unstable();
            keys.dedup();
            meta.key = Some(self.intern(format!("set {} {keys:?}", set.extensible)));
        }

        Ok((set, meta))
    }

    /// Adds object `id` to `set` if it is not in it already: the same
    /// object, or one that is surely the same.
    fn add(&mut self, set: &mut ObjectSet, members: &mut Members, id: ObjectId, context: &Context) {
        if members.over {
            return;
        }

        if self.flattened == 0 {
            members.over = true;
            set.unresolved.push(self.unresolved(
                format!(
                    "the object sets of the specification have more than {FLATTENED} objects in \
                     all, which are not followed"
                ),
                context,
            ));

            return;
        }

        self.flattened -= 1;

        if !members.ids.insert(id) {
            return;
        }

        if let Some(key) = self.meta[id.0].key
            && !members.keys.insert(key)
        {
            return;
        }

        set.objects.push(id);
    }

    /// A member of a set that is a name, of an object or of a set.
    fn member_by_name(
        &mut self,
        name: &str,
        class: (usize, usize),
        set: &mut ObjectSet,
        members: &mut Members,
        context: &Context,
    ) -> Result<(), String> {
        let subject = capitalize(&context.owner);
        let expected = self.class_name(class);
        let mut elsewhere = None;

        for section in Self::member_sections(name) {
            let (m, index) = match self.find(context.module, name, section) {
                Found::At(m, index) => (m, index),
                Found::Elsewhere(from) => {
                    elsewhere = Some(from);
                    continue;
                }
                Found::Nowhere => continue,
            };

            let (other_class, what) = match section {
                Section::Object => (self.find_class_of_object(m, index), "an object"),
                _ => {
                    if !self.named_sets.contains_key(&(m, index)) {
                        continue;
                    }

                    (self.find_class_of_set(m, index), "an object set")
                }
            };

            if let Some(other) = other_class.map(|other| self.class_name(other))
                && other != expected
            {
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

            match section {
                Section::Object => {
                    let id = self.named_objects[&(m, index)];

                    if !self.objects[id.0].is_resolved() {
                        set.unresolved
                            .push(self.unresolved(format!("'{name}' is not resolved"), context));
                    }

                    self.add(set, members, id, context);
                }
                _ => {
                    let other = self.named_sets[&(m, index)];

                    set.extensible |= self.sets[other.0].extensible;

                    if !self.sets[other.0].is_resolved() {
                        set.unresolved
                            .push(self.unresolved(format!("'{name}' is not resolved"), context));
                    }

                    for at in 0..self.sets[other.0].objects.len() {
                        let id = self.sets[other.0].objects[at];

                        self.add(set, members, id, context);
                    }
                }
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

    /// Fails if two objects of a set that are surely different have
    /// surely the same value of a field that is UNIQUE (X.681 9.19).
    fn check_unique(
        &mut self,
        set: &mut ObjectSet,
        (m, c): (usize, usize),
        context: &Context,
    ) -> Result<(), String> {
        let unique: Vec<(usize, &str)> = self.modules[m].object_classes[c]
            .fields
            .iter()
            .enumerate()
            .filter(|(_, field)| field.unique)
            .map(|(f, field)| (f, field.name.as_str()))
            .collect();

        for (f, field) in unique {
            let mut seen: HashMap<u32, Vec<ObjectId>> = HashMap::new();

            for at in 0..set.objects.len() {
                let id = set.objects[at];
                let Some(index) = self.objects[id.0]
                    .settings
                    .iter()
                    .position(|setting| setting.field == field)
                else {
                    continue;
                };
                let Setting::Value(_) = &self.objects[id.0].settings[index].setting else {
                    continue;
                };
                let Some(key) = self.meta[id.0].settings[index].key else {
                    continue;
                };
                let before = seen.entry(key).or_default().clone();

                for first in before {
                    if self.compared == 0 {
                        set.unresolved.push(self.unresolved(
                            format!(
                                "the values of its UNIQUE fields are not checked, as objects \
                                 with the same value were compared for more than {COMPARED} \
                                 steps in all"
                            ),
                            context,
                        ));

                        return Ok(());
                    }

                    if self.compare(first, id, 0) != Answer::Different {
                        continue;
                    }

                    let label = |object: &Object| match &object.name {
                        Some(name) => format!("'{}'", name.name),
                        None => "an object written in it".to_string(),
                    };
                    let (a, b) = (label(&self.objects[first.0]), label(&self.objects[id.0]));
                    let objects = match a == b {
                        true => "two objects written in it".to_string(),
                        false => format!("objects {a} and {b}"),
                    };
                    let Setting::Value(value) = self.objects[id.0].settings[index].setting.clone()
                    else {
                        unreachable!()
                    };
                    let module = self.meta[id.0].settings[index].module;

                    return Err(format!(
                        "{} has {objects} with the same value {} of field '{field}', which is \
                         UNIQUE{}.",
                        capitalize(&context.owner),
                        self.describe_value(&value, m, c, f, module),
                        self.place_text(context.location)
                    ));
                }

                seen.entry(key).or_default().push(id);
            }
        }

        Ok(())
    }

    /// Whether two objects are surely the same, surely different, or
    /// neither as far as the compiler can tell.
    fn compare(&mut self, a: ObjectId, b: ObjectId, depth: usize) -> Answer {
        if a == b {
            return Answer::Same;
        }

        if let (Some(x), Some(y)) = (self.meta[a.0].key, self.meta[b.0].key)
            && x == y
        {
            return Answer::Same;
        }

        if depth > DEPTH || self.compared == 0 {
            return Answer::Unknown;
        }

        self.compared -= 1;

        let (x, y) = (&self.objects[a.0], &self.objects[b.0]);

        if x.class != y.class {
            return Answer::Unknown;
        }

        let resolved = x.is_resolved() && y.is_resolved();
        let mut fields: Vec<&str> = x.settings.iter().map(|s| s.field.as_str()).collect();

        fields.extend(
            y.settings
                .iter()
                .map(|s| s.field.as_str())
                .filter(|field| x.setting(field).is_none()),
        );

        let fields: Vec<String> = fields.into_iter().map(str::to_string).collect();
        let mut answer = Answer::Same;

        for field in fields {
            let position = |object: &Object| object.settings.iter().position(|s| s.field == field);
            let (i, j) = (position(&self.objects[a.0]), position(&self.objects[b.0]));
            let found = match (i, j) {
                (Some(i), Some(j)) => self.compare_settings((a, i), (b, j), depth),
                // A field set in one and not in the other, as an OPTIONAL
                // one.
                _ if resolved => Answer::Different,
                _ => Answer::Unknown,
            };

            match found {
                Answer::Different => return Answer::Different,
                Answer::Unknown => answer = Answer::Unknown,
                Answer::Same => {}
            }
        }

        answer
    }

    fn compare_settings(
        &mut self,
        (a, i): (ObjectId, usize),
        (b, j): (ObjectId, usize),
        depth: usize,
    ) -> Answer {
        let (x, mx) = (
            &self.objects[a.0].settings[i].setting,
            self.meta[a.0].settings[i],
        );
        let (y, my) = (
            &self.objects[b.0].settings[j].setting,
            self.meta[b.0].settings[j],
        );

        if let (Some(kx), Some(ky)) = (mx.key, my.key)
            && kx == ky
        {
            return Answer::Same;
        }

        match (x, y) {
            (Setting::Value(_), Setting::Value(_)) => {
                match mx.key.is_some() && my.key.is_some() && mx.atomic && my.atomic {
                    true => Answer::Different,
                    false => Answer::Unknown,
                }
            }
            (Setting::Type(x), Setting::Type(y)) => {
                let (Some(x), Some(y)) = (
                    self.type_of_setting(x, mx.module),
                    self.type_of_setting(y, my.module),
                ) else {
                    return Answer::Unknown;
                };
                let mut steps = self.compared.min(4096);
                let before = steps;
                let differ = self.types_differ(x, y, &mut steps, 0);

                self.compared -= before - steps;

                match differ {
                    true => Answer::Different,
                    false => Answer::Unknown,
                }
            }
            (Setting::Object(x), Setting::Object(y)) => {
                let (x, y) = (*x, *y);

                self.compare(x, y, depth + 1)
            }
            (Setting::ObjectSet(x), Setting::ObjectSet(y)) if x == y => Answer::Same,
            _ => Answer::Unknown,
        }
    }
}

/// What a set being flattened has.
#[derive(Default)]
struct Members {
    ids: HashSet<ObjectId>,
    keys: HashSet<u32>,
    /// Whether it has met the limit of `FLATTENED`.
    over: bool,
}
