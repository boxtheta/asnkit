// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The information object classes, the objects and the object sets of a
//! specification (X.681), with the work of reading them done: names
//! followed through imports, values converted by the types of their
//! fields, and object sets flattened. A default of a field is held once,
//! by its class, and [`InformationObjects::setting()`] gives it for an
//! object that gives no setting of the field.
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
//! forms it does not read), which the compiler warns of as a `NotRead`,
//! once for each assignment and once for each module not given, what
//! meets one of the limits below, and what is wrong in the
//! specification, which the compiler also warns of. An
//! object or a set that has an object or a set in it that is not resolved
//! tells so in a line of its own, which names it, so an object or a set
//! is resolved if its `unresolved` is empty.
//!
//! The limits, which no specification of the tests and the examples comes
//! near, and which keep a specification made to be slow from being so:
//!
//! - Objects in objects are followed 64 levels deep, by name as when
//!   written in place, and two types are compared 64 levels deep. An
//!   object with objects deeper in it does not have them: its settings of
//!   them are [`Setting::Unresolved`]. Two objects of a set whose types
//!   are not told apart within the depth are taken for two that may be
//!   the same.
//! - Types, values and objects are read nested 64 levels deep, as the
//!   parser reads them: a value deeper is an error of the parser, and an
//!   object with what is deeper in it is not read.
//! - Values in values, in braces and by reference, are checked 256
//!   levels deep (`values.rs`).
//! - The object sets of a specification, with the objects of the sets in
//!   them, have 1 048 576 objects in all at most. A set that would have
//!   more has those it had before, and the values of its `UNIQUE` fields
//!   are not checked.
//! - Objects of a set with the same value of a `UNIQUE` field are
//!   compared for 16 777 216 steps in all, a step for each pair of
//!   objects, each setting and each type compared and each reference to
//!   a type followed. A set whose objects are not all compared, as the
//!   steps are spent, is not checked further.
//! - A setting in a form the compiler knows it does not read, which is
//!   skipped, is tried to end at 16 places in an object, before each
//!   word of the syntax that may come after it, until the rest of the
//!   object matches. An object that would need more is not read.
//!
//! What meets a limit is not resolved, with a reason that says so, and
//! the compiler warns of it, with a warning of the kind `LimitReached`
//! that names the limit, what meets it and what is not checked. Of the
//! warnings of one limit, the first five are told, and then how many
//! more there are.
//!
//! Values by reference and types by reference are followed however many
//! there are: a value defined by itself, through others or not, is not a
//! value. A value setting, or a `DEFAULT` of a field, that is surely not
//! a value of the type of its field is an error of the specification, as
//! any value that is not of its type is (`values.rs`); one the compiler
//! can not judge, as of a form it does not read, is not resolved, and
//! told as a `NotRead`.

use crate::Warning;
use crate::ast::{self, Body, FieldKind, Form, Location, MemberItem, Module, Type, with_form};
use crate::compile::{Compiler, capitalize, cycles};

use crate::grammar::{ClassReads, Classes, DEPTH, Reader, STOPS_TRIED, read_object, read_text};
use crate::lookup::{Found, Section};
use crate::values::{Kind, Problem, Typed, VALUE_DEPTH, Values, notation};
use num_bigint::BigInt;
use serde_json::Value as Json;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// The kinds of the warnings told of objects.
const UNKNOWN_OBJECT_CLASS: &str = "UnknownObjectClass";
const OBJECT_NOT_OF_SYNTAX: &str = "ObjectNotOfSyntax";
const UNKNOWN_TYPE: &str = "UnknownType";
const SETTING_OF_WRONG_KIND: &str = "SettingOfWrongKind";
const MISSING_SETTING: &str = "MissingSetting";
const UNKNOWN_OBJECT: &str = "UnknownObject";
pub(crate) const LIMIT_REACHED: &str = "LimitReached";
/// The kind of the warnings of what is valid ASN.1 that the compiler does
/// not read, which is not wrong.
pub(crate) const NOT_READ: &str = "NotRead";

/// How many warnings of each limit are told; of the others, how many.
const SHOWN: usize = 5;

/// How many names a message of a cycle lists.
const LISTED: usize = 5;

/// How many objects the object sets of a specification have in all, with
/// those of the sets in them.
const FLATTENED: usize = 1 << 20;

/// How many steps objects with the same value of a `UNIQUE` field are
/// compared for, in all.
const COMPARED: usize = 1 << 24;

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
#[non_exhaustive]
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
    /// How many steps of comparing objects were taken.
    steps: usize,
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

    /// The class of `object`, if its settings were read with it.
    pub fn class_of(&self, object: &Object) -> Option<&ObjectClass> {
        object.class_at.map(|at| &self.classes[at])
    }

    /// The setting of the field `name` of `object`, as `&code`: the one
    /// it gives, or else the default of its class.
    pub fn setting<'s>(&'s self, object: &'s Object, name: &str) -> Option<&'s Setting> {
        let Some(class) = self.class_of(object) else {
            return object.given(name);
        };
        let index = class.field_index(name)?;

        match object
            .settings
            .binary_search_by_key(&index, |given| given.index)
        {
            Ok(at) => Some(&object.settings[at].setting),
            Err(_) => class.fields[index].default.as_ref(),
        }
    }

    /// Whether `object` takes the default of its class for the field
    /// `name`, as it gives no setting of it.
    pub fn takes_default(&self, object: &Object, name: &str) -> bool {
        self.class_of(object).is_some_and(|class| {
            class
                .field(name)
                .is_some_and(|field| field.default.is_some())
                && object.given(name).is_none()
        })
    }

    /// The settings of `object`, the defaults of its class with them,
    /// in the order of the fields of the class.
    pub fn settings<'s>(&'s self, object: &'s Object) -> impl Iterator<Item = SettingOf<'s>> + 's {
        let class = self.class_of(object);
        let fields = class
            .map(|class| class.fields.as_slice())
            .unwrap_or_default();
        let mut given = object.settings.iter().peekable();

        fields.iter().enumerate().filter_map(move |(index, field)| {
            match given.next_if(|setting| setting.index == index) {
                Some(setting) => Some(SettingOf {
                    field,
                    setting: &setting.setting,
                    from_default: false,
                }),
                None => field.default.as_ref().map(|setting| SettingOf {
                    field,
                    setting,
                    from_default: true,
                }),
            }
        })
    }

    /// How many steps the compiler took to compare objects of a set
    /// with the same value of a `UNIQUE` field, of the 16 777 216 it may
    /// take (see the [module](self)): one for each pair of objects, each
    /// setting and each type compared, and each reference to a type
    /// followed. The tests count them.
    #[cfg(test)]
    pub(crate) fn comparison_steps(&self) -> usize {
        self.steps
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
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Name {
    pub module: String,
    pub name: String,
}

impl Name {
    /// The name `name` of an assignment of `module`.
    pub fn new(module: &str, name: &str) -> Name {
        Name {
            module: module.to_string(),
            name: name.to_string(),
        }
    }
}

/// Where something is: the file, if the input is files, the line and the
/// column, counted from 1.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub file: Option<String>,
    pub line: usize,
    pub column: usize,
}

impl Place {
    /// The place at `line` and `column` of `file`.
    pub fn new(file: Option<String>, line: usize, column: usize) -> Place {
        Place { file, line, column }
    }
}

/// Something that could not be resolved, what kind of thing it is, why,
/// and where.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unresolved {
    pub kind: UnresolvedKind,
    pub reason: String,
    pub place: Option<Place>,
}

impl Unresolved {
    /// What is not resolved, of `kind`, for `reason`, at `place`.
    pub fn new(kind: UnresolvedKind, reason: String, place: Option<Place>) -> Unresolved {
        Unresolved {
            kind,
            reason,
            place,
        }
    }
}

/// Why something could not be resolved.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnresolvedKind {
    /// It is valid ASN.1 that the compiler does not read, which is told as
    /// a `NotRead`, as a parameterized object or what is imported from a
    /// module that is not given.
    NotRead,
    /// It meets a limit of the compiler, which is told as a
    /// `LimitReached`.
    LimitReached,
    /// The specification is wrong there, which is told as a warning of its
    /// own kind, as an `UnknownObject` or an `ObjectNotOfSyntax`.
    Invalid,
    /// An object, an object set or a default in it is not resolved, which
    /// its own `unresolved` tells.
    Inside,
}

/// An information object class (X.681 9).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct ObjectClass {
    pub name: Name,
    pub place: Option<Place>,
    pub fields: Vec<Field>,
    /// What of it, and of the defaults of its fields, could not be
    /// resolved.
    pub unresolved: Vec<Unresolved>,
    /// The place of each field in `fields`, by its name.
    by_name: HashMap<String, usize>,
}

impl ObjectClass {
    /// The field `name`, as `&code`.
    pub fn field(&self, name: &str) -> Option<&Field> {
        self.by_name.get(name).map(|at| &self.fields[*at])
    }

    /// The place of the field `name` in `fields`.
    pub fn field_index(&self, name: &str) -> Option<usize> {
        self.by_name.get(name).copied()
    }

    /// Whether all of it is resolved.
    pub fn is_resolved(&self) -> bool {
        self.unresolved.is_empty()
    }
}

/// A field of a class.
#[non_exhaustive]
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
    /// Its default, resolved as a setting is. It is held here once, and
    /// an object that gives no setting of the field takes it: see
    /// [`InformationObjects::setting()`].
    pub default: Option<Setting>,
}

/// An information object.
#[non_exhaustive]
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
    /// The settings the object gives, in the order of the fields of its
    /// class. A field it gives no setting of takes the default of the
    /// class, which is held once, in [`Field::default`]:
    /// [`InformationObjects::setting()`] and
    /// [`InformationObjects::settings()`] give the settings with the
    /// defaults. An object that is another, as `a OP ::= b`, shares
    /// the settings of the other.
    pub settings: Arc<[FieldSetting]>,
    /// What of it could not be resolved, and the objects and sets in it
    /// that are not.
    pub unresolved: Vec<Unresolved>,
    /// The place of its class in [`InformationObjects::classes`], if its
    /// settings were read with it.
    class_at: Option<usize>,
}

impl Object {
    /// Whether all of it is resolved, with the objects and sets in it.
    pub fn is_resolved(&self) -> bool {
        self.unresolved.is_empty()
    }

    /// The setting the object gives of the field `name`, as `&code`,
    /// without the default of its class.
    pub fn given(&self, name: &str) -> Option<&Setting> {
        self.settings
            .iter()
            .find(|setting| setting.field == name)
            .map(|setting| &setting.setting)
    }
}

/// The setting an object gives of a field.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct FieldSetting {
    /// The name of the field, with its `&`.
    pub field: String,
    /// The place of the field in the fields of the class.
    pub index: usize,
    pub setting: Setting,
}

/// A setting of a field of an object, given or taken from the default of
/// its class.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingOf<'s> {
    pub field: &'s Field,
    pub setting: &'s Setting,
    /// Whether it is the default of the class, as the object gives none.
    pub from_default: bool,
}

/// What a field is set to.
#[non_exhaustive]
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
#[non_exhaustive]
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
#[non_exhaustive]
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
    /// STRING, a SEQUENCE. It is checked against the type as a value of
    /// a `DEFAULT` is: the members of a SEQUENCE, the alternative of a
    /// CHOICE, the elements of a SEQUENCE OF, the arcs of an OBJECT
    /// IDENTIFIER and the named bits of a BIT STRING are, but not, as
    /// one, a value of a time type or of a character string given as
    /// characters in braces.
    Other(ast::Value),
}

/// An object set, flattened: its objects and those of the sets in it,
/// each once.
#[non_exhaustive]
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
    /// Its class, if its settings were read with it.
    class: Option<(usize, usize)>,
    /// Of each setting it gives, in the order of its settings.
    settings: Rc<[SettingMeta]>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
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

/// The default of a field, resolved once, and what of it is not.
#[derive(Debug)]
struct DefaultOf {
    setting: Setting,
    meta: SettingMeta,
    problems: Vec<Unresolved>,
    /// How deep the objects in it are.
    depth: usize,
}

/// What is told of a class once, for its objects.
#[derive(Debug, Default)]
struct ClassInfo {
    /// The place of each field, by its name.
    fields: HashMap<String, usize>,
    /// The fields that are not OPTIONAL and have no DEFAULT.
    mandatory: Vec<usize>,
    /// The fields that have a DEFAULT.
    defaults: Vec<usize>,
    /// The object fields and object-set fields that have a DEFAULT,
    /// which may name objects and sets.
    object_defaults: Vec<usize>,
}

/// What the defaults of a class tell its objects.
#[derive(Debug, Default)]
struct ClassDefaults {
    /// The defaults with objects in them, and how deep, the deepest
    /// first.
    deep: Vec<(usize, usize)>,
    /// The defaults that are not resolved, in the order of the fields.
    unresolved: Vec<usize>,
}

/// The fields of `sorted` that are not in `given`, both in order.
fn not_in<'s>(sorted: &'s [usize], given: &'s [usize]) -> impl Iterator<Item = usize> + 's {
    let mut given = given.iter().peekable();

    sorted.iter().copied().filter(move |field| {
        while given.next_if(|g| **g < *field).is_some() {}

        given.peek() != Some(&field)
    })
}

/// A type past references, its module, and the type assignment it is.
type Unfolded<'s> = (&'s Type, usize, Option<(usize, usize)>);

/// A limit of the compiler, which a specification made to be slow meets,
/// and none of the tests and the examples comes near.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Limit {
    /// `COMPARED`.
    Compared,
    /// `FLATTENED`.
    Flattened,
    /// `DEPTH`, of objects in objects and of types compared.
    Depth,
    /// `DEPTH`, of what the parser reads in one another.
    Nesting,
    /// `STOPS_TRIED`, of the places a setting the reader skips may end.
    Stops,
    /// `VALUE_DEPTH`, of values in values that are checked.
    Values,
}

impl Limit {
    /// What it is, as a message tells it.
    fn describe(self) -> String {
        match self {
            Limit::Compared => format!(
                "objects with the same value of a UNIQUE field are compared for {COMPARED} steps \
                 at most, in all"
            ),
            Limit::Flattened => format!(
                "the object sets of a specification have {FLATTENED} objects at most, in all, \
                 with those of the sets in them"
            ),
            Limit::Depth => format!(
                "objects in objects, and types that are compared, are followed {DEPTH} levels \
                 deep at most"
            ),
            Limit::Nesting => {
                format!("types, values and objects are read nested {DEPTH} levels deep at most")
            }
            Limit::Values => format!(
                "values in values, in braces and by reference, are checked {VALUE_DEPTH} levels \
                 deep at most"
            ),
            Limit::Stops => format!(
                "a setting in a form the compiler does not read is tried to end at {STOPS_TRIED} \
                 places at most, in an object"
            ),
        }
    }
}

/// What a warning of `NOT_READ` is told once for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Once {
    /// The assignment it is in, as `object 'o' in module 'M'`.
    Assignment(String),
    /// A module that is not given, which names are imported from.
    Module(String),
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

/// Where a setting is, for what is told of it.
#[derive(Clone)]
struct Context {
    module: usize,
    location: Option<Location>,
    /// What it is of, as `object 'op1' in module 'M'`.
    owner: String,
    /// The assignment it is in, as `object 'op1' in module 'M'`.
    root: String,
}

impl Context {
    /// `context`, of an assignment.
    fn new(context: Context) -> Context {
        Context {
            root: context.owner.clone(),
            ..context
        }
    }

    /// What it is, as the subject of a message of a limit: the
    /// assignment, or what is in it, which may be deep in it.
    fn subject(&self) -> String {
        match self.owner == self.root {
            true => capitalize(&self.owner),
            false => format!("Something in {}", self.root),
        }
    }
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
    /// The defaults of the object fields and object-set fields of a
    /// class, which an object that takes one of them comes after:
    /// module, class.
    Defaults(usize, usize),
    /// A class, of which only what is told of it is kept: module, class.
    Class(usize, usize),
    /// A type assignment, of which only what is told of the objects given
    /// as its actual parameters is kept: module, type.
    Type(usize, usize),
}

struct Builder<'a> {
    modules: &'a [Module],
    /// The compiler that resolved the modules, which resolves a type of a
    /// type setting as it does the type of a type assignment.
    compiler: &'a Compiler,
    files: Option<&'a [String]>,
    /// The check of values, which looks names up.
    values: Values<'a>,
    objects: Vec<Object>,
    meta: Vec<Meta>,
    sets: Vec<ObjectSet>,
    set_meta: Vec<SetMeta>,
    named_objects: HashMap<(usize, usize), ObjectId>,
    named_sets: HashMap<(usize, usize), ObjectSetId>,
    /// Of each class, by module and place.
    infos: Vec<Vec<Rc<ClassInfo>>>,
    /// The place in the view of the first class of each module.
    first_class: Vec<usize>,
    defaults: HashMap<(usize, usize, usize), Rc<DefaultOf>>,
    class_defaults: HashMap<(usize, usize), Rc<ClassDefaults>>,
    /// The defaults being resolved, which an object in one of them does
    /// not take, as that would be a cycle, which `order()` tells.
    resolving: HashSet<(usize, usize, usize)>,
    /// Whether the order is exact, each object after each default it
    /// takes and no more (see `order()`).
    exact: bool,
    /// The keys of objects, settings and sets, each by a number.
    keys: HashMap<String, u32>,
    /// How many objects the sets may still have, in all.
    flattened: usize,
    /// How many steps of comparing objects are left: one for each pair
    /// of objects, of settings and of types compared.
    compared: Cell<usize>,
    /// The limit a comparison met, if one did, which cut it short.
    met: Cell<Option<Limit>>,
    /// The limit each warning of `LIMIT_REACHED` tells of, by its
    /// message.
    limits: HashMap<String, Limit>,
    /// What each warning of `NOT_READ` is told once for, by its message:
    /// an assignment, or a module that is not given.
    not_read: HashMap<String, Once>,
    /// What readers tell of the classes, to read objects again.
    reads: ClassReads,
    /// How many type assignments the modules have, in all.
    types: usize,
    /// The names of the built-in types found already, by the module and
    /// the name of each type on the way to them.
    builtins: RefCell<HashMap<(usize, String), Option<String>>>,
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
        values: Values::new(modules),
        objects: Vec::new(),
        meta: Vec::new(),
        sets: Vec::new(),
        set_meta: Vec::new(),
        named_objects: HashMap::new(),
        named_sets: HashMap::new(),
        infos: modules
            .iter()
            .map(|module| {
                module
                    .object_classes
                    .iter()
                    .map(|class| Rc::new(class_info(class)))
                    .collect()
            })
            .collect(),
        first_class: modules
            .iter()
            .scan(0, |count, module| {
                let first = *count;

                *count += module.object_classes.len();

                Some(first)
            })
            .collect(),
        defaults: HashMap::new(),
        class_defaults: HashMap::new(),
        resolving: HashSet::new(),
        exact: false,
        keys: HashMap::new(),
        flattened: FLATTENED,
        compared: Cell::new(COMPARED),
        met: Cell::new(None),
        limits: HashMap::new(),
        not_read: HashMap::new(),
        reads: ClassReads::default(),
        types: modules.iter().map(|module| module.types.len()).sum(),
        builtins: RefCell::new(HashMap::new()),
        warnings: Vec::new(),
        told: HashMap::new(),
    };

    builder.reserve();

    // What others name first, so that each is resolved once and nothing
    // is followed far.
    let (order, exact) = builder.order()?;

    builder.exact = exact;

    for item in order {
        match item {
            Item::Object(m, o) => builder.named_object(m, o)?,
            Item::ObjectSet(m, s) => builder.named_set(m, s)?,
            Item::Default(m, c, f) => {
                builder.default(m, c, f)?;
            }
            Item::Defaults(..) | Item::Class(..) | Item::Type(..) => {}
        }
    }

    let mut classes = Vec::new();
    let mut names = Names::default();
    // The order the warnings are told in: that of the assignments.
    let mut items = Vec::new();

    for (m, module) in modules.iter().enumerate() {
        for (c, class) in module.object_classes.iter().enumerate() {
            let class = builder.telling(Item::Class(m, c), |builder| {
                builder.object_class(m, c, class)
            })?;

            names
                .classes
                .entry(class.name.clone())
                .or_insert(classes.len());
            classes.push(class);
            items.push(Item::Class(m, c));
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

        for t in 0..module.types.len() {
            builder.telling(Item::Type(m, t), |builder| {
                builder.objects_given_to_type(m, t)
            });
            items.push(Item::Type(m, t));
        }
    }

    let mut warnings = Vec::new();
    let mut told = HashSet::new();
    // How many warnings of each limit there are, of which the first
    // are told.
    let mut met: Vec<(Limit, usize)> = Vec::new();
    // The first warning of `NOT_READ` of each assignment and of each
    // module not given, and how many more of it there are, which are not
    // told.
    let mut first_not_read: HashMap<Once, usize> = HashMap::new();
    let mut more_not_read: Vec<usize> = Vec::new();
    let mut not_read_at: Vec<(usize, Once)> = Vec::new();

    for item in items {
        for warning in builder.told.remove(&item).unwrap_or_default() {
            // The same warning, of the same thing at the same place, is
            // told once.
            if !told.insert((warning.kind.clone(), warning.message.clone())) {
                continue;
            }

            if let Some(once) = builder.not_read.get(&warning.message) {
                match first_not_read.get(once) {
                    Some(&at) => {
                        more_not_read[at] += 1;
                        continue;
                    }
                    None => {
                        first_not_read.insert(once.clone(), warnings.len());
                        more_not_read.push(0);
                        not_read_at.push((warnings.len(), once.clone()));
                    }
                }
            }

            if let Some(limit) = builder.limits.get(&warning.message) {
                let count = match met.iter_mut().find(|(other, _)| other == limit) {
                    Some((_, count)) => count,
                    None => {
                        met.push((*limit, 0));
                        &mut met.last_mut().unwrap().1
                    }
                };

                *count += 1;

                if *count > SHOWN {
                    continue;
                }
            }

            warnings.push(warning);
        }
    }

    for ((at, once), more) in not_read_at.into_iter().zip(more_not_read) {
        if more == 0 {
            continue;
        }

        let told = match (once, more) {
            (Once::Assignment(_), 1) => {
                " One more thing in it is not read, which is not told.".to_string()
            }
            (Once::Assignment(_), _) => {
                format!(" {more} more things in it are not read, which are not told.")
            }
            (Once::Module(module), 1) => format!(
                " One more name imported from module '{module}' is not read, which is not told."
            ),
            (Once::Module(module), _) => format!(
                " {more} more names imported from module '{module}' are not read, which are not \
                 told."
            ),
        };

        warnings[at].message.push_str(&told);
    }

    for (limit, count) in met {
        if count > SHOWN {
            warnings.push(Warning {
                kind: LIMIT_REACHED.to_string(),
                message: format!(
                    "{} more objects and object sets meet a limit of the compiler, which are \
                     not told: {}.",
                    count - SHOWN,
                    limit.describe()
                ),
            });
        }
    }

    Ok((
        InformationObjects {
            classes,
            objects: builder.objects,
            object_sets: builder.sets,
            names,
            steps: COMPARED - builder.compared.get(),
        },
        warnings,
    ))
}

/// What is told of `class` once, for its objects.
fn class_info(class: &ast::ObjectClassAssignment) -> ClassInfo {
    let mut info = ClassInfo::default();

    for (f, field) in class.fields.iter().enumerate() {
        info.fields.entry(field.name.clone()).or_insert(f);

        if field.default.is_some() {
            info.defaults.push(f);

            if matches!(field.kind(), FieldKind::Object | FieldKind::ObjectSet) {
                info.object_defaults.push(f);
            }
        } else if !field.optional {
            info.mandatory.push(f);
        }
    }

    info
}

/// Names as a message lists them: `'a'`, `'a' and 'b'`, or, of more
/// than [`LISTED`], the first of them and how many more there are.
fn listed(names: &[&str]) -> String {
    let quoted =
        |names: &[&str]| -> Vec<String> { names.iter().map(|name| format!("'{name}'")).collect() };

    match names.len() {
        0 => String::new(),
        1 => quoted(names)[0].clone(),
        count if count > LISTED => format!(
            "{} and {} more",
            quoted(&names[..LISTED]).join(", "),
            count - LISTED
        ),
        count => format!(
            "{} and {}",
            quoted(&names[..count - 1]).join(", "),
            quoted(&names[count - 1..])[0]
        ),
    }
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
/// and under its first two arcs (X.680 32.7).
fn named_arc(above: &[BigInt], name: &str) -> Option<BigInt> {
    let above: Option<Vec<u8>> = above.iter().map(|arc| u8::try_from(arc).ok()).collect();
    let number = match (above?.as_slice(), name) {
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

    Some(BigInt::from(number))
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
        self.values
            .lookup
            .at(module, Section::Class, name)
            .map(|(m, c)| (m, &self.modules[m].object_classes[c]))
    }

    fn builtin_type_name(&self, module: usize, type_name: &str) -> Option<String> {
        let (mut module, mut name) = (module, type_name.to_string());
        let mut way = Vec::new();

        // A type defined by itself alone is an error of the compiler, so
        // a way has no more steps than there are types.
        let found = loop {
            let key = (module, name.clone());

            if let Some(found) = self.builtins.borrow().get(&key) {
                break found.clone();
            }

            if way.len() > self.types {
                break None;
            }

            way.push(key);

            let Some((m, t)) = self.values.lookup.at(module, Section::Type, &name) else {
                // A built-in type has no lower case letters, as the
                // reading of objects tells it.
                break (name == name.to_uppercase()).then_some(name);
            };

            match &self.modules[m].types[t].type_.body {
                Body::Referenced(next) | Body::Builtin(next) => (module, name) = (m, next.clone()),
                _ => break Some(self.modules[m].types[t].type_.type_name()),
            }
        };
        let mut builtins = self.builtins.borrow_mut();

        // Each type on the way is followed once, however many values are
        // read with it.
        for key in way {
            builtins.insert(key, found.clone());
        }

        found
    }

    fn reads(&self) -> &ClassReads {
        &self.reads
    }
}

impl<'a> Builder<'a> {
    // ------------------------------------------------------------------
    // Names and places

    fn find(&self, module: usize, name: &str, section: Section) -> Found {
        self.values.lookup.find(module, section, name)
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

    fn unresolved(&self, kind: UnresolvedKind, reason: String, context: &Context) -> Unresolved {
        Unresolved {
            kind,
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

    /// Tells, as a warning of `NOT_READ`, that `subject` is not read, as
    /// `why`, and so that `follows`, once for the assignment it is in or,
    /// if `module`, once for that module, which is not given; and gives
    /// what is not resolved for it, `reason`.
    fn not_read(
        &mut self,
        subject: &str,
        why: &str,
        follows: &str,
        module: Option<&str>,
        reason: String,
        context: &Context,
    ) -> Unresolved {
        self.warn(
            NOT_READ,
            format!("{subject} is not read: {why}; {follows}"),
            context,
        );

        let message = self.warnings.last().unwrap().message.clone();
        let once = match module {
            Some(module) => Once::Module(module.to_string()),
            None => Once::Assignment(context.root.clone()),
        };

        self.not_read.insert(message, once);

        self.unresolved(UnresolvedKind::NotRead, reason, context)
    }

    /// Tells that what `context` is of meets `limit`, and so that
    /// `unchecked`, as a warning of its own kind, and gives what is not
    /// resolved for it, `reason`.
    fn limit_met(
        &mut self,
        limit: Limit,
        unchecked: &str,
        reason: String,
        context: &Context,
    ) -> Unresolved {
        self.warn(
            LIMIT_REACHED,
            format!(
                "{} meets a limit of the compiler: {}; {unchecked}",
                context.subject(),
                limit.describe()
            ),
            context,
        );

        let message = self.warnings.last().unwrap().message.clone();

        self.limits.insert(message, limit);

        self.unresolved(UnresolvedKind::LimitReached, reason, context)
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
        self.values.lookup.at(module, Section::Class, name)
    }

    /// Whether class `c` of module `m` has dummy parameters, which the
    /// compiler does not resolve.
    fn is_parameterized(&self, (m, c): (usize, usize)) -> bool {
        self.modules[m].object_classes[c].parameters.is_some()
    }

    /// Why object assignment `o` of module `m` is not resolved for
    /// parameters, if it is not.
    fn object_parameters(&self, m: usize, o: usize) -> Option<String> {
        let assignment = &self.modules[m].objects[o];

        if assignment.parameters.is_some() {
            return Some("it is parameterized, which is not supported".to_string());
        }

        if assignment.actual_parameters.is_some() {
            return Some(format!(
                "its class '{}' is given with actual parameters, which is not supported",
                assignment.class_name
            ));
        }

        None
    }

    /// Why object-set assignment `s` of module `m` is not resolved for
    /// parameters, if it is not.
    fn set_parameters(&self, m: usize, s: usize) -> Option<String> {
        let assignment = &self.modules[m].object_sets[s];

        if assignment.parameters.is_some() {
            return Some("it is parameterized, which is not supported".to_string());
        }

        if assignment.actual_parameters.is_some() {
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
                    settings: Arc::new([]),
                    unresolved: Vec::new(),
                    class_at: None,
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
    /// in the objects written in it and as the defaults of its class it
    /// takes: each of them if `exact`, or else the defaults of its class
    /// as one item, `Item::Defaults`.
    fn object_names(
        &self,
        value: &ast::Value,
        class: Option<(usize, usize)>,
        module: usize,
        exact: bool,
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
                let info = &self.infos[cm][cc];
                let mut given = Vec::with_capacity(fields.len());

                for field in fields {
                    let Some(&f) = info.fields.get(&field.name) else {
                        continue;
                    };
                    let class = self.field_class(cm, cc, f);

                    given.push(f);

                    match (
                        self.modules[cm].object_classes[cc].fields[f].kind(),
                        &field.setting,
                    ) {
                        (FieldKind::Object, setting) => {
                            self.object_names(setting, class, module, exact, out);
                        }
                        (FieldKind::ObjectSet, ast::Value::ObjectSet(members)) => {
                            self.set_names(members, class, module, exact, out);
                        }
                        _ => {}
                    }
                }

                given.sort_unstable();

                let mut taken = not_in(&info.object_defaults, &given)
                    .filter(|f| self.is_default_item(cm, cc, *f))
                    .peekable();

                match exact {
                    true => out.extend(taken.map(|f| Item::Default(cm, cc, f))),
                    false if taken.peek().is_some() => out.push(Item::Defaults(cm, cc)),
                    false => {}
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
        exact: bool,
        out: &mut Vec<Item>,
    ) {
        for member in members {
            match member {
                ast::Value::Str(name) => out.extend(self.member_item(module, name)),
                ast::Value::Object(_) => self.object_names(member, class, module, exact, out),
                _ => {}
            }
        }
    }

    /// What an item names, with the defaults an object takes each an
    /// item if `exact`.
    fn names_of(&self, item: Item, exact: bool) -> Vec<Item> {
        let mut names = Vec::new();

        match item {
            // What has parameters names its dummy parameters, which are
            // not what has their names.
            Item::Object(m, o) if self.object_parameters(m, o).is_some() => {}
            Item::ObjectSet(m, s) if self.set_parameters(m, s).is_some() => {}
            Item::Object(m, o) => {
                let object = &self.modules[m].objects[o];
                let class = self.find_class(m, &object.class_name);

                self.object_names(&object.object, class, m, exact, &mut names);
            }
            Item::ObjectSet(m, s) => {
                let set = &self.modules[m].object_sets[s];
                let class = self.find_class(m, &set.class_name);

                self.set_names(&set.members, class, m, exact, &mut names);
            }
            Item::Default(m, c, f) => {
                let field = &self.modules[m].object_classes[c].fields[f];
                let class = self.field_class(m, c, f);

                match (field.kind(), &field.default) {
                    (FieldKind::Object, Some(value)) => {
                        self.object_names(value, class, m, exact, &mut names)
                    }
                    (FieldKind::ObjectSet, Some(ast::Value::ObjectSet(members))) => {
                        self.set_names(members, class, m, exact, &mut names)
                    }
                    _ => {}
                }
            }
            Item::Class(..) | Item::Type(..) => {}
            Item::Defaults(m, c) => names.extend(
                self.infos[m][c]
                    .object_defaults
                    .iter()
                    .filter(|f| self.is_default_item(m, c, **f))
                    .map(|f| Item::Default(m, c, *f)),
            ),
        }

        names
    }

    /// The object assignments, the object-set assignments and the
    /// defaults of object fields and object-set fields, in an order in
    /// which each comes after those it names, or an error if one names
    /// itself, through others or not.
    ///
    /// An object that takes defaults of its class comes after all the
    /// defaults of object fields and object-set fields of the class,
    /// which are one item, so that the objects of a class of many
    /// defaults do not each have an edge to each. Only if that makes a
    /// cycle is the order made again with an edge to each default an
    /// object takes, to tell a cycle that is from one that is not.
    fn order(&self) -> Result<(Vec<Item>, bool), String> {
        match self.order_with(false)? {
            Some(order) => Ok((order, false)),
            None => Ok((self.order_with(true)?.unwrap_or_default(), true)),
        }
    }

    /// The order, or `None` if not `exact` and there is a cycle.
    fn order_with(&self, exact: bool) -> Result<Option<Vec<Item>>, String> {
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

                if !exact && !self.infos[m][c].object_defaults.is_empty() {
                    items.push(Item::Defaults(m, c));
                }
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
                self.names_of(*item, exact)
                    .iter()
                    .filter_map(|name| ids.get(name).copied())
                    .collect()
            })
            .collect();

        if let Some(cycle) = cycles(&edges).first() {
            if !exact {
                return Ok(None);
            }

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

        Ok(Some(order))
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
            Item::Defaults(m, c) | Item::Class(m, c) => {
                self.modules[m].object_classes[c].name.clone()
            }
            Item::Type(m, t) => self.modules[m].types[t].name.clone(),
        };
        // The objects and sets on the way, which are what is written.
        let names: Vec<String> = way
            .iter()
            .filter(|id| !matches!(items[**id], Item::Default(..) | Item::Defaults(..)))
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
            // Not in an exact order, which alone tells of a cycle, and
            // not in any order.
            Item::Defaults(m, c) | Item::Class(m, c) => (
                "The defaults of class",
                "refer to themselves",
                m,
                self.modules[m].object_classes[c].location,
            ),
            // Not in any order, as a type names no object.
            Item::Type(m, t) => (
                "Type",
                "refers to itself",
                m,
                self.modules[m].types[t].location,
            ),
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
            let context = Context::new(Context {
                module: m,
                location: class.location,
                owner: format!(
                    "class '{}' in module '{}'",
                    class.name, self.modules[m].name
                ),
                root: String::new(),
            });
            let why = "it is parameterized, which is not supported";

            unresolved.push(self.not_read(
                &capitalize(&context.owner),
                why,
                "its fields, its objects and its sets are not resolved or checked",
                None,
                why.to_string(),
                &context,
            ));
        }

        for (f, field) in class.fields.iter().enumerate() {
            let default = match &field.default {
                // The default may be a dummy parameter.
                Some(default) if parameterized => Some(Setting::Unresolved(default.clone())),
                Some(_) => {
                    let default = self.default(m, c, f)?;

                    unresolved.extend(default.problems.iter().map(|problem| Unresolved {
                        kind: problem.kind,
                        reason: format!("the default of '{}': {}", field.name, problem.reason),
                        place: problem.place.clone(),
                    }));

                    Some(default.setting.clone())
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
            by_name: self.infos[m][c].fields.clone(),
        })
    }

    /// The default of field `f` of class `c` of module `m`, resolved
    /// once, and what of it is not.
    fn default(&mut self, m: usize, c: usize, f: usize) -> Result<Rc<DefaultOf>, String> {
        if let Some(default) = self.defaults.get(&(m, c, f)) {
            return Ok(default.clone());
        }

        let modules = self.modules;
        let class = &modules[m].object_classes[c];
        let field = &class.fields[f];
        let context = Context::new(Context {
            module: m,
            location: field.location.or(class.location),
            owner: format!("class '{}' in module '{}'", class.name, modules[m].name),
            root: String::new(),
        });
        let subject = format!("The default of field '{}' of {}", field.name, context.owner);
        static UNSUPPORTED: ast::Value = ast::Value::UnsupportedValue;
        let value = field.default.as_ref().unwrap_or(&UNSUPPORTED);
        let mut problems = Vec::new();

        self.resolving.insert((m, c, f));

        let resolved = self.telling(Item::Default(m, c, f), |builder| {
            builder.setting(value, (m, c), f, &context, &subject, &mut problems)
        });

        self.resolving.remove(&(m, c, f));

        let (setting, meta) = resolved?;
        let depth = self.depth_of(&setting);
        let default = Rc::new(DefaultOf {
            setting,
            meta,
            problems,
            depth,
        });

        self.defaults.insert((m, c, f), default.clone());

        Ok(default)
    }

    /// What the defaults of class `c` of module `m` tell its objects,
    /// worked out once: the defaults with objects in them, the deepest
    /// first, and those not resolved. While the order is exact (see
    /// `order()`), only the defaults an object takes are resolved before
    /// it, and this is worked out again for each object, from them.
    fn class_defaults(&mut self, m: usize, c: usize) -> Result<Rc<ClassDefaults>, String> {
        if let Some(defaults) = self.class_defaults.get(&(m, c)) {
            return Ok(defaults.clone());
        }

        let info = self.infos[m][c].clone();
        let mut defaults = ClassDefaults::default();
        // Whether a default is left out, so that this is not kept.
        let mut partial = false;

        for &f in &info.defaults {
            // Being resolved: the object being read, which is in it,
            // gives its field, or it would be in itself.
            if self.resolving.contains(&(m, c, f)) {
                partial = true;
                continue;
            }

            if self.exact
                && self.is_default_item(m, c, f)
                && !self.defaults.contains_key(&(m, c, f))
            {
                continue;
            }

            let default = self.default(m, c, f)?;

            if default.depth > 0 {
                defaults.deep.push((f, default.depth));
            }

            if !default.problems.is_empty() {
                defaults.unresolved.push(f);
            }
        }

        defaults
            .deep
            .sort_by_key(|(_, depth)| std::cmp::Reverse(*depth));

        let defaults = Rc::new(defaults);

        if !self.exact && !partial {
            self.class_defaults.insert((m, c), defaults.clone());
        }

        Ok(defaults)
    }

    /// How deep the objects in a setting are.
    fn depth_of(&self, setting: &Setting) -> usize {
        match setting {
            Setting::Object(id) => self.meta[id.0].depth,
            Setting::ObjectSet(id) => self.set_meta[id.0].depth,
            _ => 0,
        }
    }

    // ------------------------------------------------------------------
    // Objects

    /// The object assignment `o` of module `m`, in its place.
    fn named_object(&mut self, m: usize, o: usize) -> Result<(), String> {
        let modules = self.modules;
        let assignment = &modules[m].objects[o];
        let context = Context::new(Context {
            module: m,
            location: assignment.location,
            owner: format!(
                "object '{}' in module '{}'",
                assignment.name, modules[m].name
            ),
            root: String::new(),
        });
        let name = Name::new(&modules[m].name, &assignment.name);
        let (object, meta) = match self.object_parameters(m, o) {
            // Its class may be a dummy parameter, and so may anything in
            // it.
            Some(reason) => {
                let class = self
                    .find_class(m, &assignment.class_name)
                    .map(|found| self.class_name(found))
                    .unwrap_or_else(|| Name::new(&modules[m].name, &assignment.class_name));
                let unresolved = self.telling(Item::Object(m, o), |builder| {
                    builder.not_read(
                        &capitalize(&context.owner),
                        &reason,
                        "it is not resolved, and what has it is not checked for it",
                        None,
                        reason.clone(),
                        &context,
                    )
                });
                let object = Object {
                    name: Some(name),
                    place: self.place(assignment.location),
                    class,
                    settings: Arc::new([]),
                    unresolved: vec![unresolved],
                    class_at: None,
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
    ) -> Result<(usize, usize), (Name, UnresolvedKind, String)> {
        let not_found = |kind: UnresolvedKind, reason: String| {
            Err((Name::new(&self.modules[module].name, name), kind, reason))
        };

        match self.find(module, name, Section::Class) {
            Found::At(m, c) => Ok((m, c)),
            Found::Elsewhere(from) => {
                let why = format!(
                    "its class '{name}' is imported from module '{from}', which is not given"
                );

                self.not_read(
                    &capitalize(&context.owner),
                    &why,
                    "it is not resolved or checked, nor is what else is of a class from that module",
                    Some(&from),
                    String::new(),
                    context,
                );

                not_found(UnresolvedKind::NotRead, why)
            }
            Found::Nowhere if is_builtin_class(name) => {
                let why =
                    format!("its class '{name}' is one of X.681 Annex A, which is not supported");

                self.not_read(
                    &capitalize(&context.owner),
                    &why,
                    "it is not resolved or checked",
                    None,
                    String::new(),
                    context,
                );

                not_found(UnresolvedKind::NotRead, why)
            }
            Found::Nowhere => {
                let subject = capitalize(&context.owner);

                self.warn(
                    UNKNOWN_OBJECT_CLASS,
                    format!("{subject} is of class '{name}', which is not defined or imported"),
                    context,
                );

                not_found(
                    UnresolvedKind::Invalid,
                    format!("its class '{name}' is not found"),
                )
            }
        }
    }

    /// An object of `class`, as the syntax tree has it.
    fn object(
        &mut self,
        value: &'a ast::Value,
        class: Result<(usize, usize), (Name, UnresolvedKind, String)>,
        name: Option<Name>,
        context: &Context,
    ) -> Result<(Object, Meta), String> {
        let class_name = match &class {
            Ok(found) => self.class_name(*found),
            Err((name, _, _)) => name.clone(),
        };
        let mut object = Object {
            name,
            place: self.place(context.location),
            class: class_name,
            settings: Arc::new([]),
            unresolved: Vec::new(),
            class_at: None,
        };
        let mut meta = Meta {
            key: None,
            depth: 1,
            class: None,
            settings: Rc::new([]),
        };

        let (m, c) = match class {
            Ok(found) => found,
            Err((_, kind, reason)) => {
                object
                    .unresolved
                    .push(self.unresolved(kind, reason, context));

                return Ok((object, meta));
            }
        };

        let modules = self.modules;
        let class = &modules[m].object_classes[c];
        let subject = capitalize(&context.owner);

        if self.is_parameterized((m, c)) {
            let why = format!(
                "its class '{}' is parameterized, which is not supported",
                class.name
            );
            let unresolved = self.not_read(
                &subject,
                &why,
                "it is not resolved, and what has it is not checked for it",
                None,
                why.clone(),
                context,
            );

            object.unresolved.push(unresolved);

            return Ok((object, meta));
        }

        let fields = match value {
            ast::Value::Object(fields) => fields,
            ast::Value::UnresolvedObject(text)
                if let Some(limit) = self.reads_as_object(text, (m, c)) =>
            {
                // Left unread for how deep it is, as an object in many
                // others, or for the places a setting it does not read
                // may end at.
                let unresolved = match limit {
                    Limit::Stops => self.limit_met(
                        limit,
                        &format!(
                            "it has a setting in a form the compiler does not read, which may end \
                             at more places than {STOPS_TRIED}, and it is not read or checked"
                        ),
                        "it has a setting that is not read, which may end at more places than \
                         are tried"
                            .to_string(),
                        context,
                    ),
                    _ => self.limit_met(
                        limit,
                        &format!(
                            "it, or what is in it, is nested more than {DEPTH} levels deep, and is \
                             not read or checked"
                        ),
                        "it is nested too deep to be read".to_string(),
                        context,
                    ),
                };

                object.unresolved.push(unresolved);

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
                    UnresolvedKind::Invalid,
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
                    object.class_at = self.objects[other.0].class_at;
                    meta = self.meta[other.0].clone();
                }

                return Ok((object, meta));
            }
            _ => {
                let unresolved = self.not_read(
                    &subject,
                    "it is in a form the compiler does not read, as a name given actual \
                     parameters",
                    "it is not resolved, and what has it is not checked for it",
                    None,
                    "it is not read".to_string(),
                    context,
                );

                object.unresolved.push(unresolved);

                return Ok((object, meta));
            }
        };

        let info = self.infos[m][c].clone();
        // The place of each given field in the fields of the class.
        let mut given: Vec<(usize, &'a ast::ObjectField)> = Vec::with_capacity(fields.len());

        // A field the class does not have: the object was read without
        // its class, and nothing else of it is told.
        for field in fields {
            let Some(&f) = info.fields.get(&field.name) else {
                self.warn(
                    OBJECT_NOT_OF_SYNTAX,
                    format!(
                        "{subject} gives field '{}', which its class '{}' does not have",
                        field.name, class.name
                    ),
                    context,
                );
                object.unresolved.push(self.unresolved(
                    UnresolvedKind::Invalid,
                    format!(
                        "it gives field '{}', which its class does not have",
                        field.name
                    ),
                    context,
                ));

                return Ok((object, meta));
            };

            given.push((f, field));
        }

        // A field given twice (X.681 11.5 has each once).
        let mut seen = HashSet::with_capacity(given.len());

        if let Some((_, twice)) = given.iter().find(|(f, _)| !seen.insert(*f)) {
            let twice = &twice.name;

            self.warn(
                OBJECT_NOT_OF_SYNTAX,
                format!("{subject} gives field '{twice}' twice"),
                context,
            );
            object.unresolved.push(self.unresolved(
                UnresolvedKind::Invalid,
                format!("it gives field '{twice}' twice"),
                context,
            ));

            return Ok((object, meta));
        }

        given.sort_by_key(|(f, _)| *f);

        let mut settings = Vec::with_capacity(given.len());
        let mut metas = Vec::with_capacity(given.len());
        // What each setting is as written, should it not be followed.
        let mut written: Vec<&'a ast::Value> = Vec::with_capacity(given.len());

        for (f, given) in &given {
            let field = &class.fields[*f];

            // The default it does not take, to tell a setting that is the
            // same as it; that of an object field or an object-set field
            // is resolved in its turn.
            if field.default.is_some() && !self.is_default_item(m, c, *f) {
                self.default(m, c, *f)?;
            }
            let subject = format!("Setting '{}' of {}", field.name, context.owner);
            let mut problems = Vec::new();
            let (setting, setting_meta) =
                self.setting(&given.setting, (m, c), *f, context, &subject, &mut problems)?;

            object.unresolved.extend(problems);
            settings.push(FieldSetting {
                field: field.name.clone(),
                index: *f,
                setting,
            });
            metas.push(setting_meta);
            written.push(&given.setting);
        }

        let indices: Vec<usize> = given.iter().map(|(f, _)| *f).collect();
        let missing: Vec<&str> = not_in(&info.mandatory, &indices)
            .map(|f| class.fields[f].name.as_str())
            .collect();

        match missing.as_slice() {
            [] => {}
            [field] => {
                self.warn(
                    MISSING_SETTING,
                    format!(
                        "{subject} has no setting of field '{field}', which is not OPTIONAL and \
                         has no DEFAULT"
                    ),
                    context,
                );
                object.unresolved.push(self.unresolved(
                    UnresolvedKind::Invalid,
                    format!("it has no setting of field '{field}'"),
                    context,
                ));
            }
            fields => {
                let fields = listed(fields);

                self.warn(
                    MISSING_SETTING,
                    format!(
                        "{subject} has no setting of fields {fields}, which are not OPTIONAL and \
                         have no DEFAULT"
                    ),
                    context,
                );
                object.unresolved.push(self.unresolved(
                    UnresolvedKind::Invalid,
                    format!("it has no setting of fields {fields}"),
                    context,
                ));
            }
        }

        // The defaults it takes, which are held once, by the class: how
        // deep the objects in them are, and those not resolved. Of those
        // the class tells, the first that the object does not give.
        let defaults = self.class_defaults(m, c)?;
        let given_at = |f: &usize| indices.binary_search(f).is_ok();
        let deepest = defaults
            .deep
            .iter()
            .find(|(f, _)| !given_at(f))
            .map_or(0, |(_, depth)| *depth);
        let taken = defaults.unresolved.len()
            - indices
                .iter()
                .filter(|f| defaults.unresolved.binary_search(f).is_ok())
                .count();

        if taken > 0 {
            let mut names: Vec<&str> = defaults
                .unresolved
                .iter()
                .filter(|f| !given_at(f))
                .take(LISTED + 1)
                .map(|f| class.fields[*f].name.as_str())
                .collect();
            let names = match taken > LISTED {
                true => {
                    names.truncate(LISTED);

                    let quoted: Vec<String> =
                        names.iter().map(|name| format!("'{name}'")).collect();

                    format!("{} and {} more", quoted.join(", "), taken - LISTED)
                }
                false => listed(&names),
            };
            let (what, are) = match taken {
                1 => ("the default", "is"),
                _ => ("the defaults", "are"),
            };

            object.unresolved.push(self.unresolved(
                UnresolvedKind::Inside,
                format!("{what} of {names} of its class, which it takes, {are} not resolved"),
                context,
            ));
        }

        object.class_at = Some(self.first_class[m] + c);
        meta.class = Some((m, c));
        self.finish(
            &mut object,
            &mut meta,
            settings,
            metas,
            &written,
            deepest,
            context,
        );

        Ok((object, meta))
    }

    /// Tells how deep the objects in an object are, leaves out those
    /// deeper than `DEPTH`, gives it its settings and its key.
    #[allow(clippy::too_many_arguments)]
    fn finish(
        &mut self,
        object: &mut Object,
        meta: &mut Meta,
        mut settings: Vec<FieldSetting>,
        mut metas: Vec<SettingMeta>,
        written: &[&ast::Value],
        defaults_depth: usize,
        context: &Context,
    ) {
        let depth = 1 + settings
            .iter()
            .map(|setting| self.depth_of(&setting.setting))
            .max()
            .unwrap_or(0)
            .max(defaults_depth);

        meta.depth = depth;

        if depth > DEPTH {
            let mut cut = Vec::new();

            for (index, setting) in settings.iter_mut().enumerate() {
                if matches!(setting.setting, Setting::Object(_) | Setting::ObjectSet(_)) {
                    setting.setting = Setting::Unresolved(written[index].clone());
                    metas[index].key = None;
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

            let unresolved = self.limit_met(
                Limit::Depth,
                &format!(
                    "it has objects in it more than {DEPTH} levels deep, which are not followed \
                     and not checked"
                ),
                format!(
                    "it has objects in it more than {DEPTH} levels deep, which are not followed"
                ),
                context,
            );

            object.unresolved.push(unresolved);
            meta.depth = 1;
        }

        meta.key = None;

        if object.is_resolved() {
            meta.key = self.object_key(object, meta.class, &settings, &metas);
        }

        object.settings = settings.into();
        meta.settings = metas.into();
    }

    /// The key of a resolved object of `class`: its class and the keys
    /// of the settings it gives, but for those that are the same as the
    /// default it would take.
    fn object_key(
        &mut self,
        object: &Object,
        class: Option<(usize, usize)>,
        settings: &[FieldSetting],
        metas: &[SettingMeta],
    ) -> Option<u32> {
        let mut key = format!("{}.{}", object.class.module, object.class.name);

        for (setting, setting_meta) in settings.iter().zip(metas) {
            let setting_key = setting_meta.key?;

            if let Some((m, c)) = class
                && let Some(default) = self.defaults.get(&(m, c, setting.index))
                && default.meta.key == Some(setting_key)
            {
                continue;
            }

            key.push_str(&format!("|{}={setting_key}", setting.index));
        }

        Some(self.intern(key))
    }

    /// The setting of field `f` of `class`, as the syntax tree has it.
    /// What is not resolved is put in `problems`.
    fn setting(
        &mut self,
        value: &'a ast::Value,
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
        let unresolved = |builder: &Self,
                          problems: &mut Vec<Unresolved>,
                          kind: UnresolvedKind,
                          reason: String| {
            problems.push(builder.unresolved(
                kind,
                format!("setting '{field_name}': {reason}"),
                context,
            ));

            Ok((Setting::Unresolved(value.clone()), meta))
        };
        // What is valid and the compiler does not read, which it tells.
        let skipped = |builder: &mut Self,
                       problems: &mut Vec<Unresolved>,
                       why: &str,
                       module: Option<&str>,
                       reason: String| {
            builder.not_read(
                subject,
                why,
                "it is not resolved, and its object is not checked for it",
                module,
                String::new(),
                context,
            );

            unresolved(builder, problems, UnresolvedKind::NotRead, reason)
        };
        const FORM: &str = "it is in a form the compiler does not read: information from \
                            objects, INSTANCE OF, EMBEDDED PDV, a selection type or a name given \
                            actual parameters";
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

            unresolved(
                builder,
                problems,
                UnresolvedKind::Invalid,
                format!("it is {what}, not {expected}"),
            )
        };
        // Tells what is not resolved in an object or a set in a setting.
        let mut inner = Vec::new();

        let result = match field.kind() {
            FieldKind::Type => match value {
                ast::Value::Type(type_) => {
                    // As the type of a type assignment is checked, which the
                    // README says of a value wherever it is written.
                    let owner = context.owner.split('\'').nth(1).unwrap_or_default();
                    let path = format!("{owner}.{field_name}");

                    self.values.check_type_setting(
                        type_,
                        context.module,
                        &context.root,
                        &path,
                        context.location,
                        self.files,
                    )?;
                    // Its constraints and named numbers, resolved as those
                    // of a type assignment are, if every name in it is found:
                    // else it is told, as above or by `type_setting()`.
                    if !self.unknown_types_in(type_, context, subject)
                        && self.all_found(type_, context.module)
                    {
                        let mut resolved = (**type_).clone();

                        self.compiler
                            .resolve_setting_type(&mut resolved, context.module)
                            .map_err(|error| {
                                format!(
                                    "{}, in the setting of '{path}' in module '{}'{}.",
                                    error.trim_end_matches('.'),
                                    self.modules[context.module].name,
                                    self.place_text(context.location)
                                )
                            })?;
                    }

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

                    unresolved(
                        self,
                        problems,
                        UnresolvedKind::Invalid,
                        format!("'{name}' is {what}, not a type"),
                    )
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
                _ => skipped(self, problems, FORM, None, "it is not read".to_string()),
            },
            FieldKind::Value => {
                let word;
                let value = match value {
                    // An object read without its class reads a word as a
                    // type.
                    ast::Value::Type(type_)
                        if matches!(type_.body, Body::Referenced(_))
                            && type_.common == ast::Common::default() =>
                    {
                        let Body::Referenced(name) = &type_.body else {
                            unreachable!()
                        };

                        word = match name.as_str() {
                            "TRUE" => ast::Value::Bool(true),
                            "FALSE" => ast::Value::Bool(false),
                            "NULL" => ast::Value::Null,
                            _ => {
                                return skipped(
                                    self,
                                    problems,
                                    FORM,
                                    None,
                                    "it is not read".to_string(),
                                );
                            }
                        };

                        &word
                    }
                    ast::Value::Type(_) => return wrong_kind(self, problems, "a type"),
                    value => value,
                };

                match self.value(value, m, c, f, context.module) {
                    Ok(value) => {
                        let (key, atomic) = self.value_key(&value, m, c, f, context.module);

                        meta.key = key.map(|key| self.intern(key));
                        meta.atomic = atomic;

                        Ok((Setting::Value(value), meta))
                    }
                    // A value that is surely not of its type is refused,
                    // as anywhere else.
                    Err(Problem::NotOfType(value, why)) => Err(format!(
                        "{subject} is {value}, which {why}{}.",
                        self.place_text(context.location)
                    )),
                    // A value is never told as a constraint that is not
                    // enforced, which only a constraint is.
                    Err(
                        Problem::Unresolved(why)
                        | Problem::Unfollowed(why)
                        | Problem::NotEnforced(why)
                        | Problem::Unchecked(why, _),
                    ) => skipped(self, problems, &why, None, why.clone()),
                    Err(Problem::Imported(why, from)) => {
                        skipped(self, problems, &why, Some(&from), why.clone())
                    }
                    Err(Problem::Limit(_)) => {
                        let unresolved = self.limit_met(
                            Limit::Values,
                            "its value is not checked",
                            format!("setting '{field_name}': its value is too deep to be checked"),
                            context,
                        );

                        problems.push(unresolved);

                        Ok((Setting::Unresolved(value.clone()), meta))
                    }
                }
            }
            FieldKind::Object => {
                let Some(class) = self.field_class(m, c, f) else {
                    return unresolved(
                        self,
                        problems,
                        UnresolvedKind::Inside,
                        "its class is not found".to_string(),
                    );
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
                                UnresolvedKind::Inside,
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

                        unresolved(
                            self,
                            problems,
                            UnresolvedKind::Invalid,
                            format!("'{name}' is {what}, not an object"),
                        )
                    }
                    ast::Value::Type(_) => wrong_kind(self, problems, "a type"),
                    ast::Value::Number(_) | ast::Value::Bool(_) | ast::Value::Str(_) => {
                        wrong_kind(self, problems, "a value")
                    }
                    _ => skipped(self, problems, FORM, None, "it is not read".to_string()),
                }
            }
            FieldKind::ObjectSet => {
                let Some(class) = self.field_class(m, c, f) else {
                    return unresolved(
                        self,
                        problems,
                        UnresolvedKind::Inside,
                        "its class is not found".to_string(),
                    );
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
                                UnresolvedKind::Inside,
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
                    _ => skipped(self, problems, FORM, None, "it is not read".to_string()),
                }
            }
        };

        problems.extend(inner.into_iter().map(|problem| Unresolved {
            kind: problem.kind,
            reason: format!("setting '{field_name}': {}", problem.reason),
            place: problem.place,
        }));

        result
    }

    /// The limit an object that was left unread meets, if it was left
    /// unread for one: an object of class `c` of module `m`, read again
    /// from where it begins, as one left unread only for how deep it is
    /// in others is, or one that has in it what is too deep to be read,
    /// or a setting skipped that may end at more places than are tried.
    fn reads_as_object(&self, text: &str, (m, c): (usize, usize)) -> Option<Limit> {
        let class = &self.modules[m].object_classes[c];
        let mut reader = Reader::new(self);
        let read = read_text(&format!("{{{text}}}"), m, |i| {
            read_object(i, &mut reader, m, class)
        });

        if read.is_some() || reader.unreadable {
            return Some(Limit::Nesting);
        }

        reader.out_of_tries.then_some(Limit::Stops)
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
        let unresolved = |builder: &Self,
                          problems: &mut Vec<Unresolved>,
                          kind: UnresolvedKind,
                          reason: String| {
            problems.push(builder.unresolved(kind, reason, context));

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
                        UnresolvedKind::Invalid,
                        format!(
                            "object '{name}' is of class '{other}', not '{}'",
                            expected.name
                        ),
                    );
                }

                if !object.is_resolved() {
                    problems.push(self.unresolved(
                        UnresolvedKind::Inside,
                        format!("object '{name}' is not resolved"),
                        context,
                    ));
                }

                Ok((Setting::Object(id), self.meta[id.0].key))
            }
            Found::Elsewhere(from) => {
                let why =
                    format!("object '{name}' is imported from module '{from}', which is not given");

                self.not_read(
                    subject,
                    &why,
                    "it is not resolved, and its object is not checked for it",
                    Some(&from),
                    String::new(),
                    context,
                );

                unresolved(self, problems, UnresolvedKind::NotRead, why)
            }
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
                            UnresolvedKind::Invalid,
                            format!("'{name}' is {}, not an object", section.what()),
                        )
                    }
                    None => {
                        self.warn(
                            UNKNOWN_OBJECT,
                            format!("{subject} is '{name}', which names no object"),
                            context,
                        );

                        unresolved(
                            self,
                            problems,
                            UnresolvedKind::Invalid,
                            format!("'{name}' names no object"),
                        )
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

    /// Tells, as an `UnknownType`, each name of a type in `type_`, a type
    /// setting, that is not defined or imported, as `type_setting()` tells
    /// that of the setting itself: of its members, its element, what
    /// `COMPONENTS OF` in it names and the types given as its actual
    /// parameters, at any depth.
    /// Whether one is.
    fn unknown_types_in(&mut self, type_: &Type, context: &Context, subject: &str) -> bool {
        let mut inner: Vec<&Type> = Vec::new();
        let mut unknown = false;

        match &type_.body {
            Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => {
                for item in items {
                    match item {
                        ast::MemberItem::Member(member) => inner.push(&member.type_),
                        ast::MemberItem::Group(group) => {
                            for item in group {
                                if let ast::MemberItem::Member(member) = item {
                                    inner.push(&member.type_);
                                }
                            }
                        }
                        ast::MemberItem::ComponentsOf(taken) => inner.push(taken),
                        ast::MemberItem::ExtensionMarker => {}
                    }
                }
            }
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => inner.push(element),
            _ => {}
        }

        for parameter in type_.common.actual_parameters.iter().flatten() {
            if let ast::Value::Type(given) = parameter {
                inner.push(given);
            }
        }

        for type_ in inner {
            if let Body::Referenced(name) = &type_.body
                && type_.common.module_name.is_none()
                && !name.contains('.')
                && !name.contains('&')
                && !crate::compile::is_x680_type_name(name)
                && matches!(
                    self.find(context.module, name, Section::Type),
                    Found::Nowhere
                )
            {
                self.warn(
                    UNKNOWN_TYPE,
                    format!("{subject} names type '{name}', which is not defined or imported"),
                    context,
                );
                unknown = true;
            }

            unknown |= self.unknown_types_in(type_, context, subject);
        }

        unknown
    }

    /// Whether every type `type_` names, itself and those in it, is
    /// defined or imported from a module that is given, and is a type the
    /// compiler reads, and none is a field of a class or given actual
    /// parameters, which the resolved modules do not have as written.
    fn all_found(&self, type_: &Type, module: usize) -> bool {
        if type_.common.actual_parameters.is_some() {
            return false;
        }

        if let Body::Referenced(name) = &type_.body {
            if name.contains('.') || name.contains('&') {
                return false;
            }

            if crate::compile::is_x680_type_name(name) {
                if !crate::compile::is_builtin_type_name(name) {
                    return false;
                }
            } else {
                let module = match &type_.common.module_name {
                    Some(named) => match self.values.lookup.module(named) {
                        Some(index) => index,
                        None => return false,
                    },
                    None => module,
                };

                if !matches!(self.find(module, name, Section::Type), Found::At(..)) {
                    return false;
                }
            }
        }

        let inner = match &type_.body {
            Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => items
                .iter()
                .flat_map(|item| match item {
                    ast::MemberItem::Member(member) => vec![&member.type_],
                    ast::MemberItem::Group(group) => group
                        .iter()
                        .filter_map(|item| match item {
                            ast::MemberItem::Member(member) => Some(&member.type_),
                            _ => None,
                        })
                        .collect(),
                    ast::MemberItem::ComponentsOf(taken) => vec![&**taken],
                    ast::MemberItem::ExtensionMarker => Vec::new(),
                })
                .collect(),
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => vec![&**element],
            _ => Vec::new(),
        };

        inner.into_iter().all(|inner| self.all_found(inner, module))
    }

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

        let unresolved = |builder: &Self,
                          problems: &mut Vec<Unresolved>,
                          kind: UnresolvedKind,
                          reason: String| {
            problems.push(builder.unresolved(kind, reason, context));

            Setting::Unresolved(ast::Value::Type(Box::new(type_.clone())))
        };

        let found = match &type_.common.module_name {
            Some(module) => match self.values.lookup.module(module) {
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
            Found::Elsewhere(from) => {
                let why =
                    format!("type '{name}' is imported from module '{from}', which is not given");

                self.not_read(
                    subject,
                    &why,
                    "it is not resolved, and its object is not checked for it",
                    Some(&from),
                    String::new(),
                    context,
                );

                unresolved(self, problems, UnresolvedKind::NotRead, why)
            }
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

                unresolved(
                    self,
                    problems,
                    UnresolvedKind::Invalid,
                    format!("type '{name}' is not found"),
                )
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
                            Some(Json::String(name)) => self.values.lookup.module(&name)?,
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
                            let (m, t) = self.values.lookup.at(from, Section::Type, &name)?;

                            format!("{}.{}", self.modules[m].name, self.modules[m].types[t].name)
                        };

                        map.insert("name".to_string(), Json::String(qualified));
                    }
                    Some("ComponentsOf") => {
                        let name = map.get("type_name")?.as_str()?;
                        let (m, t) = self.values.lookup.at(module, Section::Type, name)?;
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
                let m = self.values.lookup.module(&name.module)?;
                let t = self.values.lookup.defined(m, Section::Type, &name.name)?;

                Some((&self.modules[m].types[t].type_, m))
            }
            TypeSetting::ReferenceWith { type_, .. } | TypeSetting::Other(type_) => {
                Some((type_, module))
            }
        }
    }

    /// A type past the references with no more than a name that it is,
    /// its module, and the type assignment it is, if it is one, or
    /// `None` if the steps of comparing objects are spent on the way:
    /// each reference is one.
    fn unfold<'s>(&'s self, type_: &'s Type, module: usize) -> Option<Unfolded<'s>> {
        let (mut type_, mut module, mut assignment) = (type_, module, None);

        // A type that is defined by itself alone is an error of the
        // compiler, so this ends.
        while let Body::Referenced(name) = &type_.body {
            if !is_plain(type_)
                || name.contains('.')
                || name.contains('&')
                || crate::compile::is_x680_type_name(name)
            {
                break;
            }

            let from = match &type_.common.module_name {
                Some(name) => match self.values.lookup.module(name) {
                    Some(from) => from,
                    None => break,
                },
                None => module,
            };
            let Some((m, t)) = self.values.lookup.at(from, Section::Type, name) else {
                break;
            };

            if !self.spend() {
                return None;
            }

            (type_, module, assignment) = (&self.modules[m].types[t].type_, m, Some((m, t)));
        }

        Some((type_, module, assignment))
    }

    /// Tells that a comparison met `DEPTH`, if it met no other limit.
    fn met_depth(&self) {
        if self.met.get().is_none() {
            self.met.set(Some(Limit::Depth));
        }
    }

    /// Spends a step of comparing objects, if one is left.
    fn spend(&self) -> bool {
        match self.compared.get() {
            0 => {
                self.met.set(Some(Limit::Compared));

                false
            }
            left => {
                self.compared.set(left - 1);

                true
            }
        }
    }

    /// Whether two types are surely different: of different kinds, or
    /// with members of different names, or of types that are. What it
    /// can not tell is not different. Each type it looks at, and each
    /// reference it follows, is a step of comparing objects.
    fn types_differ(&self, (a, ma): (&Type, usize), (b, mb): (&Type, usize), depth: usize) -> bool {
        if depth > DEPTH {
            self.met_depth();

            return false;
        }

        if !self.spend() {
            return false;
        }

        let Some((a, ma, ra)) = self.unfold(a, ma) else {
            return false;
        };
        let Some((b, mb, rb)) = self.unfold(b, mb) else {
            return false;
        };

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
            (Body::Sequence(x), Body::Sequence(y)) => {
                self.members_differ((x, ma), (y, mb), true, depth)
            }
            (Body::Set(x), Body::Set(y)) | (Body::Choice(x), Body::Choice(y)) => {
                self.members_differ((x, ma), (y, mb), false, depth)
            }
            (Body::SequenceOf(x, _), Body::SequenceOf(y, _))
            | (Body::SetOf(x, _), Body::SetOf(y, _)) => {
                self.types_differ((x, ma), (y, mb), depth + 1)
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
    /// different. Those of a SET or a CHOICE, not `ordered`, may be the
    /// same in another order, as `SET { a INTEGER, b BOOLEAN }` and
    /// `SET { b BOOLEAN, a INTEGER }` are where tags are not automatic,
    /// and the same members in another order are not told apart.
    fn members_differ(
        &self,
        (x, mx): (&[MemberItem], usize),
        (y, my): (&[MemberItem], usize),
        ordered: bool,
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

        let names = |items: &[MemberItem]| -> Vec<Option<String>> {
            items
                .iter()
                .map(|item| match item {
                    MemberItem::Member(member) => Some(member.name.clone()),
                    _ => None,
                })
                .collect()
        };

        if !ordered && names(x) != names(y) {
            let (mut a, mut b) = (names(x), names(y));

            a.sort_unstable();
            b.sort_unstable();

            // Other names, or the same in another order.
            return a != b;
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
            .any(|(a, b)| self.types_differ((a, mx), (b, my), depth + 1))
    }

    // ------------------------------------------------------------------
    // Values

    /// Whether the value field `f` of class `c` of module `m` is of an
    /// OBJECT IDENTIFIER or a RELATIVE-OID.
    fn is_object_identifier(&self, m: usize, c: usize, f: usize) -> bool {
        let field = &self.modules[m].object_classes[c].fields[f];

        self.values
            .chain(&field.type_, m, None)
            .is_ok_and(|chain| matches!(chain.kind, Kind::ObjectIdentifier | Kind::RelativeOid))
    }

    /// A value of the value field `f` of class `c` of module `m`, written
    /// in module `module`, as a value of the type of the field, which
    /// `values` tells. A value by reference is followed to the value it
    /// is, however long the way.
    fn value(
        &self,
        value: &ast::Value,
        m: usize,
        c: usize,
        f: usize,
        module: usize,
    ) -> Result<SettingValue, Problem> {
        let field = &self.modules[m].object_classes[c].fields[f];

        Ok(
            match self.values.typed(value, module, &field.type_, m, None)? {
                Typed::Boolean(value) => SettingValue::Boolean(value),
                Typed::Integer(number) => match i128::try_from(&number) {
                    Ok(number) => SettingValue::Integer(number),
                    Err(_) => {
                        return Err(Problem::Unresolved(
                            "its value is too large to be read".to_string(),
                        ));
                    }
                },
                Typed::Enumerated(name) => SettingValue::Enumerated(name),
                Typed::Text(text) => SettingValue::String(text),
                Typed::Null => SettingValue::Null,
                Typed::Other(value) => SettingValue::Other(value),
            },
        )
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
                if self.is_object_identifier(m, c, f) {
                    return match self.arcs(value, module) {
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
    /// in `module`, with the values it names followed, however many, or
    /// `None` if a name in it is not found or a value is defined by
    /// itself.
    fn arcs(&self, value: &ast::Value, module: usize) -> Option<Vec<BigInt>> {
        let arc = |value: &ast::Value| match value {
            // Of any size: a UUID is one arc (X.667).
            ast::Value::Number(number) => number
                .to_string()
                .parse::<BigInt>()
                .ok()
                .filter(|arc| *arc >= BigInt::ZERO),
            _ => None,
        };
        // The components after a value by reference that begins a value
        // (X.680 32.5), the last first, each of what it is written in.
        let mut after: Vec<&[ast::Value]> = Vec::new();
        let mut passed: HashSet<(usize, usize)> = HashSet::new();
        let (mut value, mut module) = (value, module);

        loop {
            let follow = match value {
                ast::Value::Identifier(name) => Some((name, 0)),
                ast::Value::List(components) => match components.first() {
                    Some(ast::Value::Identifier(name))
                        if self
                            .values
                            .lookup
                            .at(module, Section::Value, name)
                            .is_some() =>
                    {
                        Some((name, 1))
                    }
                    _ => None,
                },
                _ => return None,
            };
            let Some((name, skip)) = follow else {
                break;
            };
            let (m, v) = self.values.lookup.at(module, Section::Value, name)?;

            if !passed.insert((m, v)) {
                return None;
            }

            if let ast::Value::List(components) = value {
                after.push(&components[skip..]);
            }

            (value, module) = (&self.modules[m].values[v].value, m);
        }

        let ast::Value::List(first) = value else {
            return None;
        };
        let mut arcs = Vec::new();

        for components in std::iter::once(first.as_slice()).chain(after.into_iter().rev()) {
            for component in components {
                match component {
                    ast::Value::NamedValue(_, number) => arcs.push(arc(number)?),
                    // A name of X.660 is a number.
                    ast::Value::Identifier(name) => arcs.push(named_arc(&arcs, name)?),
                    other => arcs.push(arc(other)?),
                }
            }
        }

        Some(arcs)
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
                if self.is_object_identifier(m, c, f)
                    && let Some(arcs) = self.arcs(value, module)
                {
                    let arcs: Vec<String> = arcs.iter().map(BigInt::to_string).collect();

                    return format!("{{ {} }}", arcs.join(" "));
                }

                notation(value)
            }
        }
    }

    // ------------------------------------------------------------------
    // Object sets

    /// Tells, as not read, the objects given as actual parameters to
    /// parameterized types in type assignment `t` of module `m`, alone
    /// or in a set, that the parser could not read with their class, as
    /// one with a setting in a form it does not read: what the type is
    /// made of them is not checked.
    fn objects_given_to_type(&mut self, m: usize, t: usize) {
        fn unread<'t>(type_: &'t Type, found: &mut Vec<(&'t str, usize)>) {
            if let (Body::Referenced(name), Some(parameters)) =
                (&type_.body, &type_.common.actual_parameters)
            {
                for (index, parameter) in parameters.iter().enumerate() {
                    let is_unread = match parameter {
                        ast::Value::UnresolvedObject(_) => true,
                        ast::Value::ObjectSet(members) => members
                            .iter()
                            .any(|member| matches!(member, ast::Value::UnresolvedObject(_))),
                        _ => false,
                    };

                    if is_unread {
                        found.push((name, index));
                    }

                    if let ast::Value::Type(inner) = parameter {
                        unread(inner, found);
                    }
                }
            }

            match &type_.body {
                Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => {
                    for item in items {
                        let members: Vec<&MemberItem> = match item {
                            MemberItem::Group(group) => group.iter().collect(),
                            other => vec![other],
                        };

                        for member in members {
                            if let MemberItem::Member(member) = member {
                                unread(&member.type_, found);
                            }
                        }
                    }
                }
                Body::SequenceOf(element, _) | Body::SetOf(element, _) => unread(element, found),
                _ => {}
            }
        }

        let modules = self.modules;
        let assignment = &modules[m].types[t];
        let mut found = Vec::new();

        unread(&assignment.type_, &mut found);

        if found.is_empty() {
            return;
        }

        let context = Context::new(Context {
            module: m,
            location: assignment.location,
            owner: format!("type '{}' in module '{}'", assignment.name, modules[m].name),
            root: String::new(),
        });

        for (name, index) in found {
            self.not_read(
                &format!(
                    "Actual parameter {} of '{name}' in {}",
                    index + 1,
                    context.owner
                ),
                "it has an object that the compiler does not read with its class",
                "the object is not checked, nor what the type is made of it",
                None,
                String::new(),
                &context,
            );
        }
    }

    /// The object-set assignment `s` of module `m`, in its place.
    fn named_set(&mut self, m: usize, s: usize) -> Result<(), String> {
        let modules = self.modules;
        let assignment = &modules[m].object_sets[s];
        let context = Context::new(Context {
            module: m,
            location: assignment.location,
            owner: format!(
                "object set '{}' in module '{}'",
                assignment.name, modules[m].name
            ),
            root: String::new(),
        });
        let name = Name::new(&modules[m].name, &assignment.name);
        let (set, meta) = match self.set_parameters(m, s) {
            // Its class may be a dummy parameter, and so may its members.
            Some(reason) => {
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
                    unresolved: vec![self.telling(Item::ObjectSet(m, s), |builder| {
                        builder.not_read(
                            &capitalize(&context.owner),
                            &reason,
                            "its objects are not resolved, and its UNIQUE fields are not checked",
                            None,
                            reason.clone(),
                            &context,
                        )
                    })],
                };

                (set, SetMeta::default())
            }
            None => self.telling(Item::ObjectSet(m, s), |builder| {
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
        class: Result<(usize, usize), (Name, UnresolvedKind, String)>,
        name: Option<Name>,
        context: &Context,
    ) -> Result<(ObjectSet, SetMeta), String> {
        let class_name = match &class {
            Ok(found) => self.class_name(*found),
            Err((name, _, _)) => name.clone(),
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
            Err((_, kind, reason)) => {
                set.unresolved.push(self.unresolved(kind, reason, context));

                return Ok((set, meta));
            }
        };

        if self.is_parameterized(class) {
            let why = format!(
                "its class '{}' is parameterized, which is not supported",
                set.class.name
            );
            let unresolved = self.not_read(
                &capitalize(&context.owner),
                &why,
                "its objects are not resolved, and its UNIQUE fields are not checked",
                None,
                why.clone(),
                context,
            );

            set.unresolved.push(unresolved);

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
                        set.unresolved.push(self.unresolved(
                            UnresolvedKind::Inside,
                            "an object in it is not resolved".to_string(),
                            context,
                        ));
                    }

                    self.add(&mut set, &mut members_of, id, context);
                }
                ast::Value::UnsupportedValue => {
                    let why = "it has EXCEPT, ALL EXCEPT, ^, INTERSECTION, objects of objects or \
                               a set given actual parameters, which are not supported";
                    let unresolved = self.not_read(
                        &capitalize(&context.owner),
                        why,
                        "those members are not followed, and its UNIQUE fields are checked \
                         among its other objects only",
                        None,
                        why.to_string(),
                        context,
                    );

                    set.unresolved.push(unresolved);
                }
                _ => {
                    let unresolved = self.not_read(
                        &capitalize(&context.owner),
                        "a member of it is in a form the compiler does not read",
                        "that member is not followed, and its UNIQUE fields are checked among \
                         its other objects only",
                        None,
                        "a member of it is not read".to_string(),
                        context,
                    );

                    set.unresolved.push(unresolved);
                }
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

            let unresolved = self.limit_met(
                Limit::Flattened,
                "it does not have all its objects, and its UNIQUE fields are not checked",
                format!(
                    "the object sets of the specification have more than {FLATTENED} objects in \
                     all, which are not followed"
                ),
                context,
            );

            set.unresolved.push(unresolved);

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
                    UnresolvedKind::Invalid,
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
                        set.unresolved.push(self.unresolved(
                            UnresolvedKind::Inside,
                            format!("'{name}' is not resolved"),
                            context,
                        ));
                    }

                    self.add(set, members, id, context);
                }
                _ => {
                    let other = self.named_sets[&(m, index)];

                    set.extensible |= self.sets[other.0].extensible;

                    if !self.sets[other.0].is_resolved() {
                        set.unresolved.push(self.unresolved(
                            UnresolvedKind::Inside,
                            format!("'{name}' is not resolved"),
                            context,
                        ));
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
            let why = format!("'{name}' is imported from module '{from}', which is not given");
            let unresolved = self.not_read(
                &subject,
                &why,
                "it is not followed, and the UNIQUE fields of the set are checked among its \
                 other objects only",
                Some(&from),
                why.clone(),
                context,
            );

            set.unresolved.push(unresolved);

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
                    UnresolvedKind::Invalid,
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
                set.unresolved.push(self.unresolved(
                    UnresolvedKind::Invalid,
                    format!("'{name}' names no object or object set"),
                    context,
                ));
            }
        }

        Ok(())
    }

    /// The setting of field `f` of an object of class `class`, given or
    /// its default, and what is told of it.
    fn setting_at(
        &self,
        id: ObjectId,
        (m, c): (usize, usize),
        f: usize,
    ) -> Option<(&Setting, SettingMeta)> {
        let object = &self.objects[id.0];

        match object
            .settings
            .binary_search_by_key(&f, |setting| setting.index)
        {
            Ok(at) => Some((&object.settings[at].setting, self.meta[id.0].settings[at])),
            Err(_) => self
                .defaults
                .get(&(m, c, f))
                .map(|default| (&default.setting, default.meta)),
        }
    }

    /// Fails if two objects of a set that are surely different have
    /// surely the same value of a field that is UNIQUE (X.681 9.19).
    ///
    /// The objects are put in groups by the value of the field, and only
    /// those of one group, whose values are surely the same, are
    /// compared, to tell one object written twice from two.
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

        // Whether two objects compared too deep to tell them apart were
        // told of.
        let mut too_deep = false;

        for (f, field) in unique {
            let mut groups: HashMap<u32, Vec<ObjectId>> = HashMap::new();

            for &id in &set.objects {
                if self.meta[id.0].class != Some((m, c)) {
                    continue;
                }

                let Some((Setting::Value(_), SettingMeta { key: Some(key), .. })) =
                    self.setting_at(id, (m, c), f)
                else {
                    continue;
                };
                let group = groups.entry(key).or_default();

                for &first in group.iter() {
                    self.met.set(None);

                    let answer = match self.compared.get() {
                        0 => {
                            self.met.set(Some(Limit::Compared));

                            Answer::Unknown
                        }
                        _ => self.compare(first, id, 0),
                    };

                    match self.met.take() {
                        Some(Limit::Compared) => {
                            let unresolved = self.limit_met(
                                Limit::Compared,
                                "the values of its UNIQUE fields are not all checked",
                                format!(
                                    "the values of its UNIQUE fields are not checked, as objects \
                                     with the same value were compared for more than {COMPARED} \
                                     steps in all"
                                ),
                                context,
                            );

                            set.unresolved.push(unresolved);

                            return Ok(());
                        }
                        Some(_) if !too_deep => {
                            too_deep = true;

                            let unresolved = self.limit_met(
                                Limit::Depth,
                                &format!(
                                    "objects of it with the same value of field '{field}' are \
                                     not told apart, as what is in them is deeper"
                                ),
                                format!(
                                    "objects of it with the same value of field '{field}' are \
                                     compared {DEPTH} levels deep, and may be two"
                                ),
                                context,
                            );

                            set.unresolved.push(unresolved);
                        }
                        _ => {}
                    }

                    if answer != Answer::Different {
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
                    let Some((Setting::Value(value), meta)) = self.setting_at(id, (m, c), f) else {
                        unreachable!()
                    };
                    let value = value.clone();

                    return Err(format!(
                        "{} has {objects} with the same value {} of field '{field}', which is \
                         UNIQUE{}.",
                        capitalize(&context.owner),
                        self.describe_value(&value, m, c, f, meta.module),
                        self.place_text(context.location)
                    ));
                }

                group.push(id);
            }
        }

        Ok(())
    }

    /// Whether two objects are surely the same, surely different, or
    /// neither as far as the compiler can tell. Their settings are
    /// compared field by field, in the order of the fields of their
    /// class, each a step of comparing objects.
    fn compare(&self, a: ObjectId, b: ObjectId, depth: usize) -> Answer {
        if a == b {
            return Answer::Same;
        }

        if let (Some(x), Some(y)) = (self.meta[a.0].key, self.meta[b.0].key)
            && x == y
        {
            return Answer::Same;
        }

        if depth > DEPTH {
            self.met_depth();

            return Answer::Unknown;
        }

        if !self.spend() {
            return Answer::Unknown;
        }

        let (x, y) = (&self.objects[a.0], &self.objects[b.0]);
        let Some(class) = self.meta[a.0].class.filter(|_| x.class == y.class) else {
            return Answer::Unknown;
        };

        if self.meta[b.0].class != Some(class) {
            return Answer::Unknown;
        }

        let resolved = x.is_resolved() && y.is_resolved();
        let (mut i, mut j) = (0, 0);
        let mut answer = Answer::Same;

        while i < x.settings.len() || j < y.settings.len() {
            let fx = x
                .settings
                .get(i)
                .map_or(usize::MAX, |setting| setting.index);
            let fy = y
                .settings
                .get(j)
                .map_or(usize::MAX, |setting| setting.index);
            let f = fx.min(fy);

            i += usize::from(fx == f);
            j += usize::from(fy == f);

            let found = match (self.setting_at(a, class, f), self.setting_at(b, class, f)) {
                (Some(sx), Some(sy)) => self.compare_settings(sx, sy, depth),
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

    /// Whether two settings are surely the same, surely different, or
    /// neither as far as the compiler can tell, a step of comparing
    /// objects.
    fn compare_settings(
        &self,
        (x, mx): (&Setting, SettingMeta),
        (y, my): (&Setting, SettingMeta),
        depth: usize,
    ) -> Answer {
        if let (Some(kx), Some(ky)) = (mx.key, my.key)
            && kx == ky
        {
            return Answer::Same;
        }

        if !self.spend() {
            return Answer::Unknown;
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

                match self.types_differ(x, y, 0) {
                    true => Answer::Different,
                    false => Answer::Unknown,
                }
            }
            (Setting::Object(x), Setting::Object(y)) => self.compare(*x, *y, depth + 1),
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

#[cfg(test)]
mod tests {
    use crate::{Input, information_objects};

    /// The settings of two objects are compared by the fields they give,
    /// and not by each field of their class: 100 objects with the same
    /// UNIQUE value, all compared in pairs, of a class of 1000 defaults,
    /// take a few steps for each pair, where each pair looked each field
    /// up by name and took 22 seconds.
    #[test]
    fn objects_are_compared_by_the_settings_they_give() {
        let (objects, fields) = (100, 1000);
        let mut text =
            String::from("M DEFINITIONS ::= BEGIN\nC ::= CLASS { &id INTEGER UNIQUE, &T");

        for at in 0..fields {
            text.push_str(&format!(", &f{at} INTEGER DEFAULT 1"));
        }

        text.push_str(" }\n");

        // Of one `&id`, and of types the compiler can not tell apart, so
        // that each pair is compared.
        for at in 0..objects {
            text.push_str(&format!("o{at} C ::= {{ &id 1, &T INTEGER (0..{at}) }}\n"));
        }

        let all: Vec<String> = (0..objects).map(|at| format!("o{at}")).collect();

        text.push_str(&format!("S C ::= {{ {} }}\nEND\n", all.join(" | ")));

        let view = information_objects(&Input::String(text)).unwrap();
        let pairs = objects * (objects - 1) / 2;

        assert!(view.object_set("M", "S").unwrap().is_resolved());
        assert!(
            view.comparison_steps() <= 8 * pairs,
            "{} steps for {pairs} pairs",
            view.comparison_steps()
        );
        assert!(view.comparison_steps() >= pairs);
    }
}
