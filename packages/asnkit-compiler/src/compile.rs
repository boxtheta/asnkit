// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! Resolves a parsed specification to what is needed to encode and decode
//! its types, as the Python compiler does in `Compiler.pre_process()` and
//! in `resolver.py`, in the same order, so that the first error is the
//! same.
//!
//! In a resolved specification `COMPONENTS OF` is expanded, `EXTENSIBILITY
//! IMPLIED` is applied, every tag has its number and is explicit or
//! implicit, parameterized types are replaced by what they are with their
//! actual parameters, sizes, ranges and numbers are numbers, and a
//! reference to a type of another module tells which module.

use crate::ast::*;
use serde_json::Value as Json;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

pub type CompileResult<T> = Result<T, String>;

#[path = "effective.rs"]
mod effective;

#[path = "any_defined_by.rs"]
pub mod any_defined_by;

#[path = "checks.rs"]
mod checks;

#[path = "jer.rs"]
mod jer;

#[path = "defaults.rs"]
mod defaults;
pub(crate) use checks::cycles;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Types,
    Values,
    ObjectClasses,
}

impl Section {
    fn debug_string(self) -> &'static str {
        match self {
            Section::Types => "type",
            Section::Values => "value",
            Section::ObjectClasses => "object class",
        }
    }
}

/// `text` with its first letter in upper case.
pub(crate) fn capitalize(text: &str) -> String {
    let mut chars = text.chars();

    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The names of the types that are built in, which are not looked up.
pub(crate) fn is_builtin_type_name(name: &str) -> bool {
    const NAMES: [&str; 39] = [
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
        "ANY DEFINED BY",
        "BIT STRING",
        "CHOICE",
        "ENUMERATED",
        "INTEGER",
        "SEQUENCE",
        "SEQUENCE OF",
        "SET",
        "SET OF",
    ];

    NAMES.contains(&name)
}

/// The associated type of `CHARACTER STRING` (X.680 44.5), for its
/// values and its constraints, without its own constraint, `WITH
/// COMPONENTS { ..., data-value-descriptor ABSENT }`, and its tags: those
/// of its codecs are in the runtimes.
pub(crate) static CHARACTER_STRING: std::sync::LazyLock<Type> = std::sync::LazyLock::new(|| {
    fn member(name: &str, body: Body, optional: bool) -> MemberItem {
        MemberItem::Member(Member {
            name: name.to_string(),
            type_: Type::new(body),
            optional,
            default: None,
            raw_default: None,
            location: None,
            pragmas: Vec::new(),
            source: Source::default(),
        })
    }

    let builtin = |name: &str| Body::Builtin(name.to_string());
    let oid = || builtin("OBJECT IDENTIFIER");

    Type::new(Body::Sequence(vec![
        member(
            "identification",
            Body::Choice(vec![
                member(
                    "syntaxes",
                    Body::Sequence(vec![
                        member("abstract", oid(), false),
                        member("transfer", oid(), false),
                    ]),
                    false,
                ),
                member("syntax", oid(), false),
                member("presentation-context-id", Body::Integer(None), false),
                member(
                    "context-negotiation",
                    Body::Sequence(vec![
                        member("presentation-context-id", Body::Integer(None), false),
                        member("transfer-syntax", oid(), false),
                    ]),
                    false,
                ),
                member("transfer-syntax", oid(), false),
                member("fixed", builtin("NULL"), false),
            ]),
            false,
        ),
        member("data-value-descriptor", builtin("ObjectDescriptor"), true),
        member("string-value", builtin("OCTET STRING"), false),
    ]))
});

/// The restricted character string types (X.680 41).
pub(crate) fn is_restricted_string_type(name: &str) -> bool {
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

/// The names of the built-in types of X.680 and of its useful types,
/// whether the compiler supports them or not: those of
/// `is_builtin_type_name()`, and `RELATIVE-OID`, `TIME`, `OID-IRI` and
/// `RELATIVE-OID-IRI`, which it does not.
pub(crate) fn is_x680_type_name(name: &str) -> bool {
    is_builtin_type_name(name)
        || matches!(
            name,
            "RELATIVE-OID" | "TIME" | "OID-IRI" | "RELATIVE-OID-IRI"
        )
}

fn is_object_class_type_name(name: &str) -> bool {
    name.contains('&')
}

pub struct Compiler {
    pub modules: Vec<Module>,
    /// The names of the files the modules are in, by the index of a
    /// location, to tell where something is. None for a text.
    pub files: Option<Vec<String>>,
    /// The object fields and object-set fields of the classes, which
    /// no type can use and the compiler leaves out: the module of the
    /// class, its name, and the name of the field, with what it is.
    pub dropped_fields: Vec<(usize, String, String, FieldKind)>,
    /// The value assignment each value assignment that names another comes
    /// to, by module and place, followed once (`value_end()`).
    pub ends: std::cell::RefCell<HashMap<Found, Found>>,
    /// How many more parts of values may be put in the place of dummy
    /// values in defaults, in all the types given actual parameters, or
    /// `None` once more were (`WRITTEN_DEFAULTS`).
    pub written_defaults: std::cell::Cell<Option<usize>>,
    /// How many bytes `COMPONENTS OF` has copied into the types that take
    /// them in, in all the specification (`TAKEN_IN_BYTES`).
    pub taken_in: std::cell::Cell<usize>,
    /// How many bytes `taken_in` may come to, `TAKEN_IN_BYTES` but in
    /// tests, which meet the limit with less memory.
    pub copy_limit: usize,
    /// The value assignments, by module, of the values in braces given for
    /// dummy values that are put in constraints, each held once and named
    /// there by a name no ASN.1 can write (`shared_value()`), which are
    /// added to their modules once types are given actual parameters.
    pub shared_values: std::cell::RefCell<Vec<(usize, ValueAssignment)>>,
    /// The doubles, as their bits, of the real numbers written with more
    /// precision than a double has (`source::imprecise_reals()`), which
    /// the syntax tree has as their doubles: a value of a REAL of one of
    /// them may be another number than its double.
    pub imprecise: std::collections::HashSet<u64>,
}

/// How many parts of values, as an integer or a value in braces with
/// what is in it, are put in the place of dummy values in defaults at
/// most, in all the types of a specification given actual parameters, as
/// a value given for a dummy value is written in each default it is in:
/// a type of 6000 members each `DEFAULT d`, given 6000 integers for `d`,
/// writes 36 million, more than there is memory for.
pub(crate) const WRITTEN_DEFAULTS: usize = 1 << 21;

/// What checks the values in the types given actual parameters, given the
/// modules, the names of the files, and whether a type or a value is given
/// actual parameters (`Compiler::resolve_checking()`).
pub type Instances<'a> = dyn FnMut(&[Module], Option<&[String]>, bool) + 'a;

/// Where an assignment is found: the module and its place among the
/// assignments of its kind.
type Found = (usize, usize);

impl Compiler {
    fn module_index(&self, name: &str) -> Option<usize> {
        self.modules.iter().position(|module| module.name == name)
    }

    fn count(&self, module: usize, section: Section) -> usize {
        match section {
            Section::Types => self.modules[module].types.len(),
            Section::Values => self.modules[module].values.len(),
            Section::ObjectClasses => self.modules[module].object_classes.len(),
        }
    }

    fn position(&self, module: usize, section: Section, name: &str) -> Option<usize> {
        let module = &self.modules[module];

        match section {
            Section::Types => module.types.iter().position(|t| t.name == name),
            Section::Values => module.values.iter().position(|v| v.name == name),
            Section::ObjectClasses => module.object_classes.iter().position(|c| c.name == name),
        }
    }

    /// `lookup_in_modules()`, with its messages.
    fn lookup(&self, section: Section, name: &str, module: usize) -> CompileResult<Found> {
        self.lookup_through(section, name, module, &mut Vec::new())
    }

    /// `lookup()`, through the modules `through` that the name is
    /// imported from already. A module that imports the name from itself,
    /// or from one that imports it from the first, has it nowhere, and
    /// was followed until the stack ran out.
    fn lookup_through(
        &self,
        section: Section,
        name: &str,
        module: usize,
        through: &mut Vec<usize>,
    ) -> CompileResult<Found> {
        let _ = self.count(module, section);
        let module_name = &self.modules[module].name;
        let debug_string = section.debug_string();

        if let Some(position) = self.position(module, section, name) {
            return Ok((module, position));
        }

        if through.contains(&module) {
            return Err(format!(
                "{} '{}' not found in module '{}'.",
                capitalize(debug_string),
                name,
                module_name
            ));
        }

        through.push(module);

        for import in &self.modules[module].imports {
            if !import.symbols.iter().any(|symbol| symbol == name) {
                continue;
            }

            let Some(from) = self.module_index(&import.module) else {
                return Err(format!(
                    "Module '{}' cannot import {} '{}' from missing module '{}'.",
                    module_name, debug_string, name, import.module
                ));
            };

            return self
                .lookup_through(section, name, from, through)
                .map_err(|_| {
                    format!(
                        "{} '{}' imported by module '{}' not found in module '{}'.",
                        capitalize(debug_string),
                        name,
                        module_name,
                        import.module
                    )
                });
        }

        Err(format!(
            "{} '{}' not found in module '{}'.",
            capitalize(debug_string),
            name,
            module_name
        ))
    }

    pub(crate) fn lookup_type(&self, name: &str, module: usize) -> CompileResult<Found> {
        self.lookup(Section::Types, name, module)
    }

    /// The value that `name` names as seen from `module`, past the values
    /// that name others, and the module it is in.
    fn lookup_value(&self, name: &str, module: usize) -> CompileResult<(Value, usize)> {
        let (m, v) = self.value_end(self.lookup(Section::Values, name, module)?);

        // A named number of its own type is that number (X.680 19.6).
        if let Some(Value::Identifier(own)) = self.own_name((m, v))
            && let Body::Integer(Some(numbers)) = &self.own_type((m, v)).body
            && let Some(number) = numbers.iter().find(|number| number.name == own)
        {
            return Ok((number.number.clone(), m));
        }

        Ok((self.modules[m].values[v].value.clone(), m))
    }

    /// The type of the value assignment at `at`, past references.
    fn own_type(&self, (m, v): Found) -> Type {
        let assignment = &self.modules[m].values[v];
        let type_ = match assignment.source.type_.as_deref() {
            Some(type_) => type_.clone(),
            None => Type::new(Body::Referenced(assignment.type_.clone())),
        };

        self.resolve_type_and_module(&type_, m).0
    }

    /// The value of the value assignment at `at` if it is a name of its
    /// own type, a named number or an item of an enumeration (X.680 19.6,
    /// 20.4), and not a reference to another value.
    fn own_name(&self, at: Found) -> Option<Value> {
        let Value::Identifier(name) = &self.modules[at.0].values[at.1].value else {
            return None;
        };
        let is_own = match &self.own_type(at).body {
            Body::Integer(Some(numbers)) => numbers.iter().any(|number| &number.name == name),
            Body::Enumerated(items) => items
                .iter()
                .any(|item| matches!(item, EnumItem::Number(n) if &n.name == name)),
            _ => false,
        };

        is_own.then(|| Value::Identifier(name.clone()))
    }

    /// The value assignment that the one at `at` comes to, following those
    /// that name another value, each once in all: a value defined by
    /// itself comes to where its way meets itself, and stays a name, which
    /// is told as such once the values are checked.
    fn value_end(&self, at: Found) -> Found {
        let mut way = Vec::new();
        let mut seen = HashSet::new();
        let mut at = at;

        let end = loop {
            if let Some(&end) = self.ends.borrow().get(&at) {
                break end;
            }

            if !seen.insert(at) {
                break at;
            }

            way.push(at);

            let Value::Identifier(next) = &self.modules[at.0].values[at.1].value else {
                break at;
            };

            // A name of its own type, as `v T ::= six`, names no value.
            if self.own_name(at).is_some() {
                break at;
            }

            match self.lookup(Section::Values, next, at.0) {
                Ok(found) => at = found,
                Err(_) => break at,
            }
        };

        let mut ends = self.ends.borrow_mut();

        for on in way {
            ends.insert(on, end);
        }

        end
    }

    fn lookup_object_class(&self, name: &str, module: usize) -> CompileResult<Found> {
        self.lookup(Section::ObjectClasses, name, module)
    }

    /// The type of the field of an object class, `CLASS.&field`.
    fn lookup_object_class_type(
        &self,
        type_name: &str,
        module: usize,
    ) -> CompileResult<Option<(Type, usize)>> {
        let (class_name, member_name) = type_name.split_once('.').unwrap_or((type_name, ""));
        let (m, c) = self.lookup_object_class(class_name, module)?;

        for field in &self.modules[m].object_classes[c].fields {
            if field.name == member_name {
                return Ok(Some((field.type_.clone(), m)));
            }
        }

        Ok(None)
    }

    /// If a type is an untagged CHOICE, an untagged open type or an untagged
    /// ANY, past references that have no tag of their own (X.680 31.2.7 c).
    fn is_untagged_choice_or_open_type(&self, type_: &Type, module: usize) -> bool {
        let mut current = type_.clone();
        let mut module = module;

        for _ in 0..10_000 {
            let type_name = current.type_name();

            if matches!(
                type_name.as_str(),
                "CHOICE" | "OpenType" | "ANY" | "ANY DEFINED BY"
            ) {
                return true;
            }

            let next = if is_object_class_type_name(&type_name) {
                // The tag of the field is not applied.
                match self.lookup_object_class_type(&type_name, module) {
                    Ok(Some((mut field, m))) => {
                        field.common.tag = None;

                        Some((field, m))
                    }
                    _ => None,
                }
            } else {
                self.lookup_type(&type_name, module)
                    .ok()
                    .map(|(m, t)| (self.modules[m].types[t].type_.clone(), m))
            };

            match next {
                Some((next, m)) if next.common.tag.is_none() => {
                    current = next;
                    module = m;
                }
                _ => return false,
            }
        }

        false
    }

    /// The descriptor a type ends in, following references.
    fn resolve_type_descriptor(&self, type_: &Type, module: usize) -> Type {
        self.resolve_type_and_module(type_, module).0
    }

    /// The descriptor a type ends in, following references, and the module
    /// it is found in.
    fn resolve_type_and_module(&self, type_: &Type, module: usize) -> (Type, usize) {
        let mut current = type_.clone();
        let mut module = module;

        loop {
            let type_name = current.type_name();

            if is_object_class_type_name(&type_name) {
                match self.lookup_object_class_type(&type_name, module) {
                    Ok(Some((member_type, m))) => {
                        current = member_type;
                        module = m;
                    }
                    _ => return (current, module),
                }
            } else {
                match self.lookup_type(&type_name, module) {
                    Ok((m, t)) => {
                        current = self.modules[m].types[t].type_.clone();
                        module = m;
                    }
                    Err(_) => return (current, module),
                }
            }
        }
    }
}

/// The members of a type that has them, with the groups kept.
fn members_of(type_: &mut Type) -> Option<&mut Vec<MemberItem>> {
    match &mut type_.body {
        Body::Sequence(members) | Body::Set(members) | Body::Choice(members) => Some(members),
        _ => None,
    }
}

fn members_ref(type_: &Type) -> Option<&Vec<MemberItem>> {
    match &type_.body {
        Body::Sequence(members) | Body::Set(members) | Body::Choice(members) => Some(members),
        _ => None,
    }
}

// ----------------------------------------------------------------------
// COMPONENTS OF

/// How many bytes `COMPONENTS OF` copies, in all the types of a
/// specification, at most, as `crate::weight` counts them: the blocks of
/// what it copies, with what the compiler makes of each member, named item
/// and component of `WITH COMPONENTS` once copied, so that the memory a
/// specification takes of what `COMPONENTS OF` copies is near this,
/// whatever the members are (from 0.89 to 1.11 MiB a million bytes, of
/// members of every kind measured). As `COMPONENTS OF` in a type in a type
/// takes in what it takes in, a few types may take in more members than
/// there is memory for, as each of types `A2 ::= SEQUENCE { x SEQUENCE {
/// COMPONENTS OF A1 }, y SEQUENCE { COMPONENTS OF A1 } }` taking in two of
/// the one before it takes in twice as many, and twenty of them a million,
/// each written in a compiled specification where it is taken in. They are
/// counted in all the types and not in each, as two such ways of types,
/// each within a limit of its own, may need more memory than there is.
/// What `COMPONENTS OF` takes in of a type is worked out once, and is
/// counted where it is copied, and once more as it is held. 2.0.0-rc8
/// compiled at most about 1 237 000 000 bytes of it in 2 GiB (4100 types of
/// `COMPONENTS OF` a type of a hundred members each of ten constraints),
/// which compile in 1.1 GB; the limit, a twelfth more, is met at 1.3 GB at
/// most, and what is under it takes 1.5 GB at most.
pub(crate) const TAKEN_IN_BYTES: usize = 5 << 28;

/// The root members of a type, with what `COMPONENTS OF` in them takes
/// in, the module they are written in, and how many members they are,
/// with those in their types.
type Root = (Rc<Vec<MemberItem>>, usize, usize, Option<String>);

/// What `COMPONENTS OF` takes in of each type, taken in once.
#[derive(Default)]
pub(crate) struct Taking {
    /// The root members of each type taken in already, by its module and
    /// its place, with what `COMPONENTS OF` in them takes in, and how many
    /// members they are, with those in their types.
    taken: HashMap<(usize, usize), Root>,
    /// Those being taken in, of which one met again takes `COMPONENTS OF`
    /// itself.
    taking: HashSet<(usize, usize)>,
    /// How many types given actual parameters are taken in one another.
    depth: usize,
    /// How deep in the types of members what is taken in is, of the type
    /// being worked out.
    in_member: usize,
    /// The dummy parameters of the type being worked out, of which
    /// `COMPONENTS OF` is taken in once the type is given its actual
    /// parameters.
    dummies: Vec<String>,
    /// What the members being worked out are of, `SEQUENCE` or `SET`, of
    /// which `COMPONENTS OF` takes in a type of the same kind.
    into: &'static str,
}

impl Compiler {
    /// The members of a SEQUENCE, a SET or a CHOICE with what each
    /// `COMPONENTS OF` in them takes in, and so in the types of the
    /// members, in their types and in the elements of a SEQUENCE OF or a
    /// SET OF, as written in `module`: the root members of the type it
    /// names (X.680 25.5), with the actual parameters it is given, each
    /// name looked up in the module it is written in.
    fn take_in_items(
        &self,
        items: &[MemberItem],
        module: usize,
        taking: &mut Taking,
    ) -> CompileResult<Vec<MemberItem>> {
        let mut expanded = Vec::new();
        // The names of the members so far: once one is met twice, which is
        // an error the check of the names of members tells (X.680 25.14),
        // nothing more is taken in, as two COMPONENTS OF of one type taken
        // in each by the next would double what is copied with each.
        let mut names: HashSet<String> = HashSet::new();
        let mut twice = false;

        for item in items {
            match item {
                MemberItem::Member(member) => {
                    let mut member = member.clone();

                    taking.in_member += 1;
                    let taken = self.take_in_type(&mut member.type_, module, taking);
                    taking.in_member -= 1;

                    taken?;
                    twice |= !names.insert(member.name.clone());
                    expanded.push(MemberItem::Member(member));
                }
                MemberItem::Group(group) => {
                    let group = MemberItem::Group(self.take_in_items(group, module, taking)?);

                    for name in member_names_at_top(&group) {
                        twice |= !names.insert(name);
                    }

                    expanded.push(group);
                }
                MemberItem::ExtensionMarker => expanded.push(MemberItem::ExtensionMarker),
                MemberItem::ComponentsOf(type_)
                    if type_.common.actual_parameters.is_none()
                        && taking.dummies.contains(&type_.type_name()) =>
                {
                    expanded.push(item.clone());
                }
                MemberItem::ComponentsOf(_) if twice => {}
                MemberItem::ComponentsOf(type_) => {
                    let (root, m, size, kind) = self.root_of(type_, module, taking)?;

                    // A sequence type into a SEQUENCE, a set type into a SET.
                    let wanted = match taking.into {
                        "SET" => Some(("a SET", "set", "X.680 27.2")),
                        "SEQUENCE" => Some(("a SEQUENCE", "sequence", "X.680 25.5")),
                        _ => None,
                    };

                    if let (Some((of_kind, wanted, clause)), Some(kind)) = (wanted, &kind)
                        && kind != of_kind
                    {
                        return Err(format!(
                            "{} takes in {kind}, where COMPONENTS OF in a {} takes in a {wanted} \
                             type ({clause})",
                            components_of_named(type_, &self.modules[module].name),
                            taking.into
                        ));
                    }

                    // Each member taken in is copied into the type, with
                    // those in its type, counted in all the specification,
                    // whatever way it is taken in by.
                    let copied = self.taken_in.get().saturating_add(size);

                    self.taken_in.set(copied);

                    if copied > self.copy_limit {
                        return Err(self.taken_in_limit(type_, module));
                    }

                    for item in root.iter() {
                        let mut item = item.clone();

                        // What is taken in from another module has its names
                        // looked up there.
                        if m != module {
                            self.of_module(&mut item, m);
                        }

                        // With its tags in its type (X.680 25.10 NOTE 3).
                        as_taken_in(&mut item);

                        for name in member_names_at_top(&item) {
                            twice |= !names.insert(name);
                        }

                        expanded.push(item);
                    }
                }
            }
        }

        Ok(expanded)
    }

    /// The error of a specification of which `COMPONENTS OF type_`, in
    /// `module`, copies more than `TAKEN_IN_BYTES`.
    fn taken_in_limit(&self, type_: &Type, module: usize) -> String {
        format!(
            "The types of the specification take in by COMPONENTS OF more than \
             {} bytes of members, with their types, constraints and defaults, each \
             copied into each type that takes it in, which is a limit of the compiler, at \
             {}",
            self.copy_limit,
            components_of_named(type_, &self.modules[module].name)
        )
    }

    /// The error of a specification of which the types given actual
    /// parameters, with what `COMPONENTS OF` copies, copy more than
    /// `TAKEN_IN_BYTES`, at `used_name` given them in `module`, of which
    /// the type it is in is told with its place (`in_type()`).
    fn copied_limit(&self, used_name: &str, module: usize) -> String {
        format!(
            "The types of the specification given actual parameters, each a copy of its \
             parameterized type, with what COMPONENTS OF takes in, copy more than \
             {} bytes of types, which is a limit of the compiler, at '{used_name}' \
             given actual parameters in module '{}'",
            self.copy_limit, self.modules[module].name
        )
    }

    /// Gives a member taken in from module `m`, or the members of a group,
    /// the module they are written in, if anything in them is found by
    /// name: a type, a value, or what `COMPONENTS OF` takes in.
    fn of_module(&self, item: &mut MemberItem, m: usize) {
        match item {
            MemberItem::Member(member) => {
                // Its names, as its default and the tag of its type, are
                // looked up there, and so are those of what it takes in
                // from elsewhere, where they are written.
                member.source.module.get_or_insert(m);

                let tree = member.type_.to_tree().to_string();
                let names = tree.contains("\"ReferencedType\"")
                    || tree.contains("\"Identifier\"")
                    || (!matches!(member.type_.body, Body::Enumerated(_))
                        && member.default.as_ref().is_some_and(|default| {
                            default.to_tree().to_string().contains("\"Identifier\"")
                        }));

                if names && member.type_.common.module_name.is_none() {
                    member.type_.common.module_name = Some(self.modules[m].name.clone());
                }
            }
            MemberItem::Group(group) => {
                for inner in group.iter_mut() {
                    self.of_module(inner, m);
                }
            }
            _ => {}
        }
    }

    /// `take_in_items()` of the members of a type, and of the types in it.
    fn take_in_type(
        &self,
        type_: &mut Type,
        module: usize,
        taking: &mut Taking,
    ) -> CompileResult<()> {
        let into = match &type_.body {
            Body::Sequence(_) => "SEQUENCE",
            Body::Set(_) => "SET",
            _ => "CHOICE",
        };

        if let Some(members) = members_of(type_) {
            if members.iter().any(has_components_of) {
                let outer = std::mem::replace(&mut taking.into, into);
                let taken = self.take_in_items(members, module, taking);

                taking.into = outer;
                *members = taken?;
            }
        } else if let Body::SequenceOf(element, _) | Body::SetOf(element, _) = &mut type_.body {
            self.take_in_type(element, module, taking)?;
        }

        Ok(())
    }

    /// The root members of the type that `COMPONENTS OF type_` names as
    /// seen from `module`, with what `COMPONENTS OF` in them takes in, and
    /// the module they are written in, and how many members they are, with
    /// those in their types.
    fn root_of(&self, type_: &Type, module: usize, taking: &mut Taking) -> CompileResult<Root> {
        // The root members: before the first extension marker, and after
        // the second (X.680 25.5, 27.2: "Only the RootComponentTypeList of
        // the Type ... is included").
        let root = |items: &[MemberItem]| -> Vec<MemberItem> {
            let mut markers = 0;

            items
                .iter()
                .filter(|item| {
                    if matches!(item, MemberItem::ExtensionMarker) {
                        markers += 1;

                        return false;
                    }

                    markers != 1
                })
                .cloned()
                .collect()
        };

        // With its actual parameters, as the type is given them.
        if type_.common.actual_parameters.is_some() {
            if taking.depth >= crate::grammar::DEPTH {
                return Err(format!(
                    "Type '{}' in module '{}' is taken in by COMPONENTS OF with actual \
                     parameters more than {} levels deep.",
                    type_.type_name(),
                    self.modules[module].name,
                    crate::grammar::DEPTH
                ));
            }

            let mut given = type_.clone();

            // A type given as an actual parameter is looked up where it is
            // given, and not in the module of the parameterized type, where
            // what is taken in is written.
            if let Ok((parameterized, _)) = self.lookup_type(&type_.type_name(), module)
                && parameterized != module
            {
                let name = self.modules[module].name.clone();

                for parameter in given.common.actual_parameters.iter_mut().flatten() {
                    if let Value::Type(parameter) = parameter {
                        of_module_named(parameter, &name);
                    }
                }
            }

            // As deep as types are given actual parameters in one another.
            self.parameterization_step_1_type(
                &mut given,
                &type_.type_name(),
                module,
                taking.depth + 1,
            )?;

            let m = match &given.common.module_name {
                Some(name) => self.module_index(name).unwrap_or(module),
                None => module,
            };
            let items = root(members_ref(&given).map(Vec::as_slice).unwrap_or_default());
            let kind = kind_taken_in(&given);

            let in_member = std::mem::take(&mut taking.in_member);
            let dummies = std::mem::take(&mut taking.dummies);
            let into = std::mem::replace(&mut taking.into, into_of(&given));

            taking.depth += 1;
            let taken = self.take_in_items(&items, m, taking);
            taking.depth -= 1;
            taking.in_member = in_member;
            taking.dummies = dummies;
            taking.into = into;

            let mut taken = taken?;

            self.tag_root_as_in_its_list(
                members_ref(&given).map(Vec::as_slice).unwrap_or_default(),
                &mut taken,
                m,
            );

            let size = members_in(&taken);

            return Ok((Rc::new(taken), m, size, kind));
        }

        // A type written in place, as a dummy parameter is once given one,
        // is taken in as it is, of what it is.
        if !matches!(type_.body, Body::Referenced(_)) {
            let items = root(members_ref(type_).map(Vec::as_slice).unwrap_or_default());
            let kind = kind_taken_in(type_);
            let into = std::mem::replace(&mut taking.into, into_of(type_));
            let in_member = std::mem::take(&mut taking.in_member);
            let taken = self.take_in_items(&items, module, taking);

            taking.into = into;
            taking.in_member = in_member;

            let mut taken = taken?;

            self.tag_root_as_in_its_list(
                members_ref(type_).map(Vec::as_slice).unwrap_or_default(),
                &mut taken,
                module,
            );

            let size = members_in(&taken);

            return Ok((Rc::new(taken), module, size, kind));
        }

        // The module it names, as a member taken in from another module
        // has it.
        let module = match &type_.common.module_name {
            Some(name) => self.module_index(name).unwrap_or(module),
            None => module,
        };
        let (m, t) = self.lookup_type(&type_.type_name(), module)?;

        if let Some(found) = taking.taken.get(&(m, t)) {
            return Ok(found.clone());
        }

        if !taking.taking.insert((m, t)) {
            return Err(format!(
                "Type '{}' in module '{}' takes COMPONENTS OF itself, in a type in it.",
                self.modules[m].types[t].name, self.modules[m].name
            ));
        }

        // A type that is another, by reference, with a tag or constraints of
        // its own, which are ignored, is the sequence type it refers to
        // (X.680 25.5), as given actual parameters if it is.
        let (found, found_module) = self.referred_sequence(m, t)?;
        // What it takes in is counted as that type's.
        let in_member = std::mem::take(&mut taking.in_member);
        let dummies = std::mem::take(&mut taking.dummies);
        let into = std::mem::replace(&mut taking.into, into_of(&found));
        let taken = match found.common.actual_parameters.is_some() {
            true => self
                .root_of(&found, found_module, taking)
                .map(|(taken, at, _, kind)| (taken.as_ref().clone(), at, kind)),
            false => {
                let items = root(members_ref(&found).map(Vec::as_slice).unwrap_or_default());

                self.take_in_items(&items, found_module, taking)
                    .map(|mut taken| {
                        self.tag_root_as_in_its_list(
                            members_ref(&found).map(Vec::as_slice).unwrap_or_default(),
                            &mut taken,
                            found_module,
                        );

                        (taken, found_module, kind_taken_in(&found))
                    })
            }
        };

        taking.in_member = in_member;
        taking.dummies = dummies;
        taking.into = into;
        taking.taking.remove(&(m, t));

        let (taken, written_in, kind) = taken?;
        let taken = Rc::new(taken);
        let size = members_in(&taken);

        // What is taken in of each type is held once, as long as the types
        // are taken in, and is counted as what is copied is.
        let held = self.taken_in.get().saturating_add(size);

        self.taken_in.set(held);

        if held > self.copy_limit {
            return Err(self.taken_in_limit(type_, module));
        }

        let found = (taken, written_in, size, kind);

        taking.taken.insert((m, t), found.clone());

        Ok(found)
    }

    /// The type that the type `t` of module `m` is, once its references are
    /// followed, with the module it is written in: one with members, or one
    /// given actual parameters, which is not followed further here.
    fn referred_sequence(&self, m: usize, t: usize) -> CompileResult<(Type, usize)> {
        let mut seen = HashSet::new();
        let (mut found, mut module) = (self.modules[m].types[t].type_.clone(), m);

        loop {
            let Body::Referenced(name) = &found.body else {
                return Ok((found, module));
            };

            if found.common.actual_parameters.is_some() || name.contains('&') {
                return Ok((found, module));
            }

            let in_module = match &found.common.module_name {
                Some(named) => self.module_index(named).unwrap_or(module),
                None => module,
            };
            let (next_module, next) = self.lookup_type(name, in_module)?;

            if !seen.insert((next_module, next)) {
                return Err(format!(
                    "Type '{}' in module '{}' is defined by itself.",
                    self.modules[next_module].types[next].name, self.modules[next_module].name
                ));
            }

            found = self.modules[next_module].types[next].type_.clone();
            module = next_module;
        }
    }

    /// Takes in what each `COMPONENTS OF` of the types of a module takes
    /// in, and of the types of the fields of its classes, at any depth,
    /// as `COMPONENTS OF` is never in what is compiled.
    fn pre_process_components_of(&mut self, module: usize) -> CompileResult<()> {
        // What is taken in of a type is as it is now, which may be before
        // or after its own module is worked on.
        let mut taking = Taking::default();

        for index in 0..self.modules[module].types.len() {
            let mut type_ = self.modules[module].types[index].type_.clone();

            taking.dummies = type_
                .common
                .parameters
                .iter()
                .flatten()
                .map(|parameter| parameter.name.clone())
                .collect();

            if has_components_of_in(&type_) {
                let assignment = &self.modules[module].types[index];

                self.take_in_type(&mut type_, module, &mut taking)
                    .map_err(|error| self.in_type(error, &assignment.name, assignment.location))?;
                self.modules[module].types[index].type_ = type_;
            }
        }

        taking.dummies.clear();

        for class in 0..self.modules[module].object_classes.len() {
            for field in 0..self.modules[module].object_classes[class].fields.len() {
                let mut type_ = self.modules[module].object_classes[class].fields[field]
                    .type_
                    .clone();

                if has_components_of_in(&type_) {
                    self.take_in_type(&mut type_, module, &mut taking)?;
                    self.modules[module].object_classes[class].fields[field].type_ = type_;
                }
            }
        }

        Ok(())
    }
}

/// Whether a constraint of `type_`, or of a type in it, names `name`, as
/// a value: of a dummy value that no constraint names, the value given is
/// not held a second time for constraints.
fn names_in_constraints(type_: &Type, name: &str) -> bool {
    let named = Json::String(name.to_string());
    let names = |constraints: &[Constraint]| {
        fn has(tree: &Json, named: &Json) -> bool {
            match tree {
                Json::Object(map) => {
                    (map.get("kind").and_then(Json::as_str) == Some("Identifier")
                        && map.get("name") == Some(named))
                        || map.values().any(|value| has(value, named))
                }
                Json::Array(items) => items.iter().any(|item| has(item, named)),
                _ => false,
            }
        }

        constraints
            .iter()
            .any(|constraint| has(&constraint.to_tree(), &named))
    };

    if names(type_.common.constraints.as_deref().unwrap_or_default()) {
        return true;
    }

    match &type_.body {
        Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => {
            items.iter().any(|item| match item {
                MemberItem::Member(member) => names_in_constraints(&member.type_, name),
                MemberItem::Group(group) => group.iter().any(|inner| match inner {
                    MemberItem::Member(member) => names_in_constraints(&member.type_, name),
                    _ => false,
                }),
                _ => false,
            })
        }
        Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
            names_in_constraints(element, name)
        }
        _ => false,
    }
}

/// Whether `type_`, or a type in it, is the dummy parameter `dummy` with a
/// tag, written or given by automatic tagging.
fn has_tagged_dummy(type_: &Type, dummy: &str) -> bool {
    if type_.common.tag.is_some()
        && type_.common.actual_parameters.is_none()
        && type_.type_name() == dummy
    {
        return true;
    }

    match &type_.body {
        Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => {
            items.iter().any(|item| match item {
                MemberItem::Member(member) => has_tagged_dummy(&member.type_, dummy),
                MemberItem::Group(group) => group.iter().any(|inner| match inner {
                    MemberItem::Member(member) => has_tagged_dummy(&member.type_, dummy),
                    _ => false,
                }),
                _ => false,
            })
        }
        Body::SequenceOf(element, _) | Body::SetOf(element, _) => has_tagged_dummy(element, dummy),
        _ => false,
    }
}

/// Gives the type of each `COMPONENTS OF` in `type_`, at any depth, the
/// module `name` as `of_module_named()` does, as that of a dummy parameter
/// is the type given for it where the type is given its actual parameters.
fn qualify_components_of(type_: &mut Type, name: &str) {
    match &mut type_.body {
        Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => {
            for item in items.iter_mut() {
                match item {
                    MemberItem::ComponentsOf(taken) => of_module_named(taken, name),
                    MemberItem::Member(member) => qualify_components_of(&mut member.type_, name),
                    MemberItem::Group(group) => {
                        for inner in group.iter_mut() {
                            if let MemberItem::Member(member) = inner {
                                qualify_components_of(&mut member.type_, name);
                            }
                        }
                    }
                    MemberItem::ExtensionMarker => {}
                }
            }
        }
        Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
            qualify_components_of(element, name)
        }
        _ => {}
    }
}

/// Gives each reference to a type in `type_`, and the type itself, that
/// names no module, the module `name`, as a type given as an actual
/// parameter is looked up where it is given; and so each other type in
/// it with a name in it, a value in its constraints or a type given
/// actual parameters, of which the names are looked up there too.
fn of_module_named(type_: &mut Type, name: &str) {
    let names = match &type_.body {
        Body::Referenced(referenced) => {
            !is_builtin_type_name(referenced) && !referenced.contains('&')
        }
        _ => {
            let tree = type_.to_tree().to_string();

            tree.contains("\"ReferencedType\"") || tree.contains("\"Identifier\"")
        }
    };

    if names && type_.common.module_name.is_none() {
        type_.common.module_name = Some(name.to_string());
    }

    match &mut type_.body {
        Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => {
            for item in items.iter_mut() {
                match item {
                    MemberItem::Member(member) => of_module_named(&mut member.type_, name),
                    MemberItem::Group(group) => {
                        for inner in group.iter_mut() {
                            if let MemberItem::Member(member) = inner {
                                of_module_named(&mut member.type_, name);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Body::SequenceOf(element, _) | Body::SetOf(element, _) => of_module_named(element, name),
        _ => {}
    }
}

/// How many bytes the members `items` take once copied, with what the
/// compiler makes of them (`crate::weight`), which `TAKEN_IN_BYTES` counts.
fn members_in(items: &[MemberItem]) -> usize {
    crate::weight::of_items(items)
}

/// What a type that `COMPONENTS OF` takes in is, as a message tells it, or
/// `None` if it is not followed here, as the field of a class.
fn kind_taken_in(type_: &Type) -> Option<String> {
    let article = |name: &str| match name.starts_with(['A', 'E', 'I', 'O', 'U']) {
        true => format!("an {name}"),
        false => format!("a {name}"),
    };

    Some(match &type_.body {
        Body::Sequence(_) => "a SEQUENCE".to_string(),
        Body::Set(_) => "a SET".to_string(),
        Body::Choice(_) => "a CHOICE".to_string(),
        Body::SequenceOf(..) => "a SEQUENCE OF".to_string(),
        Body::SetOf(..) => "a SET OF".to_string(),
        Body::Integer(_) => "an INTEGER".to_string(),
        Body::BitString(_) => "a BIT STRING".to_string(),
        Body::Enumerated(_) => "an ENUMERATED".to_string(),
        Body::Builtin(name) => article(name),
        Body::Referenced(_) | Body::AnyDefinedBy(..) => return None,
    })
}

/// `COMPONENTS OF` of `type_` in the module `module`, as a message tells
/// it: `COMPONENTS OF 'T' in module 'M'`, or of a dummy parameter given a
/// type, `COMPONENTS OF 'T' in module 'M' (given 'W')`, or `(given a
/// CHOICE)` of one written in place, which has no name.
fn components_of_named(type_: &Type, module: &str) -> String {
    let given = match &type_.body {
        Body::Referenced(name) => format!("'{name}'"),
        _ => kind_taken_in(type_).unwrap_or_else(|| format!("'{}'", type_.type_name())),
    };

    match type_.numbering.given_for() {
        Some(dummy) => format!("COMPONENTS OF '{dummy}' in module '{module}' (given {given})"),
        None => format!("COMPONENTS OF {given} in module '{module}'"),
    }
}

/// What the members of a type are of, as `Taking::into` has it.
fn into_of(type_: &Type) -> &'static str {
    match &type_.body {
        Body::Set(_) => "SET",
        Body::Sequence(_) => "SEQUENCE",
        _ => "CHOICE",
    }
}

/// A member, or the members of a group, as `COMPONENTS OF` takes it in:
/// marked so, with the tags it has in the type it is taken from, those
/// that automatic tagging gave it there too (X.680 25.10 NOTE 2, NOTE 3),
/// which automatic tagging of the list it is taken into replaces (25.8).
fn as_taken_in(item: &mut MemberItem) {
    match item {
        MemberItem::Member(member) => member.source.taken_in = true,
        MemberItem::Group(group) => group.iter_mut().for_each(as_taken_in),
        _ => {}
    }
}

/// Whether automatic tagging is selected for a list of the members
/// `flat`, in a module of AUTOMATIC TAGS: if no member written in it has a
/// tag (X.680 25.3), as one taken in by COMPONENTS OF does not keep it from
/// it (25.4 NOTE), nor does one automatic tagging gave.
fn selects_automatic_tagging<M: std::ops::Deref<Target = Member>>(flat: &[M]) -> bool {
    !flat
        .iter()
        .any(|m| m.type_.common.tag.is_some() && !m.source.taken_in && !m.source.automatic)
}

/// The names of a member, or of the members of a group.
fn member_names_at_top(item: &MemberItem) -> Vec<String> {
    match item {
        MemberItem::Member(member) => vec![member.name.clone()],
        MemberItem::Group(group) => group.iter().flat_map(member_names_at_top).collect(),
        _ => Vec::new(),
    }
}

/// Whether an item of members is `COMPONENTS OF`, or has one in its
/// type, or in a member of it.
fn has_components_of(item: &MemberItem) -> bool {
    match item {
        MemberItem::ComponentsOf(_) => true,
        MemberItem::Member(member) => has_components_of_in(&member.type_),
        MemberItem::Group(group) => group.iter().any(has_components_of),
        MemberItem::ExtensionMarker => false,
    }
}

/// Whether a type has `COMPONENTS OF` in it, at any depth.
pub(crate) fn has_components_of_in(type_: &Type) -> bool {
    match &type_.body {
        Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => {
            items.iter().any(has_components_of)
        }
        Body::SequenceOf(element, _) | Body::SetOf(element, _) => has_components_of_in(element),
        _ => false,
    }
}

// ----------------------------------------------------------------------
// EXTENSIBILITY IMPLIED

/// Puts an extension marker in `type_`, and in each type in it, where X.680
/// permits one and there is none, at the last place it may be: at the end
/// of the members of a SEQUENCE, a SET or a CHOICE (25.1, 27.1, 29.1), and
/// of the items of an ENUMERATED (20.1), as `EXTENSIBILITY IMPLIED` is
/// "equivalent to the textual insertion of an extension marker ("...") in
/// the definition of each type in the module for which it is permitted"
/// (13.4); in the types of the members, the element of a SEQUENCE OF or a
/// SET OF, and the types given as actual parameters, which are written in
/// the module too. Not in constraints: "EXTENSIBILITY IMPLIED affects only
/// types" (13.4 NOTE).
fn make_extensible(type_: &mut Type) {
    for parameter in type_.common.actual_parameters.iter_mut().flatten() {
        if let Value::Type(given) = parameter {
            make_extensible(given);
        }
    }

    match &mut type_.body {
        Body::Sequence(members) | Body::Set(members) | Body::Choice(members) => {
            for member in members.iter_mut() {
                match member {
                    MemberItem::ExtensionMarker | MemberItem::ComponentsOf(_) => {}
                    MemberItem::Group(group) => {
                        for item in group.iter_mut() {
                            if let MemberItem::Member(member) = item {
                                make_extensible(&mut member.type_);
                            }
                        }
                    }
                    MemberItem::Member(member) => make_extensible(&mut member.type_),
                }
            }

            if !members
                .iter()
                .any(|m| matches!(m, MemberItem::ExtensionMarker))
            {
                members.push(MemberItem::ExtensionMarker);
            }
        }
        Body::Enumerated(items) => {
            if !items
                .iter()
                .any(|item| matches!(item, EnumItem::ExtensionMarker))
            {
                items.push(EnumItem::ExtensionMarker);
            }
        }
        Body::SequenceOf(element, _) | Body::SetOf(element, _) => make_extensible(element),
        _ => {}
    }
}

impl Compiler {
    /// Of a module of `EXTENSIBILITY IMPLIED`, puts the extension markers
    /// it implies in its types and in those of the fields of its classes,
    /// before anything is taken in from it, as they are of the module the
    /// types are written in (13.4), whatever module takes them in.
    fn pre_process_extensibility_implied(&mut self, module: usize) {
        if !self.modules[module].extensibility_implied {
            return;
        }

        for assignment in self.modules[module].types.iter_mut() {
            make_extensible(&mut assignment.type_);
        }

        for class in self.modules[module].object_classes.iter_mut() {
            for field in class.fields.iter_mut() {
                make_extensible(&mut field.type_);
            }
        }
    }
}

// ----------------------------------------------------------------------
// Tags

impl Compiler {
    fn pre_process_tags(&mut self, module: usize) -> CompileResult<()> {
        let module_tags = self.modules[module]
            .tags
            .clone()
            .unwrap_or_else(|| "EXPLICIT".to_string());

        for index in 0..self.modules[module].types.len() {
            let parameters: Vec<String> = self.modules[module].types[index]
                .type_
                .common
                .parameters
                .iter()
                .flatten()
                .map(|p| p.name.clone())
                .collect();
            let assignment = &self.modules[module].types[index];
            let mut type_ = assignment.type_.clone();
            self.pre_process_tags_type(&mut type_, &module_tags, module, &parameters)
                .map_err(|error| self.in_type(error, &assignment.name, assignment.location))?;
            self.modules[module].types[index].type_ = type_;
        }

        Ok(())
    }

    fn pre_process_tags_type(
        &self,
        type_: &mut Type,
        module_tags: &str,
        module: usize,
        parameters: &[String],
    ) -> CompileResult<()> {
        let type_name = type_.type_name();

        // A tag of an untagged CHOICE or open type is explicit (X.680 31.2.7
        // c), which is worked out with the type as it is but its tag.
        let untagged = type_.common.tag.is_some() && {
            let mut inner = type_.clone();

            inner.common.tag = None;

            self.is_untagged_choice_or_open_type(&inner, module)
        };

        if let Some(tag) = type_.common.tag.as_mut() {
            if let Value::Identifier(name) = &tag.number {
                // A value by reference.
                let (value, _) = self.lookup_value(name, module)?;

                match value {
                    Value::Number(number) if !number.to_string().contains(['.', 'e', 'E']) => {
                        tag.number = Value::Number(number);
                    }
                    _ => {
                        return Err(format!(
                            "Tag number '{}' in module '{}' is not an integer.",
                            name, self.modules[module].name
                        ));
                    }
                }
            }

            // The runtimes read the number of a tag in 64 bits.
            if let Value::Number(number) = &tag.number
                && number.as_u64().is_none()
            {
                return Err(format!(
                    "Tag number {} in module '{}' is not from 0 to {}.",
                    number,
                    self.modules[module].name,
                    u64::MAX
                ));
            }

            if untagged && tag.mode.as_deref() == Some("IMPLICIT") {
                return Err(format!(
                    "IMPLICIT can not be used on a CHOICE, an open type or an ANY \
                     with no tag of its own, in module '{}'.",
                    self.modules[module].name
                ));
            }

            if tag.mode.is_none() {
                tag.mode = Some(if untagged || parameters.contains(&type_name) {
                    "EXPLICIT".to_string()
                } else if module_tags == "IMPLICIT" || module_tags == "EXPLICIT" {
                    module_tags.to_string()
                } else {
                    "IMPLICIT".to_string()
                });
            }
        }

        // SEQUENCE, SET and CHOICE.
        if let Some(members) = members_of(type_) {
            self.pre_process_tags_members(members, module_tags, module, parameters)?;
        }

        // SEQUENCE OF and SET OF.
        match &mut type_.body {
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
                self.pre_process_tags_type(element, module_tags, module, parameters)?;
            }
            _ => {}
        }

        // A type given as an actual parameter, written in this module, is
        // tagged as this module tags, automatically too (X.680 25.3), where
        // it is written: so it is wherever the parameterized type puts it.
        for parameter in type_.common.actual_parameters.iter_mut().flatten() {
            if let Value::Type(given) = parameter {
                self.pre_process_tags_type(given, module_tags, module, parameters)?;
            }
        }

        Ok(())
    }

    /// Whether a tag written on a type is explicit or implicit, in a
    /// module of the tagging `module_tags` (X.680 31.2.7).
    fn tag_mode(&self, type_: &Type, tag: &Tag, module_tags: &str, module: usize) -> String {
        if let Some(mode) = &tag.mode {
            return mode.clone();
        }

        let mut inner = type_.clone();

        inner.common.tag = None;

        match module_tags {
            "IMPLICIT" | "AUTOMATIC" if !self.is_untagged_choice_or_open_type(&inner, module) => {
                "IMPLICIT".to_string()
            }
            _ => "EXPLICIT".to_string(),
        }
    }

    /// The tagging by which the tags of a member are worked out, in a list
    /// of a module of the tagging `module_tags`: a member taken in from
    /// another module is tagged as that module tags (31.2.7), but for the
    /// tag automatic tagging gives it in the list.
    fn own_tags(&self, member: &Member, module_tags: &str) -> String {
        match member.source.module {
            Some(own) => self.modules[own]
                .tags
                .clone()
                .unwrap_or_else(|| "EXPLICIT".to_string()),
            None => module_tags.to_string(),
        }
    }

    /// Gives `member`, of a list of a module of the tagging `module_tags`
    /// for which automatic tagging is selected, the automatic tag `n`
    /// (X.680 25.10): implicit, but of a choice type, an open type or a
    /// dummy type (25.10 NOTE 1, 31.2.7 c); of one taken in with a tag of
    /// its own, which the automatic tag replaces, as that tag is.
    fn give_automatic_tag(
        &self,
        member: &mut Member,
        n: i64,
        module_tags: &str,
        module: usize,
        parameters: &[String],
    ) {
        let module = member.source.module.unwrap_or(module);
        let own_tags = self.own_tags(member, module_tags);
        let mode = match member.type_.common.tag.as_ref() {
            Some(written) if member.source.taken_in && !member.source.automatic => {
                Some(self.tag_mode(&member.type_, written, &own_tags, module))
            }
            _ => {
                let mut inner = member.type_.clone();

                inner.common.tag = None;

                // Of a member taken in, the type is the one given for a
                // dummy, and no DummyReference, in the list it is taken in.
                let dummy = !member.source.taken_in
                    && (member.source.dummy_typed
                        || parameters.contains(&member.type_.type_name()));
                let explicit = dummy || self.is_untagged_choice_or_open_type(&inner, module);

                Some(if explicit { "EXPLICIT" } else { "IMPLICIT" }.to_string())
            }
        };

        member.type_.common.tag = Some(Tag {
            number: Value::int(n),
            tag_class: None,
            mode,
        });
        member.source.automatic = true;
    }

    /// Gives the root members `root` that `COMPONENTS OF` takes in of the
    /// list `list`, written in module `m`, the automatic tags that list
    /// gives them, if automatic tagging is selected for it (X.680 25.3),
    /// whatever was done of it before: "Once 25.8 is satisfied, the tags of
    /// the components are completely determined" (25.10 NOTE 2), and the
    /// tags of what is taken in "need not be the same" as in the type it
    /// is taken from only "if W has been defined in an automatic tagging
    /// environment", W being the type that takes them in (25.10 NOTE 3),
    /// which tags them again then (25.8). The root members are numbered
    /// first, as the first addition is "one greater than the largest
    /// ClassNumber in the RootComponentTypeList" (25.10 d).
    fn tag_root_as_in_its_list(&self, list: &[MemberItem], root: &mut [MemberItem], m: usize) {
        let module_tags = self.modules[m]
            .tags
            .clone()
            .unwrap_or_else(|| "EXPLICIT".to_string());
        let mut flat: Vec<&Member> = Vec::new();

        for item in list {
            match item {
                MemberItem::Member(member) => flat.push(member),
                MemberItem::Group(group) => {
                    flat.extend(group.iter().filter_map(|inner| match inner {
                        MemberItem::Member(member) => Some(member),
                        _ => None,
                    }))
                }
                _ => {}
            }
        }

        if module_tags != "AUTOMATIC" || !selects_automatic_tagging(&flat) {
            return;
        }

        let mut n = 0;

        for item in root.iter_mut() {
            if let MemberItem::Member(member) = item {
                self.give_automatic_tag(member, n, &module_tags, m, &[]);
                n += 1;
            }
        }
    }

    fn pre_process_tags_members(
        &self,
        members: &mut [MemberItem],
        module_tags: &str,
        module: usize,
        parameters: &[String],
    ) -> CompileResult<()> {
        // Of members with `COMPONENTS OF` a dummy parameter, which takes
        // in members only once the type is given its actual parameters,
        // the tags are worked out then. Automatic tags are given after what
        // is taken in is (X.680 25.4), the tags of which are given already
        // then, and can not be told from those written.
        // What is written of a dummy type is marked so, as its tag is
        // explicit (X.680 31.2.7 c), which is told once the type is given
        // its actual parameters, of which the names are no longer there.
        if members.iter().any(|item| {
            matches!(item, MemberItem::ComponentsOf(taken)
                if taken.common.actual_parameters.is_none()
                    && parameters.contains(&taken.type_name()))
        }) {
            for item in members.iter_mut() {
                if let MemberItem::Member(member) = item
                    && parameters.contains(&member.type_.type_name())
                {
                    member.source.dummy_typed = true;
                }
            }

            return Ok(());
        }

        // Groups are flattened, one level. The root members come first,
        // those after the second extension marker too, and then the
        // additions, as automatic tagging numbers them: "tag value zero for
        // the first ComponentType in the RootComponentTypeList, one for the
        // second, and so on", and the first addition "one greater than the
        // largest ClassNumber in the RootComponentTypeList" (X.680 25.10 c,
        // d).
        let mut flat: Vec<&mut Member> = Vec::new();
        let mut additions: Vec<&mut Member> = Vec::new();
        let mut markers = 0;

        for item in members.iter_mut() {
            let into = match markers {
                1 => &mut additions,
                _ => &mut flat,
            };

            match item {
                MemberItem::Member(member) => into.push(member),
                MemberItem::Group(group) => {
                    for inner in group.iter_mut() {
                        if let MemberItem::Member(member) = inner {
                            into.push(member);
                        }
                    }
                }
                MemberItem::ExtensionMarker => markers += 1,
                MemberItem::ComponentsOf(_) => {}
            }
        }

        flat.extend(additions);

        // Automatic tagging is selected if no member written in the list
        // has a tag (X.680 25.3): one taken in by COMPONENTS OF does not
        // keep it from it (25.4 NOTE), nor does one automatic tagging gave.
        let mut number: Option<i64> = None;

        if module_tags == "AUTOMATIC" && selects_automatic_tagging(&flat) {
            number = Some(0);
        }

        for member in flat {
            let module = member.source.module.unwrap_or(module);
            let own_tags = self.own_tags(member, module_tags);

            if let Some(n) = number {
                self.give_automatic_tag(member, n, module_tags, module, parameters);
                number = Some(n + 1);
            } else if member.source.dummy_typed
                && let Some(tag) = member.type_.common.tag.as_mut()
                && tag.mode.is_none()
            {
                tag.mode = Some("EXPLICIT".to_string());
            }

            self.pre_process_tags_type(&mut member.type_, &own_tags, module, parameters)?;
        }

        Ok(())
    }
}

// ----------------------------------------------------------------------
// Default values

/// A default value of a `BIT STRING` as the bits it is, a `BinaryString`
/// of them, the first bit first. A bstring is the bits as they are written
/// and an hstring four bits for each digit, the most significant first
/// (X.680 22.16, 22.17), and the bits named in braces are ones at their
/// numbers and zeros before them (22.15). Of a type with a NamedBitList,
/// the trailing zero bits are no part of the value, which is as long as
/// to its last one (22.18, 22.7): `'1100'B` of one is the two bits `11`.
fn bit_string_default(default: &Value, named_bits: &[NamedNumber]) -> Option<Value> {
    let mut bits = match default {
        Value::List(names) => {
            let mut numbers = Vec::with_capacity(names.len());

            for name in names {
                let Value::Identifier(name) = name else {
                    return None;
                };
                let bit = named_bits.iter().find(|n| &n.name == name)?;
                let Value::Number(bit) = &bit.number else {
                    return None;
                };
                // A bit beyond what is held is not read.
                let bit: u32 = bit.as_u64()?.try_into().ok()?;

                if bit >= 1 << 20 {
                    return None;
                }

                numbers.push(bit as usize);
            }

            let mut bits = vec![b'0'; numbers.iter().max().map_or(0, |last| last + 1)];

            for number in numbers {
                bits[number] = b'1';
            }

            String::from_utf8(bits).ok()?
        }
        Value::HexString(digits) => {
            let mut bits = String::with_capacity(4 * digits.len());

            for digit in digits.chars() {
                bits.push_str(&format!("{:04b}", digit.to_digit(16)?));
            }

            bits
        }
        Value::BinaryString(bits) => bits.clone(),
        _ => return None,
    };

    if !named_bits.is_empty() {
        let kept = bits.trim_end_matches('0').len();

        bits.truncate(kept);
    }

    Some(Value::BinaryString(bits))
}

fn octet_string_default(default: &Value) -> Option<Value> {
    let bytes: Vec<u8> = match default {
        Value::BinaryString(bits) => {
            let mut bits = bits.clone();

            while bits.len() % 8 != 0 {
                bits.push('0');
            }

            bits.as_bytes()
                .chunks(8)
                .map(|chunk| u8::from_str_radix(std::str::from_utf8(chunk).unwrap(), 2).unwrap())
                .collect()
        }
        Value::HexString(digits) => {
            let mut digits = digits.clone();

            if digits.len() % 2 == 1 {
                digits.push('0');
            }

            digits
                .as_bytes()
                .chunks(2)
                .map(|chunk| u8::from_str_radix(std::str::from_utf8(chunk).unwrap(), 16).unwrap())
                .collect()
        }
        _ => return None,
    };

    Some(Value::HexString(
        bytes.iter().map(|b| format!("{b:02x}")).collect(),
    ))
}

impl Compiler {
    fn pre_process_defaults_type(&self, type_: &mut Type, module: usize, dummies: &[String]) {
        let is_sequence_or_set = matches!(type_.body, Body::Sequence(_) | Body::Set(_));

        if is_sequence_or_set {
            if let Some(members) = members_of(type_) {
                for item in members.iter_mut() {
                    if let MemberItem::Member(member) = item {
                        let module = member.source.module.unwrap_or(module);

                        self.pre_process_default(member, module, dummies);
                    }
                }
            }
        }

        if let Some(members) = members_of(type_) {
            for item in members.iter_mut() {
                match item {
                    MemberItem::Member(member) => {
                        let module = member.source.module.unwrap_or(module);

                        self.pre_process_defaults_type(&mut member.type_, module, dummies)
                    }
                    MemberItem::Group(group) => {
                        for inner in group.iter_mut() {
                            if let MemberItem::Member(member) = inner {
                                let module = member.source.module.unwrap_or(module);

                                self.pre_process_defaults_type(&mut member.type_, module, dummies);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        match &mut type_.body {
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
                self.pre_process_defaults_type(element, module, dummies)
            }
            _ => {}
        }
    }

    fn pre_process_default(&self, member: &mut Member, module: usize, dummies: &[String]) {
        let Some(default) = member.default.clone() else {
            return;
        };

        // A dummy parameter, as the type or the default, is what it is
        // given, which a type or a value of the module of the same name is
        // not: the default is as written until it is given.
        let is_dummy =
            |value: &Value| matches!(value, Value::Identifier(name) if dummies.contains(name));

        if is_dummy(&default)
            || matches!(&member.type_.body, Body::Referenced(name) if dummies.contains(name))
        {
            return;
        }

        let resolved = self.resolve_type_descriptor(&member.type_, module);

        // A default given as a named number, or as a reference to a
        // number, a boolean or a string, is what that is.
        if let Value::Identifier(name) = &default {
            if !matches!(resolved.body, Body::Enumerated(_)) {
                let mut replaced = default.clone();

                if let Body::Integer(Some(numbers)) = &resolved.body {
                    if let Some(number) = numbers.iter().find(|n| &n.name == name) {
                        replaced = number.number.clone();
                    }
                }

                let found = if let Value::Identifier(reference) = &replaced {
                    self.lookup_value(reference, module)
                        .ok()
                        .map(|(value, _)| value)
                } else {
                    Some(replaced)
                };

                if let Some(value) = found {
                    if matches!(value, Value::Bool(_) | Value::Number(_) | Value::Str(_)) {
                        member.default = Some(value);
                    }
                }
            }
        }

        let default = member.default.clone().unwrap();

        match &resolved.body {
            Body::BitString(named_bits) => {
                if let Some(bits) =
                    bit_string_default(&default, named_bits.as_deref().unwrap_or(&[]))
                {
                    member.default = Some(bits);
                }
            }
            Body::Builtin(name) if name == "OCTET STRING" => {
                if let Some(value) = octet_string_default(&default) {
                    member.default = Some(value);
                }
            }
            _ => {}
        }

        member.raw_default = None;
    }

    fn pre_process_defaults(&mut self, module: usize) {
        for index in 0..self.modules[module].types.len() {
            let mut type_ = self.modules[module].types[index].type_.clone();
            let dummies: Vec<String> = type_
                .common
                .parameters
                .iter()
                .flatten()
                .map(|parameter| parameter.name.clone())
                .collect();

            self.pre_process_defaults_type(&mut type_, module, &dummies);
            self.modules[module].types[index].type_ = type_;
        }
    }
}

// ----------------------------------------------------------------------
// Parameterization

/// `type_descriptor.update(actual)`: what the actual type has replaces
/// what the type has.
/// Whether a type, or a type in it, is given actual parameters.
pub(crate) fn has_actual_parameters(type_: &Type) -> bool {
    if type_.common.actual_parameters.is_some() {
        return true;
    }

    match &type_.body {
        Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => {
            items.iter().any(|item| match item {
                MemberItem::Member(member) => has_actual_parameters(&member.type_),
                MemberItem::ComponentsOf(type_) => type_.common.actual_parameters.is_some(),
                MemberItem::Group(group) => group.iter().any(|item| {
                    matches!(item, MemberItem::Member(member) if has_actual_parameters(&member.type_))
                }),
                _ => false,
            })
        }
        Body::SequenceOf(element, _) | Body::SetOf(element, _) => has_actual_parameters(element),
        _ => false,
    }
}

fn update(type_: &mut Type, actual: &Type) {
    type_.body = actual.body.clone();
    let from = &actual.common;
    let to = &mut type_.common;

    if from.tag.is_some() {
        to.tag = from.tag.clone();
    }
    if from.size.is_some() {
        to.size = from.size.clone();
    }
    if from.restricted_to.is_some() {
        to.restricted_to = from.restricted_to.clone();
    }
    if from.permitted_alphabet.is_some() {
        to.permitted_alphabet = from.permitted_alphabet.clone();
    }
    if from.with_components.is_some() {
        to.with_components = from.with_components.clone();
    }
    if from.with_component.is_some() {
        to.with_component = from.with_component.clone();
    }
    if from.single_values.is_some() {
        to.single_values = from.single_values.clone();
    }
    if from.real_values.is_some() {
        to.real_values = from.real_values.clone();
    }
    if from.table.is_some() {
        to.table = from.table.clone();
    }
    if from.parameters.is_some() {
        to.parameters = from.parameters.clone();
    }
    if from.actual_parameters.is_some() {
        to.actual_parameters = from.actual_parameters.clone();
    }
    if from.module_name.is_some() {
        to.module_name = from.module_name.clone();
    }

    // The constraints of what takes the place of the type, and then those
    // of the type itself, applied one after the other.
    if let Some(constraints) = &from.constraints {
        let mut all = constraints.clone();

        all.extend(to.constraints.take().unwrap_or_default());
        to.constraints = Some(all);
    }

    // So are the JER encoding instructions, of which those of what takes
    // the place of the type are those a reference would have of it, with
    // no NAME (X.697 9.9, 13.1.2).
    if !from.jer_assigned().is_empty() {
        let mut all: Vec<_> = from
            .jer_assigned()
            .iter()
            .filter(|instruction| instruction.category != crate::ast::JerCategory::Name)
            .cloned()
            .collect();
        let encoding = to.encoding_mut();

        all.append(&mut encoding.assigned);
        encoding.assigned = all;
    }
}

fn dummy_to_actual_parameter(parameter: &Value, dummy: &str, actual: &Value) -> Value {
    match parameter {
        Value::Type(type_) => {
            if type_.type_name() == dummy {
                return actual.clone();
            }
        }
        Value::ObjectSet(members) => {
            let is_dummy = |m: &Value| matches!(m, Value::Str(name) if name == dummy);

            if members.iter().any(is_dummy) {
                let mut converted = Vec::new();

                for member in members {
                    if !is_dummy(member) {
                        converted.push(member.clone());
                    } else if let Value::ObjectSet(inner) = actual {
                        converted.extend(inner.iter().cloned());
                    } else {
                        converted.push(actual.clone());
                    }
                }

                return Value::ObjectSet(converted);
            }
        }
        Value::Object(_) | Value::UnresolvedObject(_) => {}
        value => {
            if matches!(value, Value::Identifier(name) if name == dummy) {
                return actual.clone();
            }
        }
    }

    parameter.clone()
}

fn replace_in_constraint(items: &mut [Value], dummy: &str, actual: &Value) {
    let replace = |value: &Value| -> Value {
        if matches!(value, Value::Identifier(name) if name == dummy) {
            actual.clone()
        } else {
            value.clone()
        }
    };

    for item in items.iter_mut() {
        match item {
            Value::Range(lower, upper) => {
                // Excluded ends keep the way they are excluded.
                let convert = |end: &Value| match end {
                    Value::Excluded(inner) => Value::Excluded(Box::new(replace(inner))),
                    other => replace(other),
                };
                *item = Value::Range(Box::new(convert(lower)), Box::new(convert(upper)));
            }
            other => *other = replace(other),
        }
    }
}

/// Puts the actual parameters in the place of the dummy ones in a type
/// and the types in it; of a default, `defaults`, the actual values as a
/// default of a member is, where they are other than the actual parameters
/// (`Compiler::default_values()`), which `given`
/// makes what a default of the type of its member is made, as a default
/// written so is (`Compiler::pre_process_default()`).
fn dummy_to_actual_type(
    type_: &mut Type,
    dummy_parameters: &[String],
    actual_parameters: &[Value],
    in_constraints: &[Option<Value>],
    defaults: &[Option<Value>],
    given: &dyn Fn(&Type, &Value) -> Option<Value>,
    left: &std::cell::Cell<Option<usize>>,
) {
    if let Some(members) = members_of(type_) {
        // `COMPONENTS OF` a dummy parameter is of the type given for it,
        // which is taken in once the type is given its actual parameters.
        for item in members.iter_mut() {
            if let MemberItem::ComponentsOf(taken) = item {
                for (dummy, actual) in dummy_parameters.iter().zip(actual_parameters) {
                    if let (Value::Type(actual), None) = (actual, &taken.common.actual_parameters)
                        && taken.type_name() == *dummy
                    {
                        **taken = (**actual).clone();
                        taken.numbering =
                            Numbering(Some(std::sync::Arc::new(Note::GivenFor(dummy.clone()))));
                    }
                }
            }
        }

        // Of the members, and of those of extension addition groups, the
        // types and the defaults, which may be dummy values.
        let mut flat: Vec<&mut Member> = Vec::new();

        for item in members.iter_mut() {
            match item {
                MemberItem::Member(member) => flat.push(member),
                MemberItem::Group(group) => {
                    for inner in group.iter_mut() {
                        if let MemberItem::Member(member) = inner {
                            flat.push(member);
                        }
                    }
                }
                _ => {}
            }
        }

        for member in flat {
            // Of which a tag is explicit (X.680 31.2.7 c), once the type
            // is given for it.
            if member.type_.common.actual_parameters.is_none()
                && dummy_parameters
                    .iter()
                    .zip(actual_parameters)
                    .any(|(dummy, actual)| {
                        matches!(actual, Value::Type(_)) && member.type_.type_name() == *dummy
                    })
            {
                member.source.dummy_typed = true;
            }

            dummy_to_actual_type(
                &mut member.type_,
                dummy_parameters,
                actual_parameters,
                in_constraints,
                defaults,
                given,
                left,
            );

            if let Some(default) = member.default.as_mut() {
                let mut replaced = false;

                for ((dummy, made), actual) in
                    dummy_parameters.iter().zip(defaults).zip(actual_parameters)
                {
                    let actual = made.as_ref().unwrap_or(actual);

                    // A dummy value is written in lower case (X.683 8.3).
                    if dummy.starts_with(|c: char| c.is_ascii_lowercase()) {
                        replaced |= replace_in_value(default, dummy, actual, left);
                    }
                }

                if replaced && let Some(made) = given(&member.type_, default) {
                    *default = made;
                }
            }
        }
    } else if let Body::SequenceOf(element, _) | Body::SetOf(element, _) = &mut type_.body {
        dummy_to_actual_type(
            element,
            dummy_parameters,
            actual_parameters,
            in_constraints,
            defaults,
            given,
            left,
        );
    }

    for (dummy, actual) in dummy_parameters.iter().zip(actual_parameters) {
        if type_.type_name() == *dummy {
            if let Value::Type(actual_type) = actual {
                update(type_, actual_type);
            }
        }

        if let Some(parameters) = type_.common.actual_parameters.as_mut() {
            for parameter in parameters.iter_mut() {
                *parameter = dummy_to_actual_parameter(parameter, dummy, actual);
            }
        }
    }

    for ((dummy, shared), actual) in dummy_parameters
        .iter()
        .zip(in_constraints)
        .zip(actual_parameters)
    {
        // The value assignment of a value in braces, or the parameter.
        let actual = shared.as_ref().unwrap_or(actual);

        if let Some(size) = type_.common.size.as_mut() {
            replace_in_constraint(size, dummy, actual);
        }

        if let Some(restricted_to) = type_.common.restricted_to.as_mut() {
            replace_in_constraint(restricted_to, dummy, actual);
        }

        if let Some(constraints) = type_.common.constraints.as_mut() {
            for constraint in constraints.iter_mut() {
                replace_in_tree(constraint, dummy, actual);
            }
        }
    }
}

/// Puts an actual value in the place of a dummy one in a value, as a
/// default, and in what is in its braces, while as many parts of values as
/// it has are `left` to put (`WRITTEN_DEFAULTS`), and tells if it did.
fn replace_in_value(
    value: &mut Value,
    dummy: &str,
    actual: &Value,
    left: &std::cell::Cell<Option<usize>>,
) -> bool {
    match value {
        Value::Identifier(name) if name == dummy => {
            let parts = parts_of(actual);

            match left.get() {
                Some(count) if count >= parts => {
                    left.set(Some(count - parts));
                    *value = actual.clone();

                    true
                }
                _ => {
                    left.set(None);

                    false
                }
            }
        }
        Value::List(items) => items.iter_mut().fold(false, |done, item| {
            replace_in_value(item, dummy, actual, left) | done
        }),
        Value::NamedValue(_, inner) => replace_in_value(inner, dummy, actual, left),
        Value::SequenceValue(members) => members.iter_mut().fold(false, |done, (_, inner)| {
            replace_in_value(inner, dummy, actual, left) | done
        }),
        _ => false,
    }
}

/// How many parts a value has: itself, and what is in its braces, without
/// going deeper on the stack than it was read.
fn parts_of(value: &Value) -> usize {
    let mut count = 0;
    let mut stack = vec![value];

    while let Some(value) = stack.pop() {
        count += 1;

        match value {
            Value::List(items) => stack.extend(items),
            Value::NamedValue(_, inner) => stack.push(inner),
            Value::SequenceValue(members) => stack.extend(members.iter().map(|(_, inner)| inner)),
            _ => {}
        }
    }

    count
}

/// Puts the actual parameter in the place of a dummy one in a constraint
/// as it is written: a value as a value, and a type as the type of a
/// contained subtype.
fn replace_in_tree(constraint: &mut Constraint, dummy: &str, actual: &Value) {
    fn replace_value(value: &mut Value, dummy: &str, actual: &Value) {
        match value {
            Value::Identifier(name) if name == dummy => *value = actual.clone(),
            Value::Range(lower, upper) => {
                replace_value(lower, dummy, actual);
                replace_value(upper, dummy, actual);
            }
            Value::Excluded(inner) => replace_value(inner, dummy, actual),
            _ => {}
        }
    }

    fn replace_set(set: &mut ElementSet, dummy: &str, actual: &Value) {
        match set {
            ElementSet::Union(sets) | ElementSet::Intersection(sets) => {
                for inner in sets.iter_mut() {
                    replace_set(inner, dummy, actual);
                }
            }
            ElementSet::Except(inner, exclusions) => {
                replace_set(inner, dummy, actual);
                replace_set(exclusions, dummy, actual);
            }
            ElementSet::All(exclusions) => replace_set(exclusions, dummy, actual),
            ElementSet::Element(element) => match element {
                Element::Value(inner) | Element::Pattern(inner) => {
                    replace_value(inner, dummy, actual)
                }
                Element::ContainedSubtype { type_, .. } => {
                    if type_.type_name() == dummy
                        && let Value::Type(actual_type) = actual
                    {
                        update(type_, actual_type);
                    }

                    if let Some(constraints) = type_.common.constraints.as_mut() {
                        for constraint in constraints.iter_mut() {
                            replace_in_tree(constraint, dummy, actual);
                        }
                    }
                }
                Element::Size(constraint)
                | Element::PermittedAlphabet(constraint)
                | Element::InnerType(constraint) => replace_in_tree(constraint, dummy, actual),
                Element::InnerTypes { components, .. } => {
                    for component in components.iter_mut() {
                        for constraint in component.constraints.iter_mut().flatten() {
                            replace_in_tree(constraint, dummy, actual);
                        }
                    }
                }
            },
        }
    }

    if let Constraint::ElementSetSpecs {
        root, additions, ..
    } = constraint
    {
        replace_set(root, dummy, actual);

        if let Some(additions) = additions {
            replace_set(additions, dummy, actual);
        }
    }
}

impl Compiler {
    /// The actual parameters as values of a default of a member, given in
    /// `module`, of those that are other values there: `TRUE`, `FALSE` and
    /// `NULL`, which are read as types, are values, and a value by reference
    /// is the boolean, the number or the text it is, as a default by
    /// reference is (`pre_process_default()`). Any other is `None`, as it is
    /// the actual parameter itself, of which no copy is made, as a value
    /// given may be large.
    fn default_values(&self, actual_parameters: &[Value], module: usize) -> Vec<Option<Value>> {
        actual_parameters
            .iter()
            .map(|actual| match actual {
                Value::Type(type_) if type_.common == Common::default() => match &type_.body {
                    Body::Referenced(name) | Body::Builtin(name) => match name.as_str() {
                        "TRUE" => Some(Value::Bool(true)),
                        "FALSE" => Some(Value::Bool(false)),
                        "NULL" => Some(Value::Null),
                        "PLUS-INFINITY" => Some(Value::PlusInfinity),
                        "MINUS-INFINITY" => Some(Value::MinusInfinity),
                        "NOT-A-NUMBER" => Some(Value::NotANumber),
                        _ => None,
                    },
                    _ => None,
                },
                Value::Identifier(name) => match self.lookup_value(name, module) {
                    Ok((value @ (Value::Bool(_) | Value::Number(_) | Value::Str(_)), _)) => {
                        Some(value)
                    }
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    /// A reference to a value assignment of `value`, given for the dummy
    /// value `dummy` of the governor `governor` of a type of module
    /// `module` in type `type_name`, in `module` with the values of the
    /// specification, named by what no ASN.1 can write, as a name has no
    /// space in it: the value is held once, wherever it is put.
    fn shared_value(
        &self,
        module: usize,
        dummy: &str,
        governor: &Type,
        value: &Value,
        type_name: &str,
    ) -> Value {
        let mut shared = self.shared_values.borrow_mut();
        let name = format!("{dummy} given in {type_name} ({})", shared.len() + 1);

        shared.push((
            module,
            ValueAssignment {
                name: name.clone(),
                type_: governor.type_name(),
                value: value.clone(),
                location: None,
                pragmas: Vec::new(),
                source: Source {
                    type_: Some(Box::new(governor.clone())),
                    ..Source::default()
                },
            },
        ));

        Value::Identifier(name)
    }

    /// Adds the value assignments of `shared_value()` to their modules.
    fn add_shared_values(&mut self) {
        for (module, assignment) in self.shared_values.take() {
            self.modules[module].values.push(assignment);
        }
    }

    fn parameterization_step_1_type(
        &self,
        type_: &mut Type,
        type_name: &str,
        module: usize,
        depth: usize,
    ) -> CompileResult<()> {
        // A parameterized type that uses itself never gets to what it is.
        // The Python compiler runs out of stack on it.
        if depth > 100 {
            return Err(format!(
                "Type '{}' in module '{}' is parameterized recursively.",
                type_name, self.modules[module].name
            ));
        }

        // What is in a type is written in the module it is, which a type
        // taken in from another module, or given as an actual parameter in
        // another, has, at any depth (X.680 25.5, 13).
        let inner = match (&type_.body, &type_.common.module_name) {
            (
                Body::Sequence(_)
                | Body::Set(_)
                | Body::Choice(_)
                | Body::SequenceOf(..)
                | Body::SetOf(..),
                Some(name),
            ) => self.module_index(name).unwrap_or(module),
            _ => module,
        };

        // SEQUENCE, SET and CHOICE. A group of members is left as it is.
        if let Some(members) = members_of(type_) {
            for item in members.iter_mut() {
                if let MemberItem::Member(member) = item {
                    self.parameterization_step_1_type(&mut member.type_, type_name, inner, depth)?;
                }
            }
        }

        // SEQUENCE OF and SET OF.
        if let Body::SequenceOf(element, _) | Body::SetOf(element, _) = &mut type_.body {
            self.parameterization_step_1_type(element, type_name, inner, depth)?;
        }

        // Just return if the type is not using a parameterized type. The
        // actual parameters are taken out of it, as a value given may be
        // large, and it has none once it is given them.
        let Some(mut actual_parameters) = type_.common.actual_parameters.take() else {
            return Ok(());
        };

        // A name is looked up in the module where it is written: the type
        // and its actual parameters where they are written, which a member
        // taken in from another module has (`of_module()`).
        let module = match &type_.common.module_name {
            Some(name) => self.module_index(name).unwrap_or(module),
            None => module,
        };
        let used_name = type_.type_name();
        let (parameterized_module, index) = self.lookup_type(&used_name, module)?;
        let parameterized = &self.modules[parameterized_module].types[index].type_;
        let parameterized_module_name = self.modules[parameterized_module].name.clone();

        let Some(parameters) = &parameterized.common.parameters else {
            return Err(format!(
                "Type '{}' in module '{}' is not parameterized.",
                used_name, parameterized_module_name
            ));
        };

        let dummy_parameters: Vec<String> = parameters.iter().map(|p| p.name.clone()).collect();

        if dummy_parameters.len() != actual_parameters.len() {
            return Err(format!(
                "Parameterized type '{}' in module '{}' takes {} parameters, but {} are given in type '{}' in module '{}'.",
                used_name,
                parameterized_module_name,
                dummy_parameters.len(),
                actual_parameters.len(),
                type_name,
                self.modules[module].name
            ));
        }

        // A tagged type given for a dummy that has a tag where it is used,
        // written or automatic, would be a type of two tags, which a type
        // has one of here: the tag of the dummy was lost.
        for (dummy, actual) in dummy_parameters.iter().zip(&actual_parameters) {
            if let Value::Type(actual) = actual
                && actual.common.tag.is_some()
                && has_tagged_dummy(parameterized, dummy)
            {
                return Err(format!(
                    "Type '{used_name}' in module '{parameterized_module_name}' is given a tagged \
                     type for its dummy parameter '{dummy}', which has a tag where it is used, in \
                     type '{type_name}' in module '{}': that is a type of two tags, which asnkit \
                     does not read. Give the tagged type a type assignment of its own, as \
                     `T2 ::= [2] INTEGER`, and that type for the parameter.",
                    self.modules[module].name
                ));
            }
        }

        let mut copy = parameterized.clone();
        let defaults = self.default_values(&actual_parameters, module);
        // What is put in constraints: a value in braces given for a dummy
        // value that a constraint names, by the name of a value assignment
        // of it, held once, where it was copied into each constraint it is
        // in, so that one of 100 000 integers in 100 members took 1.9 GB;
        // `None` where it is the actual parameter itself.
        let in_constraints: Vec<Option<Value>> = parameters
            .iter()
            .zip(&actual_parameters)
            .map(|(parameter, actual)| match (&parameter.governor, actual) {
                (
                    Some(governor),
                    Value::List(_) | Value::SequenceValue(_) | Value::NamedValue(..),
                ) if names_in_constraints(parameterized, &parameter.name) => {
                    Some(self.shared_value(
                        parameterized_module,
                        &parameter.name,
                        governor,
                        actual,
                        type_name,
                    ))
                }
                _ => None,
            })
            .collect();

        // A type given for a dummy parameter in another module than that of
        // the parameterized type has the names in it looked up where it is
        // given, wherever it is put in the type, as a member or what
        // COMPONENTS OF takes in, also through a parameterized type that
        // gives it to another.
        if module != parameterized_module {
            let name = self.modules[module].name.clone();

            for parameter in actual_parameters.iter_mut() {
                if let Value::Type(parameter) = parameter {
                    of_module_named(parameter, &name);
                }
            }
        }

        // A default given is made what a default of its type is, as the
        // bits named of a BIT STRING, with the type as the parameterized
        // type has it.
        let given = |member_type: &Type, default: &Value| match &self
            .resolve_type_descriptor(member_type, parameterized_module)
            .body
        {
            Body::BitString(named_bits) => {
                bit_string_default(default, named_bits.as_deref().unwrap_or(&[]))
            }
            Body::Builtin(name) if name == "OCTET STRING" => octet_string_default(default),
            _ => None,
        };

        dummy_to_actual_type(
            &mut copy,
            &dummy_parameters,
            &actual_parameters,
            &in_constraints,
            &defaults,
            &given,
            &self.written_defaults,
        );

        if self.written_defaults.get().is_none() {
            return Err(format!(
                "The types given actual parameters put more than {WRITTEN_DEFAULTS} parts of \
                 values, integers and values in braces with what is in them, in the place of \
                 dummy values in defaults, as each default has the value given, which is a \
                 limit of the compiler, at '{used_name}' given actual parameters in type \
                 '{type_name}' in module '{}'",
                self.modules[module].name
            ));
        }

        // What the type is with its actual parameters is a copy of the
        // parameterized type, counted with what COMPONENTS OF copies, as
        // types given actual parameters in one another, each given the one
        // before twice, make copies that double with each.
        let copied = self
            .taken_in
            .get()
            .saturating_add(crate::weight::of_type(&copy));

        self.taken_in.set(copied);

        if copied > self.copy_limit {
            return Err(self.copied_limit(&used_name, module));
        }

        self.parameterization_step_1_type(&mut copy, type_name, parameterized_module, depth + 1)?;

        // What `COMPONENTS OF` a dummy parameter takes in, now that it is
        // the type given for it, which is looked up where it is given.
        if has_components_of_in(&copy) {
            if module != parameterized_module {
                let name = self.modules[module].name.clone();

                qualify_components_of(&mut copy, &name);
            }

            // As deep as the type is given actual parameters in one
            // another, which a type that takes in itself so meets.
            let mut taking = Taking {
                depth,
                ..Taking::default()
            };

            self.take_in_type(&mut copy, parameterized_module, &mut taking)?;

            let tags = self.modules[parameterized_module]
                .tags
                .clone()
                .unwrap_or_else(|| "EXPLICIT".to_string());

            self.pre_process_tags_type(&mut copy, &tags, parameterized_module, &[])?;
        }

        // What the type is with its actual parameters takes its place, of
        // which the members, which may hold a large value given, are moved
        // and not copied.
        let body = std::mem::replace(&mut copy.body, Body::Builtin(String::new()));

        update(type_, &copy);
        type_.body = body;

        if type_.common.module_name.is_none() && module != parameterized_module {
            type_.common.module_name = Some(parameterized_module_name);
        }

        type_.common.parameters = None;
        type_.common.actual_parameters = None;

        Ok(())
    }

    fn parameterization_step_1(&mut self, module: usize) -> CompileResult<()> {
        for index in 0..self.modules[module].types.len() {
            // Skip if the type is parameterized.
            if self.modules[module].types[index]
                .type_
                .common
                .parameters
                .is_some()
            {
                continue;
            }

            let name = self.modules[module].types[index].name.clone();
            let location = self.modules[module].types[index].location;
            let mut type_ = self.modules[module].types[index].type_.clone();

            // An error with the type and its place, as others have.
            self.parameterization_step_1_type(&mut type_, &name, module, 0)
                .map_err(|error| self.in_type(error, &name, location))?;
            self.modules[module].types[index].type_ = type_;
        }

        Ok(())
    }

    /// Removes the parameterized types, as they are no longer needed.
    fn parameterization_step_2(&mut self, module: usize) {
        self.modules[module]
            .types
            .retain(|t| t.type_.common.parameters.is_none());
    }
}

// ----------------------------------------------------------------------
// The resolver

impl Compiler {
    fn resolve_number(
        &self,
        value: &Value,
        module: usize,
        is_strict: bool,
    ) -> CompileResult<Value> {
        let Value::Identifier(name) = value else {
            return Ok(value.clone());
        };

        // A value that names another is followed to its end, each once.
        match self.lookup_value(name, module) {
            Ok((value, _)) => Ok(value),
            Err(error) if is_strict => Err(error),
            Err(_) => Ok(value.clone()),
        }
    }

    fn resolve_constraint(
        &self,
        items: &[Value],
        resolve: &dyn Fn(&Value, bool) -> CompileResult<Value>,
    ) -> CompileResult<Vec<Value>> {
        let mut resolved = Vec::new();

        for (index, item) in items.iter().enumerate() {
            let is_strict = index == 0;
            let item = match item {
                Value::Range(lower, upper) => {
                    let end = |end: &Value| -> CompileResult<Value> {
                        match end {
                            Value::Excluded(inner) => {
                                Ok(Value::Excluded(Box::new(resolve(inner, is_strict)?)))
                            }
                            other => resolve(other, is_strict),
                        }
                    };

                    Value::Range(Box::new(end(lower)?), Box::new(end(upper)?))
                }
                Value::Type(_) => item.clone(),
                other => resolve(other, is_strict)?,
            };

            resolved.push(item);
        }

        Ok(resolved)
    }

    fn resolve_module_name(&self, type_: &Type, module: usize) -> CompileResult<usize> {
        let mut module = match &type_.common.module_name {
            Some(name) => self.module_index(name).unwrap_or(module),
            None => module,
        };
        let type_name = type_.type_name();

        if is_object_class_type_name(&type_name) {
            // A field of an object class, which every runtime refuses the
            // file for if it is not found, with every codec.
            let (class_name, field_name) = type_name.split_once('.').unwrap_or((&type_name, ""));
            let (m, c) = self.lookup_object_class(class_name, module)?;

            let class_name = &self.modules[m].object_classes[c].name;
            let dropped = self
                .dropped_fields
                .iter()
                .find(|(module, class, field, _)| {
                    *module == m && class == class_name && field == field_name
                });

            if let Some((_, _, _, kind)) = dropped {
                let what = match kind {
                    FieldKind::Object => "an object field",
                    _ => "an object-set field",
                };

                return Err(format!(
                    "Field '{type_name}' is {what}, which is not a type, in module '{}'.",
                    self.modules[module].name
                ));
            }

            if !self.modules[m].object_classes[c]
                .fields
                .iter()
                .any(|field| field.name == field_name)
            {
                return Err(format!(
                    "Field '{type_name}' not found in module '{}'.",
                    self.modules[module].name
                ));
            }

            module = m;
        } else if !is_builtin_type_name(&type_name) {
            let (m, _) = self.lookup_type(&type_name, module)?;
            module = m;
        }

        Ok(module)
    }

    /// Resolves a type written as a type setting of an object, or a
    /// default of a type field of a class, in `module`, as the type of a
    /// type assignment is, with its effective constraints: an error is
    /// one it would be there.
    pub(crate) fn resolve_setting_type(
        &self,
        type_: &mut Type,
        module: usize,
    ) -> CompileResult<()> {
        self.resolve_type(type_, module)?;
        self.write_effective(type_, module, &mut effective::Memo::new())
    }

    fn resolve_type(&self, type_: &mut Type, module: usize) -> CompileResult<()> {
        let type_module = self.resolve_module_name(type_, module)?;

        if type_module != module {
            type_.common.module_name = Some(self.modules[type_module].name.clone());
        }

        let module = type_module;

        if let Some(size) = type_.common.size.clone() {
            type_.common.size = Some(self.resolve_constraint(&size, &|value, strict| {
                self.resolve_number(value, module, strict)
            })?);
        }

        // The values of the constraints written, which are kept resolved
        // where there are no effective constraints to replace them, and of
        // a REAL, which keeps them as they are resolved here: else they are
        // resolved for what is wrong in them, and not kept, as a value by
        // reference was so copied into each constraint that names it, and
        // a value of 100 000 integers in 150 members took 1.2 GB unused.
        if type_.common.restricted_to.is_some() {
            let keep = type_.common.constraints.is_none() || self.is_real(type_, module);
            let written = type_.common.restricted_to.clone();

            self.resolve_restricted_to(type_, module)?;

            if !keep {
                type_.common.restricted_to = written;
            }
        }

        match &mut type_.body {
            Body::Integer(Some(numbers)) => {
                for number in numbers.iter_mut() {
                    number.number = self.resolve_number(&number.number, module, false)?;
                }
            }
            Body::BitString(Some(bits)) => {
                for bit in bits.iter_mut() {
                    // The number of a bit is a string in the dictionary,
                    // and a number again as a node.
                    bit.number = self.resolve_number(&bit.number, module, true)?;
                }
            }
            Body::Enumerated(values) => {
                for item in values.iter_mut() {
                    if let EnumItem::Number(number) = item {
                        number.number = self.resolve_number(&number.number, module, true)?;
                    }
                }
            }
            _ => {}
        }

        if let Some(members) = members_of(type_) {
            for item in members.iter_mut() {
                match item {
                    MemberItem::Member(member) => self.resolve_type(&mut member.type_, module)?,
                    MemberItem::Group(group) => {
                        for inner in group.iter_mut() {
                            if let MemberItem::Member(member) = inner {
                                self.resolve_type(&mut member.type_, module)?;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        if let Body::SequenceOf(element, _) | Body::SetOf(element, _) = &mut type_.body {
            self.resolve_type(element, module)?;
        }

        Ok(())
    }

    /// Whether `type_` is a REAL, through its references.
    fn is_real(&self, type_: &Type, module: usize) -> bool {
        matches!(self.resolve_type_descriptor(type_, module).body, Body::Builtin(name) if name == "REAL")
    }

    fn resolve_restricted_to(&self, type_: &mut Type, module: usize) -> CompileResult<()> {
        let descriptor = self.resolve_type_descriptor(type_, module).body;
        let named_numbers: Vec<NamedNumber> = match &descriptor {
            Body::Integer(Some(numbers)) => numbers.clone(),
            _ => Vec::new(),
        };
        // The items of an ENUMERATED, which a name in its value notation
        // is, before a value of the module of that name (X.680 20.11).
        let items: Vec<&str> = match &descriptor {
            Body::Enumerated(items) => items
                .iter()
                .filter_map(|item| match item {
                    EnumItem::Number(item) => Some(item.name.as_str()),
                    EnumItem::ExtensionMarker => None,
                })
                .collect(),
            _ => Vec::new(),
        };

        let resolve = |value: &Value, is_strict: bool| -> CompileResult<Value> {
            let Value::Identifier(name) = value else {
                return Ok(value.clone());
            };

            if items.contains(&name.as_str()) {
                return Ok(value.clone());
            }

            // A named number may be a reference to a value itself.
            let value = match named_numbers.iter().find(|n| &n.name == name) {
                Some(number) => number.number.clone(),
                None => value.clone(),
            };

            self.resolve_number(&value, module, is_strict)
        };

        let restricted_to = type_.common.restricted_to.clone().unwrap();
        type_.common.restricted_to = Some(self.resolve_constraint(&restricted_to, &resolve)?);

        Ok(())
    }

    /// Leaves out of the classes their object fields and object-set
    /// fields, which a type can not use, once their classes are found.
    fn drop_object_fields(&mut self) -> CompileResult<()> {
        for module in 0..self.modules.len() {
            for class in 0..self.modules[module].object_classes.len() {
                for field in &self.modules[module].object_classes[class].fields {
                    if let Some(class_name) = &field.class_name {
                        self.lookup_object_class(class_name, module)?;
                    }
                }

                let class = &mut self.modules[module].object_classes[class];
                let class_name = class.name.clone();

                class.fields.retain(|field| {
                    if field.class_name.is_none() {
                        return true;
                    }

                    self.dropped_fields.push((
                        module,
                        class_name.clone(),
                        field.name.clone(),
                        field.kind(),
                    ));

                    false
                });
            }
        }

        Ok(())
    }

    fn resolve_all(&mut self) -> CompileResult<()> {
        for module in 0..self.modules.len() {
            for index in 0..self.modules[module].types.len() {
                let mut type_ = self.modules[module].types[index].type_.clone();
                self.resolve_type(&mut type_, module)?;
                self.modules[module].types[index].type_ = type_;
            }

            for index in 0..self.modules[module].object_classes.len() {
                // The syntax is only needed to tell how its objects are
                // given.
                self.modules[module].object_classes[index].syntax = None;

                for field in 0..self.modules[module].object_classes[index].fields.len() {
                    let mut type_ = self.modules[module].object_classes[index].fields[field]
                        .type_
                        .clone();
                    self.resolve_type(&mut type_, module)?;
                    self.modules[module].object_classes[index].fields[field].type_ = type_;
                }
            }
        }

        // An object class is looked up by name in the module it is used in
        // when compiling, so each module gets the ones it imports.
        for module in 0..self.modules.len() {
            let names: Vec<String> = self.modules[module]
                .imports
                .iter()
                .flat_map(|import| import.symbols.iter())
                .filter(|name| {
                    **name == name.to_uppercase()
                        && !self.modules[module]
                            .object_classes
                            .iter()
                            .any(|c| &c.name == *name)
                })
                .cloned()
                .collect();

            for name in names {
                let Ok((class_module, class)) = self.lookup_object_class(&name, module) else {
                    continue;
                };

                let mut copy = self.modules[class_module].object_classes[class].clone();
                let class_module_name = self.modules[class_module].name.clone();

                for field in copy.fields.iter_mut() {
                    if field.type_.common.module_name.is_none() {
                        field.type_.common.module_name = Some(class_module_name.clone());
                    }
                }

                match self.modules[module]
                    .object_classes
                    .iter_mut()
                    .find(|c| c.name == name)
                {
                    Some(existing) => *existing = copy,
                    None => self.modules[module].object_classes.push(copy),
                }
            }
        }

        self.write_all_effective()?;

        for module in self.modules.iter_mut() {
            // Values and imports remain available for explicit ANY DEFINED BY
            // mappings. compiled_specification omits them from the output.
            module.objects.clear();
            module.object_sets.clear();
        }

        Ok(())
    }

    /// An error found in a type, with the type and its place, if it has no
    /// place of its own.
    fn in_type(&self, error: String, name: &str, location: Option<Location>) -> String {
        if error.contains(" at line ") {
            return error;
        }

        // The type once, where the error names it already.
        let in_type = match error.contains(&format!("in type '{name}'")) {
            true => String::new(),
            false => format!(", in type '{name}'"),
        };

        format!(
            "{}{in_type}{}.",
            error.trim_end_matches('.'),
            self.place(location)
        )
    }

    /// Writes the effective constraints of all the types, while the values
    /// and the imports they may refer to are still there. They are worked
    /// out of the types as they are written, which this does not change.
    fn write_all_effective(&mut self) -> CompileResult<()> {
        let mut memo = effective::Memo::new();
        let mut fields: Vec<(usize, usize, usize, Type)> = Vec::new();

        for m in 0..self.modules.len() {
            // Each type in its place once its constraints are worked out,
            // so that no copy of all of them is held: what they come to is
            // worked out of the constraints as they are written, which this
            // does not change.
            for t in 0..self.modules[m].types.len() {
                let assignment = &self.modules[m].types[t];
                let mut type_ = assignment.type_.clone();

                self.write_effective(&mut type_, m, &mut memo)
                    .map_err(|error| self.in_type(error, &assignment.name, assignment.location))?;
                self.modules[m].types[t].type_ = type_;
            }

            let module = &self.modules[m];

            for (c, class) in module.object_classes.iter().enumerate() {
                for (f, field) in class.fields.iter().enumerate() {
                    let mut type_ = field.type_.clone();

                    self.write_effective(&mut type_, m, &mut memo)
                        .map_err(|error| {
                            let name = format!("{}.{}", class.name, field.name);
                            self.in_type(error, &name, field.location.or(class.location))
                        })?;
                    fields.push((m, c, f, type_));
                }
            }
        }

        for (m, c, f, type_) in fields {
            self.modules[m].object_classes[c].fields[f].type_ = type_;
        }

        Ok(())
    }

    /// `pre_process()` and then the resolver. A type defined by itself
    /// alone is refused first, as the resolver would follow it without
    /// end, and again once parameterized types are what they are, and a
    /// constraint that permits no value and a type with no finite value
    /// once constraints are worked out, which a SEQUENCE OF needs to tell
    /// if it may be empty.
    #[cfg(test)]
    pub fn resolve(&mut self) -> CompileResult<()> {
        self.resolve_checking(&mut |_, _, _| {})
    }

    /// `resolve()`, which gives `check` the modules once parameterized
    /// types are what they are with their actual parameters, before the
    /// rest of the work of resolving, with the types of the value
    /// assignments given actual parameters, the names of the files, and
    /// whether a type or a value is given actual parameters: the values in
    /// them are checked so, in the modules themselves, of which no copy is
    /// held as they are resolved, which took as much memory again.
    pub fn resolve_checking(&mut self, check: &mut Instances) -> CompileResult<()> {
        self.drop_object_fields()?;
        self.check_definitions()?;
        self.assign_jer_instructions()?;

        // Whether a type is given actual parameters, of which what it is
        // with them is checked, or takes COMPONENTS OF one.
        let instances = self.modules.iter().any(|module| {
            module
                .types
                .iter()
                .any(|assignment| has_actual_parameters(&assignment.type_))
        });

        for module in 0..self.modules.len() {
            self.pre_process_extensibility_implied(module);
        }

        for module in 0..self.modules.len() {
            self.pre_process_components_of(module)?;
            self.pre_process_tags(module)?;
            self.pre_process_defaults(module);
        }

        self.add_shared_values();
        self.check_member_names()?;

        for module in 0..self.modules.len() {
            self.parameterization_step_1(module)?;
        }

        self.add_shared_values();

        // The types of value assignments given actual parameters, as types
        // are given them, while the parameterized types are there.
        let mut value_types = Vec::new();

        for (module, assignments) in self.modules.iter().enumerate() {
            for (value, assignment) in assignments.values.iter().enumerate() {
                let Some(type_) = assignment.source.type_.as_deref() else {
                    continue;
                };

                if has_actual_parameters(type_) {
                    let mut given = type_.clone();

                    if self
                        .parameterization_step_1_type(&mut given, &assignment.name, module, 0)
                        .is_ok()
                    {
                        value_types.push((module, value, given));
                    }
                }
            }
        }

        self.add_shared_values();

        for module in 0..self.modules.len() {
            self.parameterization_step_2(module);
        }

        self.check_definitions()?;

        // The types of the value assignments as given actual parameters,
        // while they are checked.
        let given = instances || !value_types.is_empty();
        let mut written = Vec::new();

        for (module, value, type_) in value_types {
            let type_ = Some(Box::new(type_));
            let source = &mut self.modules[module].values[value].source;

            written.push((module, value, std::mem::replace(&mut source.type_, type_)));
        }

        check(&self.modules, self.files.as_deref(), given);

        for (module, value, type_) in written {
            self.modules[module].values[value].source.type_ = type_;
        }

        self.resolve_all()?;
        self.finish_jer_instructions()?;
        self.check_constraints()?;
        self.check_finite()
    }
}

// ----------------------------------------------------------------------
// The compiled specification

fn strip_locations(type_: &mut Type) {
    if let Some(members) = members_of(type_) {
        for item in members.iter_mut() {
            match item {
                MemberItem::Member(member) => {
                    member.location = None;
                    strip_locations(&mut member.type_);
                }
                MemberItem::Group(group) => {
                    for inner in group.iter_mut() {
                        if let MemberItem::Member(member) = inner {
                            member.location = None;
                            strip_locations(&mut member.type_);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    if let Body::SequenceOf(element, _) | Body::SetOf(element, _) = &mut type_.body {
        strip_locations(element);
    }
}

/// The compiled specification, as a node in the readable form.
#[cfg(test)]
pub(crate) fn compiled_specification(mut modules: Vec<Module>) -> Json {
    for module in modules.iter_mut() {
        strip_for_compiled(module);
    }

    // What the compiler made of the constraints, and not how they are
    // written.
    let tree = with_form(Form::Compiled, || SyntaxTree { modules }.to_tree());
    let mut compiled = Vec::new();

    for module in tree["modules"].as_array().unwrap() {
        let mut node = serde_json::Map::new();
        node.insert("kind".into(), Json::String("CompiledModule".into()));
        node.insert("name".into(), module["name"].clone());
        node.insert("types".into(), module["types"].clone());
        node.insert("object_classes".into(), module["object_classes"].clone());
        compiled.push(Json::Object(node));
    }

    let mut specification = serde_json::Map::new();
    specification.insert("kind".into(), Json::String("CompiledSpecification".into()));
    specification.insert("modules".into(), Json::Array(compiled));

    Json::Object(specification)
}

/// `to_compact(&compiled_specification(modules))`, made one assignment at
/// a time, each in the readable form and then in the compact one, and let
/// go of once it is: the whole of the specification is never held in
/// three forms at once, which was the most the compiler held (A3 of the
/// review of the branch).
pub fn compiled_compact(modules: Vec<Module>) -> Json {
    use crate::compact::to_compact;

    with_form(Form::Compiled, || {
        crate::ast::with_compact_values(|| {
            let mut compiled = vec![Json::from(0)];

            for mut module in modules {
                strip_for_compiled(&mut module);

                let mut types = vec![Json::from(0)];
                let mut classes = vec![Json::from(0)];
                let (has_types, has_classes) =
                    (!module.types.is_empty(), !module.object_classes.is_empty());

                for assignment in std::mem::take(&mut module.types) {
                    types.push(crate::compact::into_compact(assignment.to_tree()));
                }

                for class in std::mem::take(&mut module.object_classes) {
                    classes.push(crate::compact::into_compact(class.to_tree()));
                }

                // The node with lists that are not empty where these are not,
                // in the compact form, of which the lists are then these.
                let placeholder = |has: bool| match has {
                    true => Json::Array(vec![Json::Null]),
                    false => Json::Array(Vec::new()),
                };
                let mut node = serde_json::Map::new();

                node.insert("kind".into(), Json::String("CompiledModule".into()));
                node.insert("name".into(), Json::String(module.name.clone()));
                node.insert("types".into(), placeholder(has_types));
                node.insert("object_classes".into(), placeholder(has_classes));

                let mut node = to_compact(&Json::Object(node));

                if let Json::Array(fields) = &mut node {
                    if has_types {
                        fields[2] = Json::Array(std::mem::take(&mut types));
                    }

                    if has_classes {
                        fields[3] = Json::Array(std::mem::take(&mut classes));
                    }
                }

                compiled.push(node);
            }

            let mut specification = serde_json::Map::new();

            specification.insert("kind".into(), Json::String("CompiledSpecification".into()));
            specification.insert("modules".into(), Json::Array(Vec::new()));

            let mut specification = to_compact(&Json::Object(specification));

            if let Json::Array(fields) = &mut specification {
                fields[1] = Json::Array(compiled);
            }

            specification
        })
    })
}

/// What a compiled specification does not have of a module: its values,
/// imports and locations, and what a field of a class has in a syntax
/// tree only.
fn strip_for_compiled(module: &mut Module) {
    module.values.clear();
    module.imports.clear();
    for assignment in module.types.iter_mut() {
        assignment.location = None;
        strip_locations(&mut assignment.type_);
    }

    for class in module.object_classes.iter_mut() {
        class.location = None;
        // Nor this, which is of the syntax tree only.
        class.parameters = None;

        for field in class.fields.iter_mut() {
            field.location = None;
            // A compiled specification has none of these yet, so
            // that .asni files stay of version 2.0.
            field.class_name = None;
            field.optional = false;
            field.unique = false;
            field.default = None;
            strip_locations(&mut field.type_);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPECIFICATION: &str = "
        Foo DEFINITIONS ::= BEGIN
        ERROR ::= CLASS { &Parameter OPTIONAL, &code INTEGER UNIQUE }
        OPERATION ::= CLASS {
            &Argument OPTIONAL,
            &idempotent BOOLEAN DEFAULT FALSE,
            &code INTEGER UNIQUE
        }
        END
    ";

    fn modules() -> Vec<Module> {
        let (tree, _) = crate::parse_tree(&crate::Input::String(SPECIFICATION.into())).unwrap();
        let mut compiler = Compiler {
            ends: Default::default(),
            written_defaults: std::cell::Cell::new(Some(crate::compile::WRITTEN_DEFAULTS)),
            taken_in: std::cell::Cell::new(0),
            copy_limit: TAKEN_IN_BYTES,
            shared_values: Default::default(),
            imprecise: Default::default(),
            modules: tree.modules,
            files: None,
            dropped_fields: Vec::new(),
        };

        compiler.resolve().unwrap();

        compiler.modules
    }

    /// What COMPONENTS OF has copied of a specification, once resolved.
    fn taken_in(text: &str) -> usize {
        resolved_within(text, TAKEN_IN_BYTES).1
    }

    /// Resolves a module of `types` with a limit of what is copied of
    /// `limit` bytes, so that a test meets it with little memory, and what
    /// is copied.
    fn resolved_within(types: &str, limit: usize) -> (CompileResult<()>, usize) {
        let input = crate::Input::String(format!(
            "M DEFINITIONS IMPLICIT TAGS ::= BEGIN\n{types}\nEND\n"
        ));
        let (tree, _) = crate::parse_tree(&input).unwrap();
        let mut compiler = Compiler {
            ends: Default::default(),
            written_defaults: std::cell::Cell::new(Some(crate::compile::WRITTEN_DEFAULTS)),
            taken_in: std::cell::Cell::new(0),
            copy_limit: limit,
            shared_values: Default::default(),
            imprecise: Default::default(),
            modules: tree.modules,
            files: None,
            dropped_fields: Vec::new(),
        };
        let result = compiler.resolve();

        (result, compiler.taken_in.get())
    }

    /// A value in braces given for a dummy value is held in a value
    /// assignment of its own only where a constraint names the dummy: one
    /// that only a default names was held a second time so, and the value
    /// given was copied once more for the constraints, so that one value of
    /// 2 097 000 integers took 659 MB, where it takes 544 MB.
    #[test]
    fn a_value_given_for_a_dummy_is_shared_only_for_constraints() {
        let shared = |types: &str| {
            let input = crate::Input::String(format!(
                "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nL ::= SEQUENCE OF INTEGER\n{types}\nEND\n"
            ));
            let (tree, _) = crate::parse_tree(&input).unwrap();
            let mut compiler = Compiler {
                ends: Default::default(),
                written_defaults: std::cell::Cell::new(Some(crate::compile::WRITTEN_DEFAULTS)),
                taken_in: std::cell::Cell::new(0),
                copy_limit: TAKEN_IN_BYTES,
                shared_values: Default::default(),
                imprecise: Default::default(),
                modules: tree.modules,
                files: None,
                dropped_fields: Vec::new(),
            };

            compiler.resolve().unwrap();

            compiler.modules[0]
                .values
                .iter()
                .filter(|value| value.name.contains(' '))
                .count()
        };

        assert_eq!(
            shared("P {L:d} ::= SEQUENCE { a L DEFAULT d }\nS ::= P {{1, 2}}"),
            0
        );
        assert_eq!(
            shared("P {L:d} ::= SEQUENCE { a L (d) DEFAULT d }\nS ::= P {{1, 2}}"),
            1
        );
    }

    /// Types that each take in two of the one before them, in types of their
    /// members, meet the limit of what COMPONENTS OF copies, which is an
    /// error that names it, as does what is in the types of members where
    /// a type that has it is taken in at the top of others. With a limit
    /// of 4 MiB, as the tests are each held to a few hundred megabytes and
    /// the limit itself is 1.25 GiB.
    #[test]
    fn components_of_in_one_another_meets_the_limit() {
        let limit = 4 << 20;
        let fan = |count: usize| {
            let mut types = String::from("A0 ::= SEQUENCE { a INTEGER OPTIONAL }\n");

            for i in 1..count {
                types += &format!(
                    "A{i} ::= SEQUENCE {{ x SEQUENCE {{ COMPONENTS OF A{} }}, \
                     y SEQUENCE {{ COMPONENTS OF A{} }} }}\n",
                    i - 1,
                    i - 1
                );
            }

            types
        };

        assert!(resolved_within(&fan(8), limit).0.is_ok());

        for count in [23, 40, 400] {
            let (result, taken) = resolved_within(&fan(count), limit);
            let error = result.unwrap_err();

            assert!(
                error.starts_with(&format!(
                    "The types of the specification take in by COMPONENTS OF more than {limit} \
                     bytes of members, with their types, constraints and defaults, each copied \
                     into each type that takes it in, which is a limit of the compiler"
                )),
                "{count}: {error}"
            );
            assert!(taken <= 2 * limit, "{taken}");
        }

        let mut copies = String::new();

        for i in 0..300 {
            copies += &format!("B{i} ::= SEQUENCE {{ COMPONENTS OF A8 }}\n");
        }

        assert!(resolved_within(&(fan(9) + &copies), limit).0.is_err());
    }

    /// Types given actual parameters in one another, each given the one
    /// before twice, as `P2{T} ::= SEQUENCE { a P1{T}, b P1{T} }`, make
    /// copies of the parameterized types that double with each, which met
    /// no limit and ran out of memory (A7 of review 7, 2.0.0-rc8 the same).
    /// The copies are counted with what COMPONENTS OF takes in, and more
    /// than the limit is an error that names it, here of 4 MiB.
    #[test]
    fn types_given_actual_parameters_in_one_another_meet_the_limit() {
        let limit = 4 << 20;
        let chain = |count: usize| {
            let mut types = String::from("P0 {T} ::= SEQUENCE { f0 T, f1 T }\n");

            for i in 1..count {
                types += &format!(
                    "P{i} {{T}} ::= SEQUENCE {{ a P{}{{T}}, b P{}{{T}} }}\n",
                    i - 1,
                    i - 1
                );
            }

            types + &format!("X ::= P{} {{INTEGER}}\n", count - 1)
        };

        assert!(resolved_within(&chain(6), limit).0.is_ok());

        let (result, taken) = resolved_within(&chain(30), limit);
        let error = result.unwrap_err();

        assert!(
            error.starts_with(&format!(
                "The types of the specification given actual parameters, each a copy of its \
                 parameterized type, with what COMPONENTS OF takes in, copy more than {limit} \
                 bytes of types, which is a limit of the compiler, at 'P"
            )),
            "{error}"
        );
        assert!(taken <= 2 * limit, "{taken}");
    }

    /// What COMPONENTS OF takes in is counted in all the specification,
    /// whatever way it comes by: of a dummy parameter, in each type given
    /// actual parameters, where the count began again with each (A1 of the
    /// review of the branch).
    #[test]
    fn what_is_taken_in_is_counted_over_the_specification() {
        let members: Vec<String> = (0..100).map(|i| format!("w{i} NULL")).collect();
        let text = format!(
            "Q{{T}} ::= SEQUENCE {{ a SEQUENCE {{ COMPONENTS OF T }} }}\n\
             W ::= SEQUENCE {{ {} }}\nX0 ::= Q{{W}}\nX1 ::= Q{{W}}\nX2 ::= Q{{W}}",
            members.join(", ")
        );

        // Each member weighs 384 bytes and more (`crate::weight`).
        assert!(taken_in(&text) >= 300 * 384, "{}", taken_in(&text));
    }

    /// What `COMPONENTS OF` copies is priced at what it takes: of a member
    /// `INTEGER (0..255) DEFAULT 0`, three parts at the worst case of 1.5
    /// KB each, so that 3500 types of COMPONENTS OF a type of a hundred of
    /// them, which 2.0.0-rc8 compiled in 1725 MB and this compiles in
    /// about 500 MB, were refused; and 4100 of a type of a hundred members
    /// of ten constraints `(1)`, the most of them that 2.0.0-rc8 compiled
    /// in 2 GiB, in 2024 MB (A3 of review 7). A hundredth of them, a
    /// hundred times, is under the limit.
    #[test]
    fn what_is_taken_in_is_priced_at_what_it_takes() {
        for (types, member) in [
            (35, "INTEGER (0..255) DEFAULT 0"),
            (41, "INTEGER (1) (1) (1) (1) (1) (1) (1) (1) (1) (1)"),
        ] {
            let members: Vec<String> = (0..100).map(|i| format!("f{i} {member}")).collect();
            let mut text = format!("W ::= SEQUENCE {{ {} }}\n", members.join(", "));

            for i in 0..types {
                text += &format!("A{i} ::= SEQUENCE {{ COMPONENTS OF W, z BOOLEAN }}\n");
            }

            let taken = taken_in(&text);

            assert!(taken * 100 < TAKEN_IN_BYTES, "{member}: {taken}");
        }
    }

    /// A default copied is priced at its size: one given a value of 10 000
    /// integers for a dummy value was one part, so that 200 types of
    /// `COMPONENTS OF` a type of it, of a value of 100 000 integers, met
    /// no limit and aborted out of memory (A4 of review 7).
    #[test]
    fn a_default_taken_in_is_priced_at_its_size() {
        let items: Vec<String> = (0..10_000).map(|i| i.to_string()).collect();
        let text = format!(
            "L ::= SEQUENCE OF INTEGER\nP {{L:v}} ::= SEQUENCE {{ a L DEFAULT v }}\n\
             W ::= P {{{{{}}}}}\nA0 ::= SEQUENCE {{ COMPONENTS OF W, z NULL }}\n\
             A1 ::= SEQUENCE {{ COMPONENTS OF W, z NULL }}",
            items.join(", ")
        );

        // Each integer is a value and a block of its digits, copied twice
        // and held once.
        assert!(taken_in(&text) >= 3 * 10_000 * 32, "{}", taken_in(&text));
    }

    /// Once a name is met twice in the members of a type, nothing more is
    /// taken in there: forty types that each take in two of the one before
    /// them at the top, which is an error (X.680 25.14), took in a number
    /// of members that doubled with each, more than there is memory for.
    #[test]
    fn nothing_more_is_taken_in_once_a_name_is_met_twice() {
        let mut text = String::from("A0 ::= SEQUENCE { a NULL }\n");

        for i in 1..40 {
            text += &format!(
                "A{i} ::= SEQUENCE {{ COMPONENTS OF A{}, COMPONENTS OF A{} }}\n",
                i - 1,
                i - 1
            );
        }

        // As 200 members of a kilobyte, each a block of the list it is in.
        assert!(taken_in(&text) < 200 * 1024, "{}", taken_in(&text));
    }

    /// The compact form made one assignment at a time is that of the whole
    /// specification, of every specification of the tests.
    #[test]
    fn the_compact_form_made_by_parts_is_that_of_the_whole() {
        let files = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/files");
        let mut tried = 0;

        for entry in std::fs::read_dir(files).unwrap() {
            let path = entry.unwrap().path();

            if path.extension().is_none_or(|e| e != "asn") {
                continue;
            }

            let input = crate::Input::Files {
                paths: vec![path.clone()],
                encoding: "utf-8".to_string(),
            };
            let Ok((tree, files)) = crate::parse_tree(&input) else {
                continue;
            };
            let mut compiler = Compiler {
                ends: Default::default(),
                written_defaults: std::cell::Cell::new(Some(crate::compile::WRITTEN_DEFAULTS)),
                taken_in: std::cell::Cell::new(0),
                copy_limit: TAKEN_IN_BYTES,
                shared_values: Default::default(),
                imprecise: Default::default(),
                modules: tree.modules,
                files,
                dropped_fields: Vec::new(),
            };

            if compiler.resolve().is_err() {
                continue;
            }

            assert_eq!(
                compiled_compact(compiler.modules.clone()),
                crate::compact::to_compact(&compiled_specification(compiler.modules)),
                "{path:?}"
            );
            tried += 1;
        }

        assert!(tried >= 30, "{tried}");
    }

    /// The fields an object class field has in a syntax tree only.
    #[test]
    fn a_compiled_field_has_no_class_name_optional_unique_or_default() {
        let mut modules = modules();
        let expected = crate::compact::to_compact(&compiled_specification(modules.clone()));
        let error = Value::Object(vec![ObjectField::new("&code".into(), Value::int(1))]);

        for class in modules[0].object_classes.iter_mut() {
            for field in class.fields.iter_mut() {
                field.optional = true;
                field.unique = true;
                field.default = Some(Value::Bool(false));

                if field.name == "&idempotent" {
                    field.class_name = Some("ERROR".into());
                    field.default = Some(error.clone());
                } else if field.name == "&Argument" {
                    field.default = Some(Value::Type(Box::new(Type::new(Body::Builtin(
                        "NULL".into(),
                    )))));
                }
            }
        }

        assert!(modules[0].object_classes.iter().all(|class| {
            class
                .fields
                .iter()
                .all(|field| field.optional && field.unique && field.default.is_some())
        }));

        let compiled = compiled_specification(modules);
        let classes = compiled["modules"][0]["object_classes"].as_array().unwrap();

        assert_eq!(classes.len(), 2);

        for class in classes {
            for field in class["fields"].as_array().unwrap() {
                let field = field.as_object().unwrap();

                // The readable form has a boolean also when it is false.
                assert!(!field.contains_key("class_name"), "{field:?}");
                assert!(!field.contains_key("default"), "{field:?}");
                assert_eq!(field["optional"], Json::Bool(false));
                assert_eq!(field["unique"], Json::Bool(false));
            }
        }

        assert_eq!(crate::compact::to_compact(&compiled), expected);
    }
}
