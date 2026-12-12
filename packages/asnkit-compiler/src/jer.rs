// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The JER encoding instructions of X.697: which are assigned to each
//! type (clauses 10 to 13), which are final, whether those are valid
//! (clauses 14 to 19), and what a compiled specification has of them.
//!
//! The instructions are assigned to the types as written, before the
//! compiler copies and changes them (`assign_jer_instructions()`): each
//! type is given the list of them in the order they are assigned. Once
//! the types are resolved, the final instructions of each are worked out
//! of it and of those of the type a reference is to, checked, and written
//! (`finish_jer_instructions()`).

use super::{CompileResult, Compiler, is_object_class_type_name};
use crate::ast::{
    Body, Constraint, Element, ElementSet, EnumItem, Import, JerCategory, JerFinal, JerInstruction,
    JerTarget, Member, MemberItem, NewName, TargetedInstruction, Type, Value,
};
use std::collections::{HashMap, HashSet};

/// The kinds of JSON values a type is written as, as bits, as a compiled
/// specification has them for UNWRAPPED (X.697 19.2.2).
const NULL: u8 = 1;
const BOOLEAN: u8 = 2;
const NUMBER: u8 = 4;
const STRING: u8 = 8;
const ARRAY: u8 = 16;
const OBJECT: u8 = 32;
/// An open type, or what the compiler does not know the JSON of, which
/// is never in a compiled specification.
const OPEN: u8 = 64;

/// The values of a REAL that the JER-visible constraints tell apart
/// (X.697 7.2, 23): plus and minus zero, the infinities, NaN, and the
/// other numbers of base 2 and of base 10.
const PLUS_ZERO: u8 = 1;
const MINUS_ZERO: u8 = 2;
const PLUS_INFINITY: u8 = 4;
const MINUS_INFINITY: u8 = 8;
const NOT_A_NUMBER: u8 = 16;
const BASE_2: u8 = 32;
const BASE_10: u8 = 64;
const ALL_REALS: u8 = 127;

/// The instruction as written, in a message.
fn written(instruction: &JerInstruction) -> String {
    let new_name = |name: &NewName| match name {
        NewName::Text(text) => format!("\"{}\"", text.replace('"', "\"\"")),
        NewName::Keyword(keyword) => keyword.clone(),
    };
    let mut out = String::new();

    if instruction.negated {
        out.push_str("NOT ");
    }

    out.push_str(instruction.category.keyword());

    if let Some(name) = &instruction.name {
        out.push_str(" AS ");
        out.push_str(&new_name(name));
    }

    for (index, change) in instruction.changes.iter().enumerate() {
        out.push_str(if index == 0 { " " } else { ", " });
        out.push_str(change.identifier.as_deref().unwrap_or("ALL"));
        out.push_str(" AS ");
        out.push_str(&new_name(&change.to));
    }

    out
}

/// What a keyword of NAME or TEXT makes of an identifier (X.697 16.1.5).
fn apply_keyword(keyword: &str, identifier: &str) -> String {
    // Each letter after a hyphen in upper case, and the hyphens left out.
    let camel = |text: &str| {
        let mut out = String::new();
        let mut upper = false;

        for c in text.chars() {
            match c {
                '-' => upper = true,
                c if upper => {
                    out.extend(c.to_uppercase());
                    upper = false;
                }
                c => out.push(c),
            }
        }

        out
    };
    let first = |text: &str, upper: bool| {
        let mut chars = text.chars();

        match chars.next() {
            Some(c) if upper => c.to_uppercase().chain(chars).collect(),
            Some(c) => c.to_lowercase().chain(chars).collect(),
            None => String::new(),
        }
    };

    match keyword {
        "CAPITALIZED" => first(identifier, true),
        "UNCAPITALIZED" => first(identifier, false),
        "UPPERCASED" => identifier.to_uppercase(),
        "LOWERCASED" => identifier.to_lowercase(),
        "UPPERCAMELCASED" => first(&camel(identifier), true),
        "LOWERCAMELCASED" => camel(identifier),
        _ => identifier.to_string(),
    }
}

fn new_name_of(name: &NewName, identifier: &str) -> String {
    match name {
        NewName::Text(text) => text.clone(),
        NewName::Keyword(keyword) => apply_keyword(keyword, identifier),
    }
}

/// The built-in type a target names that `type_` is written as, if any
/// (X.697 12.3).
fn builtin_target(type_: &Type) -> Option<&'static str> {
    match &type_.body {
        Body::Choice(_) => Some("CHOICE"),
        Body::Enumerated(_) => Some("ENUMERATED"),
        Body::Builtin(name) if name == "OCTET STRING" => Some("OCTET STRING"),
        Body::Sequence(_) => Some("SEQUENCE"),
        Body::SetOf(..) => Some("SET OF"),
        _ => None,
    }
}

/// What the instructions of a module are assigned with.
struct Assigning<'a> {
    control: &'a [TargetedInstruction],
    imports: &'a [Import],
    defined: HashSet<String>,
}

impl Assigning<'_> {
    /// The module a reference is imported from, if it is a reference to a
    /// type that is imported (X.697 12.4.3).
    fn imported_from(&self, type_: &Type) -> Option<&str> {
        let Body::Referenced(name) = &type_.body else {
            return None;
        };

        if type_.common.module_name.is_some()
            || is_object_class_type_name(name)
            || self.defined.contains(name)
        {
            return None;
        }

        self.imports
            .iter()
            .find(|import| {
                import
                    .symbols
                    .iter()
                    .any(|symbol| symbol.trim_end_matches("{}") == name)
            })
            .map(|import| import.module.as_str())
    }

    /// Gives `type_` and the types in it the instructions assigned to
    /// them, in the order they are (X.697 13.1).
    fn assign(&self, type_: &mut Type, top: bool) {
        let mut assigned = Vec::new();

        if let Some(from) = self.imported_from(type_) {
            for targeted in self.control {
                if targeted.targets.iter().any(
                    |target| matches!(target, JerTarget::ImportsFrom(module) if module == from),
                ) {
                    assigned.push(targeted.instruction.clone());
                }
            }
        }

        let builtin = builtin_target(type_);

        for targeted in self.control {
            if targeted.targets.iter().any(|target| match target {
                JerTarget::All => top,
                JerTarget::Builtin(name) => builtin == Some(name.as_str()),
                JerTarget::ImportsFrom(_) => false,
            }) {
                assigned.push(targeted.instruction.clone());
            }
        }

        if let Some(encoding) = &type_.common.encoding {
            assigned.extend(encoding.prefixes.iter().rev().cloned());
        }

        if !assigned.is_empty() {
            type_.common.encoding_mut().assigned = assigned;
        }

        // The types given as actual parameters are written in the module
        // too.
        for parameter in type_.common.actual_parameters.iter_mut().flatten() {
            if let Value::Type(given) = parameter {
                self.assign(given, false);
            }
        }

        match &mut type_.body {
            Body::Sequence(members) | Body::Set(members) | Body::Choice(members) => {
                for item in members.iter_mut() {
                    match item {
                        MemberItem::Member(member) => self.assign(&mut member.type_, false),
                        MemberItem::Group(group) => {
                            for inner in group.iter_mut() {
                                if let MemberItem::Member(member) = inner {
                                    self.assign(&mut member.type_, false);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => self.assign(element, false),
            _ => {}
        }
    }
}

/// The final instruction of each category of a type, if it has one.
#[derive(Debug, Clone, Default, PartialEq)]
struct Finals([Option<JerInstruction>; 6]);

impl Finals {
    fn index(category: JerCategory) -> usize {
        match category {
            JerCategory::Array => 0,
            JerCategory::Base64 => 1,
            JerCategory::Name => 2,
            JerCategory::Object => 3,
            JerCategory::Text => 4,
            JerCategory::Unwrapped => 5,
        }
    }

    fn get(&self, category: JerCategory) -> Option<&JerInstruction> {
        self.0[Finals::index(category)].as_ref()
    }

    fn has(&self, category: JerCategory) -> bool {
        self.get(category).is_some()
    }

    /// Assigns an instruction (X.697 13.2, 13.3).
    fn assign(&mut self, instruction: &JerInstruction) {
        self.0[Finals::index(instruction.category)] =
            (!instruction.negated).then(|| instruction.clone());
    }
}

/// A member a type is the type of.
struct MemberOf<'a> {
    member: &'a Member,
    /// Whether it is an extension addition, or in a group of them.
    addition: bool,
}

/// A type of the specification, as `finish_jer_instructions()` finds it.
struct Node<'a> {
    type_: &'a Type,
    /// The module its names are looked up in.
    module: usize,
    /// The module of the assignment it is in.
    home: usize,
    /// The name of the assignment it is in, and its path in it.
    path: String,
    member: Option<MemberOf<'a>>,
    /// The types of its members or its elements.
    children: Vec<usize>,
    /// Whether it has an extension marker.
    extensible: bool,
    /// The type its reference is to, if it is a reference that is found.
    target: Option<usize>,
}

/// All the types of the specification, of which each type assignment
/// is its type and the types in it, in order.
struct Nodes<'a> {
    nodes: Vec<Node<'a>>,
    /// The type of each type assignment, by module and name.
    tops: HashMap<(usize, &'a str), usize>,
}

impl<'a> Nodes<'a> {
    fn add(
        &mut self,
        compiler: &Compiler,
        type_: &'a Type,
        (module, home): (usize, usize),
        path: String,
        member: Option<MemberOf<'a>>,
    ) -> usize {
        let module = context(compiler, type_, module);
        let at = self.nodes.len();

        self.nodes.push(Node {
            type_,
            module,
            home,
            path: path.clone(),
            member,
            children: Vec::new(),
            extensible: false,
            target: None,
        });

        let mut children = Vec::new();
        let mut extensible = false;

        match &type_.body {
            Body::Sequence(members) | Body::Set(members) | Body::Choice(members) => {
                let mut markers = 0;

                for item in members {
                    match item {
                        MemberItem::Member(member) => {
                            let of = MemberOf {
                                member,
                                addition: markers == 1,
                            };

                            children.push(self.add(
                                compiler,
                                &member.type_,
                                (module, home),
                                format!("{path}.{}", member.name),
                                Some(of),
                            ));
                        }
                        MemberItem::Group(group) => {
                            for inner in group {
                                if let MemberItem::Member(member) = inner {
                                    let of = MemberOf {
                                        member,
                                        addition: true,
                                    };

                                    children.push(self.add(
                                        compiler,
                                        &member.type_,
                                        (module, home),
                                        format!("{path}.{}", member.name),
                                        Some(of),
                                    ));
                                }
                            }
                        }
                        MemberItem::ExtensionMarker => {
                            markers += 1;
                            extensible = true;
                        }
                        MemberItem::ComponentsOf(_) => {}
                    }
                }
            }
            Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
                children.push(self.add(
                    compiler,
                    element,
                    (module, home),
                    format!("{path}[]"),
                    None,
                ));
            }
            _ => {}
        }

        self.nodes[at].children = children;
        self.nodes[at].extensible = extensible;

        at
    }
}

/// What `finish_jer_instructions()` works out.
struct Finishing<'a> {
    compiler: &'a Compiler,
    nodes: Nodes<'a>,
    finals: Vec<Option<Finals>>,
    /// The kinds of JSON values the alternatives of each CHOICE that is
    /// UNWRAPPED are written as, all together, by the CHOICE.
    unwrapped: HashMap<usize, u8>,
}

impl<'a> Finishing<'a> {
    fn node(&self, at: usize) -> &Node<'a> {
        &self.nodes.nodes[at]
    }

    /// The final instructions of a type (X.697 13): those of the type a
    /// reference is to but NAME (9.9), changed by those assigned to it.
    fn finals(&mut self, at: usize, depth: usize) -> Finals {
        if let Some(finals) = &self.finals[at] {
            return finals.clone();
        }

        let mut finals = match self.node(at).target {
            Some(target) if depth < crate::grammar::DEPTH => {
                let mut finals = self.finals(target, depth + 1);

                finals.0[Finals::index(JerCategory::Name)] = None;
                finals
            }
            _ => Finals::default(),
        };

        for instruction in self.node(at).type_.common.jer_assigned() {
            finals.assign(instruction);
        }

        self.finals[at] = Some(finals.clone());

        finals
    }

    /// The type a type is, past references, if it is found.
    fn underlying(&self, at: usize) -> Option<usize> {
        let mut at = at;

        for _ in 0..crate::grammar::DEPTH {
            match &self.node(at).type_.body {
                Body::Referenced(_) => at = self.node(at).target?,
                _ => return Some(at),
            }
        }

        None
    }

    /// The kinds of JSON values a type is written as (X.697 19.2.2).
    fn kinds(&self, at: usize) -> u8 {
        let Some(underlying) = self.underlying(at) else {
            return OPEN;
        };
        let finals = self.finals[at].as_ref().cloned().unwrap_or_default();

        match &self.node(underlying).type_.body {
            Body::Choice(_) if finals.has(JerCategory::Unwrapped) => {
                self.unwrapped.get(&underlying).copied().unwrap_or(0)
            }
            Body::Choice(_) | Body::Set(_) => OBJECT,
            Body::Sequence(_) if finals.has(JerCategory::Array) => ARRAY,
            Body::Sequence(_) => OBJECT,
            Body::SequenceOf(..) => ARRAY,
            Body::SetOf(..) if finals.has(JerCategory::Object) => OBJECT,
            Body::SetOf(..) => ARRAY,
            Body::Integer(_) => NUMBER,
            Body::Enumerated(_) => STRING,
            Body::BitString(_) => self.bit_string_kinds(at),
            Body::AnyDefinedBy(..) => OPEN,
            Body::Referenced(_) => OPEN,
            Body::Builtin(name) => match name.as_str() {
                "BOOLEAN" => BOOLEAN,
                "NULL" => NULL,
                "INTEGER" => NUMBER,
                "REAL" => self.real_kinds(at),
                "BIT STRING" => self.bit_string_kinds(at),
                "ENUMERATED" => STRING,
                "EXTERNAL" | "EMBEDDED PDV" | "CHARACTER STRING" => OBJECT,
                "ANY" => OPEN,
                _ => STRING,
            },
        }
    }

    /// A BIT STRING is a string if it has one size, and else an object
    /// (X.697 24), of the size the runtimes find in the effective
    /// constraints of a compiled specification.
    fn bit_string_kinds(&self, at: usize) -> u8 {
        let mut at = at;

        for _ in 0..crate::grammar::DEPTH {
            let node = self.node(at);

            if let Some(size) = &node.type_.common.size {
                return match fixed(size) {
                    true => STRING,
                    false => OBJECT,
                };
            }

            match node.target {
                Some(target) => at = target,
                None => break,
            }
        }

        OBJECT
    }

    /// A REAL is a number, and a string if it may be minus zero, an
    /// infinity or NaN, of what its JER-visible constraints tell (X.697
    /// 7.2, 23). The runtimes never write the object of 23.4.
    fn real_kinds(&self, at: usize) -> u8 {
        let node = self.node(at);
        let classes = self.compiler.real_classes(node.type_, node.module, 0);
        let mut kinds = 0;

        if classes & (MINUS_ZERO | PLUS_INFINITY | MINUS_INFINITY | NOT_A_NUMBER) != 0 {
            kinds |= STRING;
        }

        if classes & (PLUS_ZERO | BASE_2 | BASE_10) != 0 {
            kinds |= NUMBER;
        }

        kinds
    }

    /// Whether a type is a REAL, past references.
    fn is_real(&self, at: usize) -> bool {
        self.underlying(at).is_some_and(
            |at| matches!(&self.node(at).type_.body, Body::Builtin(name) if name == "REAL"),
        )
    }

    /// Works out the kinds of the alternatives of the CHOICEs that are
    /// UNWRAPPED, which may be such CHOICEs themselves: the least that
    /// they come to, from none.
    fn work_out_unwrapped(&mut self) {
        let choices: Vec<usize> = (0..self.nodes.nodes.len())
            .filter(|at| {
                self.finals[*at]
                    .as_ref()
                    .is_some_and(|finals| finals.has(JerCategory::Unwrapped))
            })
            .filter_map(|at| self.underlying(at))
            .filter(|at| matches!(self.node(*at).type_.body, Body::Choice(_)))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        for choice in &choices {
            self.unwrapped.insert(*choice, 0);
        }

        loop {
            let mut changed = false;

            for choice in &choices {
                let kinds = self
                    .node(*choice)
                    .children
                    .iter()
                    .fold(0, |kinds, child| kinds | self.kinds(*child));

                if self.unwrapped[choice] != kinds {
                    self.unwrapped.insert(*choice, kinds);
                    changed = true;
                }
            }

            if !changed {
                break;
            }
        }
    }

    /// The name of the member of a type in JSON (X.697 16, 27.3.2, 31.3.2).
    fn member_name(&self, at: usize) -> Option<String> {
        let member = self.node(at).member.as_ref()?;
        let finals = self.finals[at].as_ref()?;

        Some(match finals.get(JerCategory::Name) {
            Some(JerInstruction {
                name: Some(name), ..
            }) => new_name_of(name, &member.member.name),
            _ => member.member.name.clone(),
        })
    }

    /// What the items of an enumeration are written as with an instruction
    /// TEXT, in their order (X.697 18.1.4, 18.1.5).
    fn texts(&self, enumeration: &[EnumItem], text: &JerInstruction) -> Vec<String> {
        let all = text
            .changes
            .iter()
            .find(|change| change.identifier.is_none());

        enumeration
            .iter()
            .filter_map(|item| match item {
                EnumItem::Number(number) => Some(&number.name),
                EnumItem::ExtensionMarker => None,
            })
            .map(|name| {
                match text
                    .changes
                    .iter()
                    .find(|change| change.identifier.as_deref() == Some(name))
                    .or(all)
                {
                    Some(change) => new_name_of(&change.to, name),
                    None => name.clone(),
                }
            })
            .collect()
    }

    /// The final instructions of a type as a compiled specification has
    /// them, of which `name` is that of a member.
    fn compiled(&self, at: usize, name: bool) -> JerFinal {
        let finals = self.finals[at].as_ref().cloned().unwrap_or_default();
        let underlying = self.underlying(at);
        let body = underlying.map(|at| &self.node(at).type_.body);

        JerFinal {
            unwrapped: match (finals.has(JerCategory::Unwrapped), underlying) {
                (true, Some(choice)) => Some(
                    self.node(choice)
                        .children
                        .iter()
                        .map(|child| self.kinds(*child) & !OPEN)
                        .collect(),
                ),
                _ => None,
            },
            object: finals.has(JerCategory::Object),
            array: finals.has(JerCategory::Array),
            base64: finals.has(JerCategory::Base64),
            name: match name && finals.has(JerCategory::Name) {
                true => self.member_name(at),
                false => None,
            },
            text: match (finals.get(JerCategory::Text), body) {
                (Some(text), Some(Body::Enumerated(items))) => Some(self.texts(items, text)),
                _ => None,
            },
        }
    }

    // The checks of the final instructions.

    fn error(&self, at: usize, instruction: &JerInstruction, why: &str) -> String {
        let node = self.node(at);

        format!(
            "Type '{}' in module '{}' has the JER encoding instruction '{}', {why}{}.",
            node.path,
            self.compiler.modules[node.home].name,
            written(instruction),
            self.compiler.place(instruction.location)
        )
    }

    fn body_of(&self, at: usize) -> Option<&'a Body> {
        self.underlying(at)
            .map(|at| &self.nodes.nodes[at].type_.body)
    }

    fn is_extensible_unwrapped(&self, at: usize) -> bool {
        let finals = self.finals[at].as_ref().cloned().unwrap_or_default();

        finals.has(JerCategory::Unwrapped)
            && self
                .underlying(at)
                .is_some_and(|choice| self.node(choice).extensible)
    }

    /// Whether a member may be given as null for not being there (X.697
    /// 27.3.4), or left out of an array (14.2): if its type is not an open
    /// type, an extensible CHOICE that is UNWRAPPED, nor a type written as
    /// null.
    fn null_is_absence(&self, at: usize) -> bool {
        self.kinds(at) & (NULL | OPEN) == 0 && !self.is_extensible_unwrapped(at)
    }

    fn check(&self, at: usize) -> CompileResult<()> {
        let Some(finals) = self.finals[at].clone() else {
            return Ok(());
        };
        let body = self.body_of(at);

        if let Some(array) = finals.get(JerCategory::Array) {
            let Some(Body::Sequence(_)) = body else {
                return Err(self.error(at, array, "which only a SEQUENCE may have (X.697 14.2)"));
            };
            let sequence = self.underlying(at).unwrap_or(at);

            for child in &self.node(sequence).children {
                let member = self
                    .node(*child)
                    .member
                    .as_ref()
                    .map(|of| (of.member, of.addition));

                if let Some((member, addition)) = member
                    && (member.optional || member.default.is_some() || addition)
                    && !self.null_is_absence(*child)
                {
                    return Err(self.error(
                        at,
                        array,
                        &format!(
                            "and its member '{}', which may not be there, is of an open type, \
                             of an extensible CHOICE that is UNWRAPPED or of a type written as \
                             null, which it may not be (X.697 14.2)",
                            member.name
                        ),
                    ));
                }
            }
        }

        if let Some(base64) = finals.get(JerCategory::Base64)
            && !matches!(body, Some(Body::Builtin(name)) if name == "OCTET STRING")
        {
            return Err(self.error(
                at,
                base64,
                "which only an OCTET STRING may have (X.697 15.2)",
            ));
        }

        if let Some(object) = finals.get(JerCategory::Object) {
            self.check_object(at, object, body)?;
        }

        if let Some(text) = finals.get(JerCategory::Text) {
            self.check_text(at, text, body)?;
        }

        if let Some(unwrapped) = finals.get(JerCategory::Unwrapped) {
            self.check_unwrapped(at, unwrapped, body)?;
        }

        Ok(())
    }

    fn check_object(
        &self,
        at: usize,
        object: &JerInstruction,
        body: Option<&Body>,
    ) -> CompileResult<()> {
        let why = "which only a SET OF may have of which the type of the items is a SEQUENCE of \
                   two members, neither OPTIONAL nor DEFAULT, with no extension marker, of \
                   which the first is of an ENUMERATED or of one of IA5String, ISO646String, \
                   VisibleString, NumericString, PrintableString, BMPString, UniversalString \
                   and UTF8String (X.697 17.2)";
        let Some(Body::SetOf(..)) = body else {
            return Err(self.error(at, object, why));
        };
        let set_of = self.underlying(at).unwrap_or(at);
        let element = self.node(set_of).children[0];
        let Some(sequence) = self.underlying(element) else {
            return Err(self.error(at, object, why));
        };
        let node = self.node(sequence);
        let Body::Sequence(items) = &node.type_.body else {
            return Err(self.error(at, object, why));
        };
        let members_only = items
            .iter()
            .all(|item| matches!(item, MemberItem::Member(_)));

        if !members_only || node.children.len() != 2 {
            return Err(self.error(at, object, why));
        }

        for child in &node.children {
            let member = self.node(*child).member.as_ref().map(|of| of.member);

            if member.is_some_and(|member| member.optional || member.default.is_some()) {
                return Err(self.error(at, object, why));
            }
        }

        let key = match self.body_of(node.children[0]) {
            Some(Body::Enumerated(_)) => true,
            Some(Body::Builtin(name)) => matches!(
                name.as_str(),
                "IA5String"
                    | "ISO646String"
                    | "VisibleString"
                    | "NumericString"
                    | "PrintableString"
                    | "BMPString"
                    | "UniversalString"
                    | "UTF8String"
            ),
            _ => false,
        };

        match key {
            true => Ok(()),
            false => Err(self.error(at, object, why)),
        }
    }

    fn check_text(
        &self,
        at: usize,
        text: &JerInstruction,
        body: Option<&Body>,
    ) -> CompileResult<()> {
        let Some(Body::Enumerated(items)) = body else {
            return Err(self.error(at, text, "which only an ENUMERATED may have (X.697 18.2.1)"));
        };
        let names: Vec<&str> = items
            .iter()
            .filter_map(|item| match item {
                EnumItem::Number(number) => Some(number.name.as_str()),
                EnumItem::ExtensionMarker => None,
            })
            .collect();
        let mut seen = HashSet::new();

        for change in &text.changes {
            match &change.identifier {
                Some(name) if !names.contains(&name.as_str()) => {
                    return Err(self.error(
                        at,
                        text,
                        &format!("and the ENUMERATED has no item '{name}' (X.697 18.2.2)"),
                    ));
                }
                None if matches!(change.to, NewName::Text(_)) => {
                    return Err(self.error(
                        at,
                        text,
                        "of which ALL is given a text, and not a keyword (X.697 18.2.2)",
                    ));
                }
                _ => {}
            }

            if !seen.insert(change.identifier.clone()) {
                return Err(self.error(
                    at,
                    text,
                    &format!(
                        "which names '{}' twice (X.697 18.2.2)",
                        change.identifier.as_deref().unwrap_or("ALL")
                    ),
                ));
            }
        }

        let mut texts = HashSet::new();

        for value in self.texts(items, text) {
            if !texts.insert(value.clone()) {
                return Err(self.error(
                    at,
                    text,
                    &format!("which writes two items as \"{value}\" (X.697 18.2.3)"),
                ));
            }
        }

        Ok(())
    }

    fn check_unwrapped(
        &self,
        at: usize,
        unwrapped: &JerInstruction,
        body: Option<&Body>,
    ) -> CompileResult<()> {
        let Some(Body::Choice(_)) = body else {
            return Err(self.error(at, unwrapped, "which only a CHOICE may have (X.697 19.1.2)"));
        };
        let choice = self.underlying(at).unwrap_or(at);
        let alternatives = &self.node(choice).children;
        let name = |child: usize| {
            self.node(child)
                .member
                .as_ref()
                .map(|of| of.member.name.clone())
                .unwrap_or_default()
        };

        for child in alternatives {
            if self.kinds(*child) & OPEN != 0 || self.is_extensible_unwrapped(*child) {
                return Err(self.error(
                    at,
                    unwrapped,
                    &format!(
                        "and its alternative '{}' is of an open type or of an extensible CHOICE \
                         that is UNWRAPPED, which it may not be (X.697 19.2.4)",
                        name(*child)
                    ),
                ));
            }
        }

        for (kind, what) in [
            (NULL, "null"),
            (BOOLEAN, "a boolean"),
            (NUMBER, "a number"),
            (STRING, "a string"),
            (ARRAY, "an array"),
        ] {
            let of: Vec<usize> = alternatives
                .iter()
                .copied()
                .filter(|child| self.kinds(*child) & kind != 0)
                .collect();

            if let [first, second, ..] = of.as_slice() {
                // A REAL that is a string for its special values may be
                // made a number only.
                let real = [*first, *second]
                    .into_iter()
                    .find(|child| kind == STRING && self.is_real(*child));
                let hint = match real {
                    Some(child) => format!(
                        "; '{}' is a REAL, which is written as a string for minus zero, the \
                         infinities and NaN unless its JER-visible constraints leave them out, \
                         as those of REAL (0 | WITH COMPONENTS {{..., base (10)}}) do; a value \
                         range of a REAL, what follows EXCEPT and a constraint with an extension \
                         marker are not JER-visible (X.697 7.2, 23.2)",
                        name(child)
                    ),
                    None => String::new(),
                };

                return Err(self.error(
                    at,
                    unwrapped,
                    &format!(
                        "and its alternatives '{}' and '{}' may both be written as {what}, \
                         which only one may be (X.697 19.2.2){hint}",
                        name(*first),
                        name(*second)
                    ),
                ));
            }
        }

        let objects: Vec<usize> = alternatives
            .iter()
            .copied()
            .filter(|child| self.kinds(*child) & OBJECT != 0)
            .collect();

        if objects.len() < 2 {
            return Ok(());
        }

        // The names of the members of each, and those that must be there.
        let mut members = Vec::new();

        for child in &objects {
            let sequence = self.underlying(*child);
            let node = sequence.map(|at| self.node(at));
            let fit = node.is_some_and(|node| {
                matches!(node.type_.body, Body::Sequence(_) | Body::Set(_)) && !node.extensible
            });

            if !fit {
                return Err(self.error(
                    at,
                    unwrapped,
                    &format!(
                        "and its alternative '{}' is written as an object, as another is, but \
                         is not a SEQUENCE or a SET with no extension marker, which it must then \
                         be (X.697 19.2.3)",
                        name(*child)
                    ),
                ));
            }

            let node = node.unwrap();
            let all: HashSet<String> = node
                .children
                .iter()
                .filter_map(|member| self.member_name(*member).or_else(|| Some(name(*member))))
                .collect();
            let required: HashSet<String> = node
                .children
                .iter()
                .filter(|member| {
                    self.node(**member)
                        .member
                        .as_ref()
                        .is_some_and(|of| !of.member.optional && of.member.default.is_none())
                })
                .filter_map(|member| self.member_name(*member).or_else(|| Some(name(*member))))
                .collect();

            members.push((*child, all, required));
        }

        for (index, (a, a_all, a_required)) in members.iter().enumerate() {
            for (b, b_all, b_required) in &members[index + 1..] {
                let told = a_required.iter().any(|name| !b_all.contains(name))
                    || b_required.iter().any(|name| !a_all.contains(name));

                if !told {
                    return Err(self.error(
                        at,
                        unwrapped,
                        &format!(
                            "and its alternatives '{}' and '{}' are written as objects that are \
                             not told apart: neither has a member that must be there of a name \
                             the other has no member of (X.697 19.2.3)",
                            name(*a),
                            name(*b)
                        ),
                    ));
                }
            }
        }

        Ok(())
    }

    /// The names of the members of a SEQUENCE, a SET or a CHOICE are
    /// different (X.697 16.2).
    fn check_names(&self, at: usize) -> CompileResult<()> {
        let node = self.node(at);

        if !matches!(
            node.type_.body,
            Body::Sequence(_) | Body::Set(_) | Body::Choice(_)
        ) {
            return Ok(());
        }

        let mut seen: HashMap<String, usize> = HashMap::new();

        for child in &node.children {
            let renamed = self.finals[*child]
                .as_ref()
                .and_then(|finals| finals.get(JerCategory::Name));
            let Some(name) = self.member_name(*child) else {
                continue;
            };

            if let Some(other) = seen.insert(name.clone(), *child) {
                let instruction = renamed.or_else(|| {
                    self.finals[other]
                        .as_ref()
                        .and_then(|finals| finals.get(JerCategory::Name))
                });

                if let Some(instruction) = instruction {
                    return Err(self.error(
                        *child,
                        instruction,
                        &format!(
                            "and two members of the type it is a member of are then named \
                             \"{name}\" in JSON, which they may not be (X.697 16.2)"
                        ),
                    ));
                }
            }
        }

        Ok(())
    }
}

/// Whether a size of a compiled specification has one value, as the
/// runtimes tell it: of its root, before an extension marker.
fn fixed(size: &[Value]) -> bool {
    let bound = |value: &Value| match value {
        Value::Number(number) => number.as_i64(),
        _ => None,
    };
    let mut lowest = None;
    let mut highest = None;
    let mut any = false;

    for value in size {
        let (lower, upper) = match value {
            Value::ExtensionMarker => break,
            Value::Range(lower, upper) => (bound(lower), bound(upper)),
            value => (bound(value), bound(value)),
        };
        let (Some(lower), Some(upper)) = (lower, upper) else {
            return false;
        };

        any = true;
        lowest = Some(lowest.map_or(lower, |lowest: i64| lowest.min(lower)));
        highest = Some(highest.map_or(upper, |highest: i64| highest.max(upper)));
    }

    any && lowest == highest
}

impl Compiler {
    /// Gives each type of the specification as written the JER encoding
    /// instructions assigned to it, in order (X.697 10 to 13.1), and
    /// checks the targets of those of the encoding control sections.
    pub(super) fn assign_jer_instructions(&mut self) -> CompileResult<()> {
        for module in 0..self.modules.len() {
            for targeted in &self.modules[module].encoding_control {
                for target in &targeted.targets {
                    if let JerTarget::ImportsFrom(from) = target
                        && !self.modules[module]
                            .imports
                            .iter()
                            .any(|import| &import.module == from)
                    {
                        return Err(format!(
                            "Module '{}' assigns the JER encoding instruction '{}' to the types \
                             it imports from module '{from}', which it imports none from (X.697 \
                             12.4.2){}.",
                            self.modules[module].name,
                            written(&targeted.instruction),
                            self.place(targeted.instruction.location)
                        ));
                    }
                }
            }

            let mut types = std::mem::take(&mut self.modules[module].types);
            let assigning = Assigning {
                control: &self.modules[module].encoding_control,
                imports: &self.modules[module].imports,
                defined: types
                    .iter()
                    .map(|assignment| assignment.name.clone())
                    .collect(),
            };

            for assignment in types.iter_mut() {
                assigning.assign(&mut assignment.type_, true);
            }

            self.modules[module].types = types;
        }

        Ok(())
    }

    /// Works out the final JER encoding instructions of each type, checks
    /// them, and gives each type those a compiled specification has
    /// (X.697 13, 14 to 19).
    pub(super) fn finish_jer_instructions(&mut self) -> CompileResult<()> {
        let assigned = self.modules.iter().any(|module| {
            module
                .types
                .iter()
                .any(|assignment| has_assigned(&assignment.type_))
        });

        if !assigned {
            return Ok(());
        }

        let mut compiled: Vec<Option<Box<JerFinal>>> = Vec::new();

        {
            let mut nodes = Nodes {
                nodes: Vec::new(),
                tops: HashMap::new(),
            };

            for (module, assignments) in self.modules.iter().enumerate() {
                for assignment in &assignments.types {
                    let top = nodes.add(
                        self,
                        &assignment.type_,
                        (module, module),
                        assignment.name.clone(),
                        None,
                    );

                    nodes.tops.insert((module, assignment.name.as_str()), top);
                }
            }

            for at in 0..nodes.nodes.len() {
                let node = &nodes.nodes[at];

                if let Body::Referenced(name) = &node.type_.body
                    && !is_object_class_type_name(name)
                    && let Ok((m, t)) = self.lookup_type(name, node.module)
                {
                    let name = self.modules[m].types[t].name.as_str();
                    let target = nodes.tops.get(&(m, name)).copied();

                    nodes.nodes[at].target = target;
                }
            }

            let count = nodes.nodes.len();
            let mut finishing = Finishing {
                compiler: self,
                nodes,
                finals: vec![None; count],
                unwrapped: HashMap::new(),
            };

            for at in 0..count {
                finishing.finals(at, 0);
            }

            finishing.work_out_unwrapped();

            for at in 0..count {
                finishing.check(at)?;
                finishing.check_names(at)?;
            }

            for at in 0..count {
                let node = finishing.node(at);
                let own = finishing.compiled(at, node.member.is_some());
                let inherited = match (&node.type_.body, node.target) {
                    (Body::Referenced(_), Some(target)) => finishing.compiled(target, false),
                    _ => JerFinal::default(),
                };

                compiled.push((own != inherited).then(|| Box::new(own)));
            }
        }

        let mut compiled = compiled.into_iter();

        for module in self.modules.iter_mut() {
            for assignment in module.types.iter_mut() {
                write_compiled(&mut assignment.type_, &mut compiled);
            }
        }

        Ok(())
    }

    /// The values of a REAL its JER-visible constraints permit, and those of
    /// the types it refers to (X.697 7.2).
    fn real_classes(&self, type_: &Type, module: usize, depth: usize) -> u8 {
        if depth > crate::grammar::DEPTH {
            return ALL_REALS;
        }

        let module = context(self, type_, module);
        let mut classes = ALL_REALS;

        for constraint in type_.common.constraints.iter().flatten() {
            // Only the root of one that is not extensible, which has
            // single values, is visible (7.2.1, 7.2.3).
            if let Constraint::ElementSetSpecs {
                root,
                extensible: false,
                ..
            } = constraint
                && let Some(visible) = self.real_set_classes(root, module, depth)
            {
                classes &= visible;
            }
        }

        if let Body::Referenced(name) = &type_.body
            && let Ok((m, t)) = self.lookup_type(name, module)
        {
            classes &= self.real_classes(&self.modules[m].types[t].type_, m, depth + 1);
        }

        classes
    }

    /// The values of a REAL a set of a constraint permits, if it is
    /// JER-visible (X.697 7.2.2 to 7.2.6).
    fn real_set_classes(&self, set: &ElementSet, module: usize, depth: usize) -> Option<u8> {
        match set {
            // A union with a part that is not visible is not (7.2.5).
            ElementSet::Union(parts) => parts.iter().try_fold(0, |classes, part| {
                Some(classes | self.real_set_classes(part, module, depth)?)
            }),
            // An intersection is of its visible parts (7.2.4).
            ElementSet::Intersection(parts) => parts
                .iter()
                .filter_map(|part| self.real_set_classes(part, module, depth))
                .reduce(|a, b| a & b),
            // EXCEPT is ignored (7.2.6).
            ElementSet::Except(set, _) => self.real_set_classes(set, module, depth),
            ElementSet::All(_) => None,
            ElementSet::Element(Element::Value(value)) => self.real_value_class(value, module),
            ElementSet::Element(Element::ContainedSubtype { type_, .. }) => {
                Some(self.real_classes(type_, module, depth + 1))
            }
            ElementSet::Element(Element::InnerTypes { components, .. }) => {
                let base = components
                    .iter()
                    .find(|component| component.name == "base")?;
                let mut bases = None;

                for constraint in base.constraints.iter().flatten() {
                    if let Constraint::ElementSetSpecs {
                        root,
                        extensible: false,
                        ..
                    } = constraint
                        && let Some(found) = self.base_values(root, module)
                    {
                        bases = Some(bases.map_or(found, |bases: u8| bases & found));
                    }
                }

                bases
            }
            _ => None,
        }
    }

    /// The bases a constraint on the base of a REAL permits, of 2 and 10,
    /// which are all it may be (X.680 21.5 NOTE 2), if it is JER-visible:
    /// single values and value ranges, and their unions and intersections
    /// (X.697 7.2.1 c, d), with what follows EXCEPT ignored (7.2.6).
    fn base_values(&self, set: &ElementSet, module: usize) -> Option<u8> {
        let bases = |permits: &dyn Fn(i64) -> bool| {
            (if permits(2) { BASE_2 } else { 0 }) | (if permits(10) { BASE_10 } else { 0 })
        };

        match set {
            ElementSet::Union(parts) => parts.iter().try_fold(0, |bases, part| {
                Some(bases | self.base_values(part, module)?)
            }),
            ElementSet::Intersection(parts) => parts
                .iter()
                .filter_map(|part| self.base_values(part, module))
                .reduce(|a, b| a & b),
            ElementSet::Except(set, _) => self.base_values(set, module),
            ElementSet::Element(Element::Value(Value::Range(lower, upper))) => {
                let lower = self.base_end(lower, module)?;
                let upper = self.base_end(upper, module)?;

                Some(bases(&|base| {
                    lower.is_none_or(|(end, open)| base > end || (!open && base == end))
                        && upper.is_none_or(|(end, open)| base < end || (!open && base == end))
                }))
            }
            ElementSet::Element(Element::Value(value)) => {
                let (number, open) = self.base_end(value, module)??;

                (!open).then(|| bases(&|base| base == number))
            }
            _ => None,
        }
    }

    /// An end of a range of the base of a REAL, or a single value of it:
    /// the integer, and whether it is left out with `<`, or `None` for
    /// MIN and MAX; `None` if it is not an integer.
    fn base_end(&self, value: &Value, module: usize) -> Option<Option<(i64, bool)>> {
        match value {
            Value::Min | Value::Max => Some(None),
            Value::Excluded(inner) => match self.base_end(inner, module)? {
                Some((number, _)) => Some(Some((number, true))),
                None => Some(None),
            },
            Value::Number(number) => number.as_i64().map(|number| Some((number, false))),
            Value::Identifier(name) => match self.lookup_value(name, module) {
                Ok((value, m)) if !matches!(value, Value::Identifier(_)) => {
                    self.base_end(&value, m)
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// The value a single value of a REAL is, if it is one of those that
    /// are JER-visible: a zero, an infinity or NaN (X.697 7.2.2).
    fn real_value_class(&self, value: &Value, module: usize) -> Option<u8> {
        match value {
            Value::PlusInfinity => Some(PLUS_INFINITY),
            Value::MinusInfinity => Some(MINUS_INFINITY),
            Value::NotANumber => Some(NOT_A_NUMBER),
            Value::Number(number) => match number.as_f64() {
                Some(zero) if zero == 0.0 && zero.is_sign_negative() => Some(MINUS_ZERO),
                Some(zero) if zero == 0.0 => Some(PLUS_ZERO),
                _ => None,
            },
            Value::Identifier(name) => match self.lookup_value(name, module) {
                Ok((value, m)) if !matches!(value, Value::Identifier(_)) => {
                    self.real_value_class(&value, m)
                }
                _ => None,
            },
            _ => None,
        }
    }
}

/// The module the names of a type are looked up in.
fn context(compiler: &Compiler, type_: &Type, module: usize) -> usize {
    type_
        .common
        .module_name
        .as_deref()
        .and_then(|name| compiler.module_index(name))
        .unwrap_or(module)
}

fn has_assigned(type_: &Type) -> bool {
    if !type_.common.jer_assigned().is_empty() {
        return true;
    }

    match &type_.body {
        Body::Sequence(members) | Body::Set(members) | Body::Choice(members) => {
            members.iter().any(|item| match item {
                MemberItem::Member(member) => has_assigned(&member.type_),
                MemberItem::Group(group) => group.iter().any(|inner| match inner {
                    MemberItem::Member(member) => has_assigned(&member.type_),
                    _ => false,
                }),
                _ => false,
            })
        }
        Body::SequenceOf(element, _) | Body::SetOf(element, _) => has_assigned(element),
        _ => false,
    }
}

/// Gives the types the instructions a compiled specification has, in the
/// order `Nodes::add()` found them.
fn write_compiled(type_: &mut Type, compiled: &mut impl Iterator<Item = Option<Box<JerFinal>>>) {
    let jer = compiled.next().flatten();

    if let Some(encoding) = type_.common.encoding.as_mut() {
        encoding.assigned.clear();
        encoding.prefixes.clear();
    }

    if let Some(jer) = jer {
        type_.common.encoding_mut().jer = Some(*jer);
    }

    type_.common.tidy_encoding();

    match &mut type_.body {
        Body::Sequence(members) | Body::Set(members) | Body::Choice(members) => {
            for item in members.iter_mut() {
                match item {
                    MemberItem::Member(member) => write_compiled(&mut member.type_, compiled),
                    MemberItem::Group(group) => {
                        for inner in group.iter_mut() {
                            if let MemberItem::Member(member) = inner {
                                write_compiled(&mut member.type_, compiled);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Body::SequenceOf(element, _) | Body::SetOf(element, _) => {
            write_compiled(element, compiled);
        }
        _ => {}
    }
}
