// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

//! The types of a compiled specification, lowered once to what the
//! codecs go through: every type has an id, a reference is an id, the
//! tags that are on the wire are worked out, and the constraints that
//! the codecs look at are numbers.

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::node::{
    Body, Bound, Builtin, ComponentItem, Const, Constraint, Element, ElementItem, EnumItem, Member,
    MemberItem, Spec, TagClass, TagMode, Type,
};
use crate::value::Value;
use crate::{Error, Result};

pub type TypeId = usize;

fn bad<T>(what: &'static str) -> Result<T> {
    Err(Error::BadNodes(what))
}

/// A value or a range of values of the root of a constraint. A bound that
/// is `None` is MIN or MAX.
pub type Part = (Option<i128>, Option<i128>);

/// A range of sizes or values. A bound that is `None` is MIN or MAX. A
/// root with no value, as that of `INTEGER (5..1, ...)`, has a `min`
/// greater than its `max`, so that no value is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Range {
    pub min: Option<i128>,
    pub max: Option<i128>,
    /// There is an extension marker.
    pub extensible: bool,
}

impl Range {
    /// If no value is in its root.
    pub fn is_empty(&self) -> bool {
        matches!((self.min, self.max), (Some(min), Some(max)) if min > max)
    }
}

/// The constraints of a type that the codecs look at: those of the type
/// itself, or else those of the type it refers to. See
/// [`Types::constraints`]. Few types have any, and many have the same,
/// so they are kept once for all of the types that have them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Constraints {
    pub size: Option<Range>,
    pub range: Option<Range>,
    /// The range if a bound of it does not fit in an `i128`, in place of
    /// `range` and `range_parts`.
    #[cfg(feature = "bigint")]
    pub big_range: Option<crate::bigint::BigRange>,
    /// The permitted alphabet, in order.
    pub alphabet: Option<Vec<char>>,
    /// The values and ranges of the size and of the range, of which
    /// those are the least and the greatest.
    pub size_parts: Option<Vec<Part>>,
    pub range_parts: Option<Vec<Part>>,
    /// The single values of a restricted character string type, which no
    /// codec checks: `asnkitcc schema` writes them.
    pub single_values: Option<SingleValues>,
    /// The values a REAL may have, which no codec checks either:
    /// `asnkitcc schema` writes them (version 2.2).
    pub real_values: Option<RealValues>,
}

/// A value of a REAL, in the order of X.680 51.4.2 NOTE: MINUS-INFINITY,
/// the numbers, of which minus zero (`-0.0`) is less than plus zero,
/// PLUS-INFINITY, and NOT-A-NUMBER, which exceeds all the others. A
/// number is never infinite nor NaN.
#[derive(Debug, Clone, Copy)]
pub enum RealValue {
    MinusInfinity,
    Number(f64),
    PlusInfinity,
    NotANumber,
}

impl RealValue {
    /// The value of a double.
    pub fn of(number: f64) -> RealValue {
        if number.is_nan() {
            RealValue::NotANumber
        } else if number.is_infinite() {
            match number > 0.0 {
                true => RealValue::PlusInfinity,
                false => RealValue::MinusInfinity,
            }
        } else {
            RealValue::Number(number)
        }
    }

    fn rank(&self) -> u8 {
        match self {
            RealValue::MinusInfinity => 0,
            RealValue::Number(_) => 1,
            RealValue::PlusInfinity => 2,
            RealValue::NotANumber => 3,
        }
    }
}

impl Ord for RealValue {
    fn cmp(&self, other: &RealValue) -> core::cmp::Ordering {
        self.rank()
            .cmp(&other.rank())
            .then_with(|| match (self, other) {
                (RealValue::Number(a), RealValue::Number(b)) => a.total_cmp(b),
                _ => core::cmp::Ordering::Equal,
            })
    }
}

impl PartialOrd for RealValue {
    fn partial_cmp(&self, other: &RealValue) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for RealValue {
    fn eq(&self, other: &RealValue) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for RealValue {}

/// An end of a span of values of a REAL, and if it is left out (X.680
/// 51.4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RealEnd {
    pub value: RealValue,
    pub open: bool,
}

/// The values a REAL may have, as the compiler has worked them out, in the
/// field `real_values` of version 2.2 of an `.asni` file: those of its
/// root, as spans in ascending order that neither overlap nor touch, of
/// which a single value has two ends of it that are not open, whether
/// they are exactly its values, as JER tells them, or may be more, and if
/// it is extensible, with the values it may have then. A file of an
/// earlier version has none.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RealValues {
    pub root: Vec<(RealEnd, RealEnd)>,
    /// They are exactly the values of the root: else the compiler could
    /// not tell some of them apart, and they may be more.
    pub exact: bool,
    /// There is an extension marker.
    pub extensible: bool,
    /// Of one that is extensible, the values it may have at all, as
    /// `root`: those of the root of the type its constraint is applied to
    /// (X.680 50.11), as `REAL (0 | WITH COMPONENTS {..., base (10)}) (0,
    /// ...)` is a number; `None` if it may have any value.
    pub limit: Option<Vec<(RealEnd, RealEnd)>>,
    /// They are exactly the values of `limit`, as `exact` tells of those
    /// of the root.
    pub limit_exact: bool,
}

impl RealValues {
    /// The values it may have, if they are known, and whether they are
    /// exactly those: those of its root, or of its `limit` if it is
    /// extensible.
    pub fn permitted(&self) -> Option<(&[(RealEnd, RealEnd)], bool)> {
        match (self.extensible, &self.limit) {
            (false, _) => Some((&self.root, self.exact)),
            (true, Some(limit)) => Some((limit, self.limit_exact)),
            (true, None) => None,
        }
    }
}

/// The single values a restricted character string type is constrained
/// to, as the compiler has worked them out: those of its root, in order,
/// and if it is extensible, as `("a" | "b", ...)`. A root with no value,
/// as that of `UTF8String ("a" ^ "b", ...)`, is empty.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SingleValues {
    pub root: Vec<String>,
    /// There is an extension marker.
    pub extensible: bool,
}

impl Constraints {
    /// Those of a type with constraints of its own, `self`, that refers
    /// to a type with `inherited`: each of its own takes the place of
    /// that of the type it refers to, as the compiler has worked them out
    /// of both. A range of its own is either of `i128` or big, and takes
    /// the place of both of the type it refers to.
    fn over(self, inherited: &Constraints, alphabet_given: bool) -> Constraints {
        #[cfg(feature = "bigint")]
        let own_big = self.big_range.is_some();
        #[cfg(not(feature = "bigint"))]
        let own_big = false;

        Constraints {
            size: self.size.or(inherited.size),
            range: if own_big {
                None
            } else {
                self.range.or(inherited.range)
            },
            #[cfg(feature = "bigint")]
            big_range: match self.range {
                Some(_) => None,
                None => self.big_range.or_else(|| inherited.big_range.clone()),
            },
            alphabet: if alphabet_given {
                self.alphabet
            } else {
                inherited.alphabet.clone()
            },
            size_parts: self.size_parts.or_else(|| inherited.size_parts.clone()),
            range_parts: if own_big {
                None
            } else {
                self.range_parts.or_else(|| inherited.range_parts.clone())
            },
            single_values: self
                .single_values
                .or_else(|| inherited.single_values.clone()),
            real_values: self.real_values.or_else(|| inherited.real_values.clone()),
        }
    }
}

/// The constraints a value is checked against, of a component in WITH
/// COMPONENTS or of the elements in WITH COMPONENT.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Checked {
    pub size: Option<Range>,
    pub size_parts: Option<Vec<Part>>,
    pub range: Option<Range>,
    pub range_parts: Option<Vec<Part>>,
    /// The range if a bound of it does not fit in an `i128`, in place of
    /// `range` and `range_parts`.
    #[cfg(feature = "bigint")]
    pub big_range: Option<crate::bigint::BigRange>,
    pub alphabet: Option<Vec<char>>,
    pub inner: Option<Inner>,
}

/// An inner type constraint (X.680 51.8), as the compiler has worked it
/// out.
#[derive(Debug, Clone, PartialEq)]
pub enum Inner {
    /// WITH COMPONENTS: the values that satisfy any of the alternatives.
    Components(Vec<Vec<ComponentCheck>>),
    /// WITH COMPONENT: the values of which each element satisfies the
    /// constraints of any of the alternatives, the same for all.
    Element(Vec<Checked>),
    /// An extensible one, which is not checked.
    Unchecked,
}

/// The constraint of a component in an alternative of WITH COMPONENTS.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentCheck {
    pub name: String,
    /// `Some(true)` if it has to be present, `Some(false)` if absent.
    pub presence: Option<bool>,
    pub constraint: Checked,
}

/// A tag as it is on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct WireTag {
    pub class: TagClass,
    pub number: u64,
    pub constructed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrKind {
    Utf8,
    Numeric,
    Printable,
    Ia5,
    Visible,
    General,
    Bmp,
    Graphic,
    /// ObjectDescriptor: a GraphicString with the tag 7.
    ObjectDescriptor,
    Universal,
    Teletex,
    Videotex,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MemberInfo {
    pub name: String,
    pub ty: TypeId,
    /// The name of the member in JER, if it is not `name`, that the JER
    /// encoding instruction NAME gives it (X.697 16).
    pub json_name: Option<String>,
    pub optional: bool,
    /// The value of its default, if it has one the runtime can use. Few
    /// members have one, so it is not kept in the member.
    pub default: Option<Box<Value<'static>>>,
    /// The default as the compiler gives it, until it is made a value.
    default_const: Option<Box<Const>>,
    /// Whether it has a default of which the runtime does not know the
    /// value, as an `UnsupportedValue`: it is still a `DEFAULT` on the
    /// wire, with a presence bit in PER and OER (X.691 19.2, X.696 16.2),
    /// and may be left out, which is decoded as an absent `OPTIONAL` is.
    unknown_default: bool,
}

impl MemberInfo {
    /// The name of the member in JER (X.697 27.3.2, 31.3.2).
    pub fn jer_name(&self) -> &str {
        self.json_name.as_deref().unwrap_or(&self.name)
    }

    /// Whether it is a `DEFAULT` member, of which the value is
    /// [`MemberInfo::default`] if the runtime knows it.
    pub fn has_default(&self) -> bool {
        self.default.is_some() || self.unknown_default
    }

    /// Whether it may be left out of a value: it is `OPTIONAL`, or has a
    /// default of which the runtime does not know the value.
    pub fn may_be_absent(&self) -> bool {
        self.optional || self.unknown_default
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Addition {
    Member(MemberInfo),
    Group(Vec<MemberInfo>),
}

/// The `string-value` of a value of a CHARACTER STRING of which the
/// `identification` is fixed as `identification`, as PER and OER write
/// it (X.691 31.2, X.696 28.2).
pub(crate) fn predefined_string<'v>(
    value: &'v Value<'_>,
    identification: &Value<'_>,
) -> Result<&'v [u8]> {
    let Value::Map(map) = value else {
        return Err(Error::encode("Expected data of type dict."));
    };
    let mut string = None;

    for (name, member) in map {
        match (name.as_ref(), member) {
            ("identification", member) if member == identification => {}
            ("identification", _) => {
                return Err(Error::encode(
                    "The identification of a CHARACTER STRING is not the one its constraints \
                     fix, which PER and OER do not write.",
                ));
            }
            ("string-value", Value::Bytes(bytes)) => string = Some(bytes.as_ref()),
            ("string-value", _) => {
                return Err(Error::encode("Expected data of type bytes or bytearray."));
            }
            // Others are left out, as of any SEQUENCE.
            _ => {}
        }
    }

    match (string, map.iter().any(|(name, _)| name == "identification")) {
        (Some(string), true) => Ok(string),
        _ => Err(Error::encode(
            "A member is not found in the SEQUENCE or SET.",
        )),
    }
}

/// A value of a CHARACTER STRING of which PER or OER read only the
/// `string-value`, with the `identification` its constraints fix.
pub(crate) fn predefined_value<'a>(
    identification: Value<'static>,
    string: Cow<'a, [u8]>,
) -> Value<'a> {
    Value::Map(alloc::vec![
        (Cow::Borrowed("identification"), identification),
        (Cow::Borrowed("string-value"), Value::Bytes(string)),
    ])
}

/// The members of a SEQUENCE, a SET or a CHOICE.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Members {
    pub root: Vec<MemberInfo>,
    /// `Some` if there is an extension marker.
    pub additions: Option<Vec<Addition>>,
    /// The root members in the canonical order of their tags (X.680
    /// 8.6), in which PER and OER write the members of a SET and number
    /// the alternatives of a CHOICE. Empty for a SEQUENCE.
    pub order: Vec<usize>,
    /// The additions of a CHOICE, as `all()` gives them after the root,
    /// in the canonical order of their tags. Empty for the others.
    pub addition_order: Vec<usize>,
    /// How many of the root members are after the additions, after the
    /// second extension marker.
    pub root_after_additions: usize,
}

impl Members {
    /// All members, in the order they are encoded in.
    pub fn all(&self) -> impl Iterator<Item = &MemberInfo> {
        self.root
            .iter()
            .chain(
                self.additions
                    .iter()
                    .flatten()
                    .flat_map(|addition| match addition {
                        Addition::Member(member) => core::slice::from_ref(member).iter(),
                        Addition::Group(group) => group.iter(),
                    }),
            )
    }

    /// All members, in the order they are defined in: the additions
    /// between the root members before and after them.
    pub fn defined(&self) -> impl Iterator<Item = &MemberInfo> {
        let (before, after) = self
            .root
            .split_at(self.root.len() - self.root_after_additions);

        before
            .iter()
            .chain(self.all().skip(self.root.len()))
            .chain(after)
    }

    /// How each member of `all()`, in that order, is taken if a value
    /// does not have it, `present` telling which members the value has,
    /// in JER and XER. The value has the additions up to the last it has
    /// as the root members, each OPTIONAL, DEFAULT or there, those of
    /// the group of that one too (X.680 25.13, 25.15), and none after
    /// it: it is of the version before them, in which they are not, and
    /// so have no defaults either.
    #[cfg(any(feature = "jer", feature = "xer"))]
    pub(crate) fn missing(&self, present: impl Fn(&MemberInfo) -> bool) -> Vec<Missing> {
        fn of(member: &MemberInfo) -> Missing {
            if member.may_be_absent() {
                Missing::Absent
            } else if member.default.is_some() {
                Missing::Default
            } else {
                Missing::Error
            }
        }

        let additions: Vec<&[MemberInfo]> = self
            .additions
            .iter()
            .flatten()
            .map(|addition| match addition {
                Addition::Member(member) => core::slice::from_ref(member),
                Addition::Group(group) => group.as_slice(),
            })
            .collect();
        let last = additions
            .iter()
            .rposition(|addition| addition.iter().any(&present));
        let mut missing: Vec<Missing> = self.root.iter().map(of).collect();

        for (index, addition) in additions.iter().enumerate() {
            missing.extend(addition.iter().map(|member| match last {
                Some(last) if index <= last => of(member),
                _ => Missing::Absent,
            }));
        }

        missing
    }
}

/// How a member a value does not have is taken: see
/// [`Members::missing`].
#[cfg(any(feature = "jer", feature = "xer"))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Missing {
    /// It is not in the value.
    Absent,
    /// It is its default.
    Default,
    /// The value is not one of the type.
    Error,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// The type is another one, with a tag or constraints of its own.
    Ref(TypeId),
    Boolean,
    Integer(Vec<(String, i128)>),
    Real,
    Null,
    /// The named bits, and if there are any.
    BitString(Vec<(String, u64)>),
    OctetString,
    ObjectIdentifier,
    Enumerated {
        root: Vec<(String, i64)>,
        /// `Some` if there is an extension marker.
        additions: Option<Vec<(String, i64)>>,
    },
    Sequence(Box<Members>),
    Set(Box<Members>),
    Choice(Box<Members>),
    /// EXTERNAL, a SEQUENCE with the tag 8.
    External(Box<Members>),
    /// CHARACTER STRING, its associated type with the tag 29 (X.680
    /// 44.5): a SEQUENCE of `identification` and `string-value`, as its
    /// `data-value-descriptor` is always absent. PER and OER write only
    /// its `string-value` where its `identification` is fixed by its
    /// constraints, as [`Types::predefined`] tells.
    CharacterString(Box<Members>),
    SequenceOf(TypeId),
    SetOf(TypeId),
    Str(StrKind),
    Utc,
    Generalized,
    Date,
    TimeOfDay,
    DateTime,
    Duration,
    Any,
    AnyDefinedBy {
        value: String,
        choices: Vec<(Const, TypeId)>,
    },
    OpenType,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TypeNode {
    pub kind: Kind,
    /// The tag of the type itself, if it has one.
    pub tag: Option<crate::node::Tag>,
    /// The constraints of the type or of the one it refers to, as an
    /// index in [`Types::constraints`], which gives them. While the
    /// types are lowered, until they are worked out with those of the
    /// type it refers to, those of the type itself.
    constraints: u32,
    /// If the type has a permitted alphabet of its own, also one that is
    /// no permitted alphabet as it is extensible, which is then not taken
    /// from the type it refers to.
    pub alphabet_given: bool,
    /// For a REAL that the ranges of its parts make an IEEE 754 number.
    pub real: Option<RealFormat>,
    /// What a type with a reference is: the type it ends in, and
    /// all of its tags on the wire, the outermost first.
    pub concrete: TypeId,
    pub tags: Vec<WireTag>,
    /// The inner type constraint of the type itself.
    pub inner: Option<Box<Inner>>,
    /// The type of which the inner type constraint is that of this one:
    /// itself, or one it refers to.
    pub effective_inner: Option<TypeId>,
    /// For a type with no tag of its own (a CHOICE): the tags it can
    /// begin with, and if it can begin with anything (an ANY).
    pub begins_with: Vec<(TagClass, u64)>,
    pub begins_with_any: bool,
    /// The tag the type is in the place of in the canonical order of
    /// tags: its first tag or, for a CHOICE with no tag of its own, the
    /// least of those of the alternatives of its root (X.691 21 and
    /// 23.3, X.696 22). `None` for a type that may begin with anything,
    /// as an ANY, which is last.
    pub canonical: Option<(TagClass, u64)>,
    /// For a SEQUENCE OF and a SET OF: what the elements are called in
    /// XER. That is the name given to them, or else the name of their
    /// kind, as `INTEGER`, `SEQUENCE` or the name of a type.
    pub element_name: Option<String>,
    /// For a SEQUENCE OF and a SET OF: the name of the kind of their
    /// elements, which those of a NULL are called whatever name they are
    /// given (X.680 26.4, Table 5).
    pub item_type_name: Option<String>,
    /// The final JER encoding instructions of the type, its own or those
    /// of the type it refers to, but NAME, which is that of a member
    /// ([`MemberInfo::json_name`]) (X.697 9.9, 13).
    pub jer: Option<Box<Jer>>,
}

/// The final JER encoding instructions of a type (X.697 13), but NAME.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Jer {
    /// UNWRAPPED: the kinds of JSON values each alternative is written
    /// as, in the order of [`Members::defined`], as bits ([`jer_kinds`]).
    pub unwrapped: Option<Vec<u8>>,
    /// OBJECT: a SET OF of pairs written as an object (X.697 17, 30.3).
    pub object: bool,
    /// ARRAY: a SEQUENCE written as an array (X.697 14, 27.2).
    pub array: bool,
    /// BASE64: an OCTET STRING written in base64 (X.697 15, 25.2).
    pub base64: bool,
    /// TEXT: what each item of the enumeration is written as, in the
    /// order they are defined in (X.697 18, 22.2).
    pub text: Option<Vec<String>>,
}

/// The bits of the kinds of JSON values of [`Jer::unwrapped`].
pub mod jer_kinds {
    pub const NULL: u8 = 1;
    pub const BOOLEAN: u8 = 2;
    pub const NUMBER: u8 = 4;
    pub const STRING: u8 = 8;
    pub const ARRAY: u8 = 16;
    pub const OBJECT: u8 = 32;
}

/// The IEEE 754 formats a REAL can be restricted to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RealFormat {
    Binary32,
    Binary64,
}

/// Which codec the types are for, as it changes what can be loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Ber,
    Der,
    Oer,
    Per,
    Uper,
    /// JSON Encoding Rules, with the feature `jer`.
    Jer,
    /// XML Encoding Rules, with the feature `xer`.
    Xer,
    /// Generic String Encoding Rules, with the feature `gser`.
    Gser,
}

/// The types of a specification.
#[derive(Debug, Clone)]
pub struct Types {
    pub nodes: Vec<TypeNode>,
    /// Module name, and the names of its types with their ids.
    pub modules: Vec<(String, Vec<(String, TypeId)>)>,
    pub numeric_enums: bool,
    pub codec: Codec,
    /// DER that decodes what BER allows, and BER and DER that leave out
    /// what is after the members that are known.
    pub lenient: bool,
    /// The types of each module by name, and those with a name that is
    /// found in one module only.
    index: BTreeMap<String, BTreeMap<String, TypeId>>,
    unique: BTreeMap<String, Option<TypeId>>,
    /// The constraints of the types, each once, the first being none.
    constraints: Vec<Constraints>,
}

impl Types {
    /// The type with `name` in the module `module`.
    pub fn find(&self, module: &str, name: &str) -> Option<TypeId> {
        self.index.get(module)?.get(name).copied()
    }

    /// Whether a member of the type `id` that is not there may not be given
    /// as null in JER (X.697 27.3.4): an open type, a NULL, and a CHOICE
    /// with UNWRAPPED that is extensible or has an alternative written as
    /// null.
    pub fn jer_null_is_value(&self, id: TypeId) -> bool {
        match self.kind(id) {
            Kind::Null | Kind::Any | Kind::AnyDefinedBy { .. } | Kind::OpenType => true,
            Kind::Choice(members) => {
                match self.nodes[id]
                    .jer
                    .as_ref()
                    .and_then(|jer| jer.unwrapped.as_ref())
                {
                    Some(kinds) => {
                        members.additions.is_some()
                            || kinds.iter().any(|kinds| kinds & jer_kinds::NULL != 0)
                    }
                    None => false,
                }
            }
            _ => false,
        }
    }

    /// The type with `name`, if there is one in all of the modules.
    pub fn find_unique(&self, name: &str) -> Option<TypeId> {
        self.unique.get(name).copied().flatten()
    }

    /// If a type begins with a tag of this class and number. A type that
    /// has none, as ANY, accepts any.
    pub fn accepts(&self, id: TypeId, class: TagClass, number: u64) -> bool {
        let node = &self.nodes[id];

        match node.tags.first() {
            Some(tag) => tag.class == class && tag.number == number,
            None => node.begins_with_any || node.begins_with.contains(&(class, number)),
        }
    }

    /// The first tag a type begins with, if it has one.
    pub fn first_tag(&self, id: TypeId) -> Option<(TagClass, u64)> {
        let node = &self.nodes[id];

        match node.tags.first() {
            Some(tag) => Some((tag.class, tag.number)),
            None => node.begins_with.iter().min().copied(),
        }
    }

    pub fn node(&self, id: TypeId) -> &TypeNode {
        &self.nodes[id]
    }

    /// The constraints of a type: its own, or else those of the type
    /// it refers to.
    pub fn constraints(&self, id: TypeId) -> &Constraints {
        &self.constraints[self.nodes[id].constraints as usize]
    }

    /// The kind of a type, past the references.
    pub fn kind(&self, id: TypeId) -> &Kind {
        &self.nodes[self.nodes[id].concrete].kind
    }

    /// The `identification` of every value of a CHARACTER STRING `id`, if
    /// its constraints fix it, of which PER and OER then write only the
    /// `string-value`, as an OCTET STRING (X.691 31.1, 31.2, X.696 28.1,
    /// 28.2): `fixed`, where an inner type constraint that is not
    /// extensible makes it the alternative of `identification` in each of
    /// its alternatives (X.691 10.3.15, X.696 8.2.1 f, 8.2.2 g).
    pub fn predefined(&self, id: TypeId) -> Option<Value<'static>> {
        const OTHERS: [&str; 5] = [
            "syntaxes",
            "syntax",
            "presentation-context-id",
            "context-negotiation",
            "transfer-syntax",
        ];

        let at = self.nodes[id].effective_inner?;
        let Some(Inner::Components(alternatives)) = self.nodes[at].inner.as_deref() else {
            return None;
        };
        let is_fixed = |alternative: &[ComponentCheck]| {
            let presence = |name: &str| {
                alternative
                    .iter()
                    .find(|component| component.name == name)
                    .and_then(|component| component.presence)
            };

            presence("fixed") == Some(true)
                || OTHERS.iter().all(|name| presence(name) == Some(false))
        };
        let fixed = !alternatives.is_empty()
            && alternatives.iter().all(|alternative| {
                alternative.iter().any(|component| {
                    component.name == "identification"
                        && matches!(
                            &component.constraint.inner,
                            Some(Inner::Components(inner))
                                if !inner.is_empty() && inner.iter().all(|a| is_fixed(a))
                        )
                })
            });

        fixed.then(|| Value::Choice(Cow::Borrowed("fixed"), Box::new(Value::Null)))
    }

    /// The type of the value of a member, `id`, that is an ANY DEFINED BY
    /// with choices: that of the choice of the value of the member it
    /// names, among `siblings`. `None` if it is not one, and `Some(None)`
    /// if no choice has that value.
    pub fn defined_by<'v, 'a: 'v>(
        &self,
        id: TypeId,
        siblings: impl IntoIterator<Item = &'v (Cow<'a, str>, Value<'a>)>,
    ) -> Option<Option<TypeId>> {
        let Kind::AnyDefinedBy { value, choices } = self.kind(id) else {
            return None;
        };

        if choices.is_empty() {
            return None;
        }

        let key = siblings
            .into_iter()
            .find(|(name, _)| name == value)
            .map(|(_, key)| key);

        Some(key.and_then(|key| {
            choices
                .iter()
                .find(|(candidate, _)| const_matches(candidate, key))
                .map(|(_, ty)| *ty)
        }))
    }
}

/// If the value of the member an ANY DEFINED BY is defined by is that of
/// a choice of its types.
pub fn const_matches(key: &Const, value: &Value) -> bool {
    match (key, value) {
        (Const::Int(a), Value::Integer(b)) => a == b,
        (Const::Text(a) | Const::Identifier(a), Value::Text(b)) => a == b,
        (Const::ObjectIdentifier(a), Value::ObjectIdentifier(b)) => a == b,
        (Const::Bool(a), Value::Boolean(b)) => a == b,
        _ => false,
    }
}

/// Lowers the types of `spec`.
pub fn lower(spec: &Spec, codec: Codec, numeric_enums: bool, lenient: bool) -> Result<Types> {
    let mut lowering = Lowering {
        spec,
        codec,
        nodes: Vec::new(),
        ids: Vec::new(),
        module_index: BTreeMap::new(),
        type_index: Vec::new(),
        constraints: alloc::vec![Constraints::default()],
        sorted: alloc::vec![0],
        depth: 0,
    };

    // The first of a name is the one that is found.
    for (index, module) in spec.modules.iter().enumerate() {
        lowering
            .module_index
            .entry(module.name.as_str())
            .or_insert(index);
    }

    // The nodes are counted before they are made, so that the vector of
    // them is made once, of the size it ends with, and not grown to as
    // much as twice that. The count is that of the types of the modules
    // and of those that lowering them adds.
    let count = spec
        .modules
        .iter()
        .enumerate()
        .map(|(index, module)| {
            module
                .types
                .iter()
                .map(|assignment| 1 + lowering.count_inside(&assignment.ty, index, 0))
                .sum::<usize>()
        })
        .sum();

    lowering.nodes = Vec::with_capacity(count);

    // Every type of a module has its id before any is lowered, as
    // types refer to each other.
    for module in &spec.modules {
        let mut ids = Vec::new();

        for _ in &module.types {
            ids.push(lowering.nodes.len());
            lowering.nodes.push(placeholder());
        }

        // The first of a name is the one that is found.
        let mut names = BTreeMap::new();

        for (assignment, id) in module.types.iter().zip(&ids) {
            names.entry(assignment.name.as_str()).or_insert(*id);
        }

        lowering.type_index.push(names);
        lowering.ids.push(ids);
    }

    for (module_index, module) in spec.modules.iter().enumerate() {
        for (type_index, assignment) in module.types.iter().enumerate() {
            let node = lowering.lower_node(&assignment.ty, module_index)?;

            lowering.nodes[lowering.ids[module_index][type_index]] = node;
        }
    }

    debug_assert_eq!(
        lowering.nodes.len(),
        count,
        "The nodes are not counted right."
    );

    let modules: Vec<(String, Vec<(String, TypeId)>)> = spec
        .modules
        .iter()
        .zip(&lowering.ids)
        .map(|(module, ids)| {
            (
                module.name.clone(),
                module
                    .types
                    .iter()
                    .zip(ids)
                    .map(|(assignment, id)| (assignment.name.clone(), *id))
                    .collect(),
            )
        })
        .collect();
    let mut index: BTreeMap<String, BTreeMap<String, TypeId>> = BTreeMap::new();
    let mut unique: BTreeMap<String, Option<TypeId>> = BTreeMap::new();

    for (module, types) in &modules {
        let names = index.entry(module.clone()).or_default();

        for (name, id) in types {
            names.entry(name.clone()).or_insert(*id);

            // A name in two modules, or twice in one, is not unique.
            unique
                .entry(name.clone())
                .and_modify(|found| *found = None)
                .or_insert(Some(*id));
        }
    }

    let mut types = Types {
        nodes: lowering.nodes,
        modules,
        numeric_enums,
        codec,
        lenient,
        index,
        unique,
        constraints: lowering.constraints,
    };

    finish(&mut types, &mut lowering.sorted)?;

    Ok(types)
}

fn element_name_of(element: &Type, given: Option<&str>) -> String {
    match (given, &element.body) {
        (Some(name), _) if !name.is_empty() => name.to_string(),
        // The xmlasn1typename of EXTERNAL and CHARACTER STRING (X.680
        // 12.36, Table 4).
        (_, Body::Builtin(Builtin::CharacterString | Builtin::External)) => "SEQUENCE".to_string(),
        _ => element.kind_name().to_string(),
    }
}

/// If a reference has a tag or constraints of its own, and so is a type
/// of its own and not the one it refers to.
fn has_own(ty: &Type) -> bool {
    ty.jer.is_some()
        || ty.tag.is_some()
        || ty.size.is_some()
        || ty.restricted_to.is_some()
        || ty.permitted_alphabet.is_some()
        || ty.single_values.is_some()
        || ty.real_values.is_some()
}

fn placeholder() -> TypeNode {
    TypeNode {
        kind: Kind::Null,
        tag: None,
        constraints: 0,
        alphabet_given: false,
        real: None,
        concrete: 0,
        tags: Vec::new(),
        inner: None,
        effective_inner: None,
        begins_with: Vec::new(),
        begins_with_any: false,
        canonical: None,
        element_name: None,
        item_type_name: None,
        jer: None,
    }
}

struct Lowering<'a> {
    spec: &'a Spec,
    codec: Codec,
    nodes: Vec<TypeNode>,
    /// Ids of the types of each module.
    ids: Vec<Vec<usize>>,
    /// The index of each module by name, and of the types of each module.
    module_index: BTreeMap<&'a str, usize>,
    type_index: Vec<BTreeMap<&'a str, usize>>,
    /// The constraints of the types, each once, the first being none,
    /// and their indexes in the order of the constraints, to find those
    /// that are there already. See [`intern`].
    constraints: Vec<Constraints>,
    sorted: Vec<u32>,
    /// How many types are being lowered, each in the one before it.
    depth: usize,
}

/// How deep types are lowered, each in the one before it. The types of
/// a file are as deep as its nodes, which `cbor::DEFAULT_MAX_DEPTH`
/// limits, but a field of an object class is lowered where it is used,
/// and may hold itself or another field, without end, as the compiler
/// never makes it.
const MAX_DEPTH: usize = 128;

/// A bound that does not fit in an `i128`, which `bigint` takes.
const TOO_LARGE: &str =
    "A bound of a constraint does not fit in 128 bits, which needs the feature bigint.";

/// The range of an integer: its own, and its values and ranges, or with
/// the feature `bigint` its `BigRange` if a bound does not fit in an
/// `i128`.
#[derive(Default)]
struct IntegerRange {
    range: Option<Range>,
    parts: Option<Vec<Part>>,
    #[cfg(feature = "bigint")]
    big: Option<crate::bigint::BigRange>,
}

fn integer_range(elements: Option<&[Element]>) -> Result<IntegerRange> {
    let Some(elements) = elements else {
        return Ok(IntegerRange::default());
    };

    match (range_of(elements, true), parts_of(elements, true)) {
        (Ok(range), Ok(parts)) => Ok(IntegerRange {
            range: Some(range),
            parts: Some(parts),
            #[cfg(feature = "bigint")]
            big: None,
        }),
        #[cfg(feature = "bigint")]
        (Err(Error::Unsupported(TOO_LARGE, _)), _) => Ok(IntegerRange {
            big: Some(crate::bigint::range_of(elements)?),
            ..IntegerRange::default()
        }),
        (Err(error), _) | (_, Err(error)) => Err(error),
    }
}

fn bound(bound: &Bound, is_range: bool, is_lower: bool) -> Result<Option<i128>> {
    let (value, excluded) = match bound {
        Bound::Value(value) => (value, false),
        Bound::Excluded(value) => (value, true),
    };

    match value {
        Const::Min | Const::Max => Ok(None),
        Const::Int(number) => {
            // An excluded bound of the range of an integer, or of a size,
            // is the next integer in.
            let _ = is_range;
            let adjust = match (excluded, is_lower) {
                (false, _) => 0,
                (true, true) => 1,
                (true, false) => -1,
            };

            Ok(Some(number + adjust))
        }
        // A bound of more than 64 bits, which has to fit in 128.
        Const::Big {
            negative,
            magnitude,
        } => {
            let Value::Integer(number) =
                Value::from_twos_complement(&twos_complement_of(*negative, magnitude))
            else {
                return Err(Error::unsupported(TOO_LARGE));
            };
            let adjust = match (excluded, is_lower) {
                (false, _) => 0,
                (true, true) => 1,
                (true, false) => -1,
            };

            Ok(Some(number + adjust))
        }
        // A number that is not an integer.
        Const::Real(_) | Const::PlusInfinity | Const::MinusInfinity => Ok(None),
        Const::Identifier(_) => bad("A value in a constraint is not resolved."),
        _ => Ok(None),
    }
}

/// The values and the ranges of the root of a constraint, which are
/// those before an extension marker. A bound that is `None` is MIN or MAX.
fn parts_of(elements: &[Element], is_range: bool) -> Result<Vec<Part>> {
    let mut parts = Vec::new();

    for element in elements {
        parts.push(match element {
            Element::ExtensionMarker => break,
            Element::Range(lower, upper) => (
                bound(lower, is_range, true)?,
                bound(upper, is_range, false)?,
            ),
            Element::Value(value) => {
                let value = bound(&Bound::Value(value.clone()), is_range, true)?;

                (value, value)
            }
            Element::Type(_) => (None, None),
        });
    }

    Ok(parts)
}

/// The least and the greatest values of the root of a constraint, which
/// is the union of its elements, and if there is an extension marker
/// (X.691 10.3.10, X.696 8.2.7). A root of no element has no value, and
/// is the range from 1 to 0.
fn range_of(elements: &[Element], is_range: bool) -> Result<Range> {
    let extensible = elements
        .iter()
        .any(|element| matches!(element, Element::ExtensionMarker));
    let parts = parts_of(elements, is_range)?;

    if parts.is_empty() {
        return Ok(Range {
            min: Some(1),
            max: Some(0),
            extensible,
        });
    }

    let min = if parts.iter().any(|(lower, _)| lower.is_none()) {
        None
    } else {
        parts.iter().filter_map(|(lower, _)| *lower).min()
    };
    let max = if parts.iter().any(|(_, upper)| upper.is_none()) {
        None
    } else {
        parts.iter().filter_map(|(_, upper)| *upper).max()
    };

    Ok(Range {
        min,
        max,
        extensible,
    })
}

/// The values of a REAL, as the compiler writes them in `real_values`,
/// or `None` if they are not of that form, which a later version may
/// have, and which are then not read.
fn real_values_of(elements: &[Element]) -> Option<RealValues> {
    fn value_of(value: &Const) -> Option<RealValue> {
        Some(match value {
            Const::Min | Const::MinusInfinity => RealValue::MinusInfinity,
            Const::Max | Const::NotANumber => RealValue::NotANumber,
            Const::PlusInfinity => RealValue::PlusInfinity,
            // Of at most 53 bits, which a double holds.
            Const::Int(number) => RealValue::Number(*number as f64),
            Const::Real(number) => RealValue::of(*number),
            _ => return None,
        })
    }

    fn end_of(bound: &Bound) -> Option<RealEnd> {
        let (value, open) = match bound {
            Bound::Value(value) => (value, false),
            Bound::Excluded(value) => (value, true),
        };

        Some(RealEnd {
            value: value_of(value)?,
            open,
        })
    }

    let mut values = RealValues {
        root: Vec::new(),
        exact: true,
        extensible: false,
        limit: None,
        limit_exact: true,
    };
    // Those of the root, then, after the extension marker, those it may
    // have at all.
    let mut spans = Vec::new();
    let mut exact = true;

    for element in elements {
        match element {
            Element::ExtensionMarker if !values.extensible => {
                values.extensible = true;
                values.root = core::mem::take(&mut spans);
                values.exact = core::mem::replace(&mut exact, true);
            }
            Element::ExtensionMarker => return None,
            Element::Value(Const::Unsupported) => exact = false,
            Element::Range(lower, upper) => spans.push((end_of(lower)?, end_of(upper)?)),
            Element::Value(value) => {
                let end = RealEnd {
                    value: value_of(value)?,
                    open: false,
                };

                spans.push((end, end));
            }
            Element::Type(_) => return None,
        }
    }

    match values.extensible {
        false => (values.root, values.exact) = (spans, exact),
        true if spans.is_empty() => {}
        true => (values.limit, values.limit_exact) = (Some(spans), exact),
    }

    Some(values)
}

/// The single values of a string, text strings and an extension marker.
fn single_values_of(elements: &[Element]) -> Result<SingleValues> {
    let mut values = SingleValues {
        root: Vec::new(),
        extensible: false,
    };

    for element in elements {
        match element {
            Element::Value(Const::Text(text)) => values.root.push(text.clone()),
            Element::ExtensionMarker => values.extensible = true,
            _ => return bad("Expected the single values of a string as text strings."),
        }
    }

    Ok(values)
}

fn alphabet_of(elements: &[Element]) -> Result<Option<Vec<char>>> {
    let mut characters = Vec::new();

    for element in elements {
        match element {
            Element::Value(Const::Text(text)) => characters.extend(text.chars()),
            Element::Range(Bound::Value(Const::Text(lower)), Bound::Value(Const::Text(upper))) => {
                let (Some(lower), Some(upper)) = (lower.chars().next(), upper.chars().next())
                else {
                    return bad("Bad range of a permitted alphabet.");
                };

                characters.extend((lower as u32..=upper as u32).filter_map(char::from_u32));
            }
            // An extensible permitted alphabet is not PER-visible (X.691
            // 10.3.11), and an extensible constraint is not checked.
            Element::ExtensionMarker => return Ok(None),
            _ => return Ok(None),
        }
    }

    characters.sort_unstable();

    Ok(Some(characters))
}

impl<'a> Lowering<'a> {
    /// The module of a name, if there is one of it.
    fn module_named(&self, name: &str) -> Option<usize> {
        self.module_index.get(name).copied()
    }

    fn lookup(&self, name: &str, module: usize, module_name: Option<&String>) -> Result<TypeId> {
        let module = module_name
            .and_then(|module_name| self.module_named(module_name))
            .unwrap_or(module);

        match self.type_index[module].get(name) {
            Some(id) => Ok(*id),
            None => bad("A type is not found."),
        }
    }

    fn lower_members(&mut self, items: &[MemberItem], module: usize) -> Result<Members> {
        let mut members = Members::default();
        let mut in_extension = false;

        for item in items {
            match item {
                MemberItem::ExtensionMarker => {
                    in_extension = !in_extension;

                    if in_extension && members.additions.is_none() {
                        members.additions = Some(Vec::new());
                    }
                }
                MemberItem::Member(member) if in_extension => {
                    let info = self.lower_member(member, module)?;
                    members
                        .additions
                        .as_mut()
                        .unwrap()
                        .push(Addition::Member(info));
                }
                MemberItem::Member(member) => {
                    let info = self.lower_member(member, module)?;
                    members.root.push(info);

                    if members.additions.is_some() {
                        members.root_after_additions += 1;
                    }
                }
                MemberItem::Group(group) => {
                    let mut infos = Vec::new();

                    for inner in group {
                        match inner {
                            MemberItem::Member(member) => {
                                infos.push(self.lower_member(member, module)?)
                            }
                            _ => return bad("Expected a member in a group."),
                        }
                    }

                    match members.additions.as_mut() {
                        Some(additions) => additions.push(Addition::Group(infos)),
                        None => return bad("A group of additions is not after a marker."),
                    }
                }
            }
        }

        Ok(members)
    }

    fn lower_member(&mut self, member: &Member, module: usize) -> Result<MemberInfo> {
        // A SIZE given with the member itself is that of its own type.
        let ty = self.lower_type(&member.ty, module)?;
        let mut default = member.default.clone();

        if let Some(default) = default.as_mut() {
            self.lower_typed(default, module)?;
        }

        Ok(MemberInfo {
            name: member.name.clone(),
            ty,
            json_name: member.ty.jer.as_ref().and_then(|jer| jer.name.clone()),
            optional: member.optional,
            default: None,
            default_const: default.map(Box::new),
            unknown_default: false,
        })
    }

    /// Lowers the types of the values of open types in a default, as
    /// `T : v`, each of which is then known by its id.
    fn lower_typed(&mut self, constant: &mut Const, module: usize) -> Result<()> {
        match constant {
            Const::Typed { ty, id, value } => {
                *id = Some(self.lower_type(ty, module)?);
                self.lower_typed(value, module)
            }
            Const::Named(_, value) => self.lower_typed(value, module),
            Const::Sequence(members) => members
                .iter_mut()
                .try_for_each(|(_, value)| self.lower_typed(value, module)),
            Const::List(items) => items
                .iter_mut()
                .try_for_each(|item| self.lower_typed(item, module)),
            _ => Ok(()),
        }
    }

    /// How many nodes [`Lowering::lower_typed`] adds for a default.
    fn count_typed(&self, constant: &Const, module: usize, depth: usize) -> usize {
        match constant {
            Const::Typed { ty, value, .. } => {
                self.count_type(ty, module, depth) + self.count_typed(value, module, depth)
            }
            Const::Named(_, value) => self.count_typed(value, module, depth),
            Const::Sequence(members) => members
                .iter()
                .map(|(_, value)| self.count_typed(value, module, depth))
                .sum(),
            Const::List(items) => items
                .iter()
                .map(|item| self.count_typed(item, module, depth))
                .sum(),
            _ => 0,
        }
    }

    /// How many nodes [`Lowering::lower_type`] adds for `ty`, as it
    /// lowers it.
    fn count_type(&self, ty: &Type, module: usize, depth: usize) -> usize {
        if let Body::Referenced(name) = &ty.body
            && !has_own(ty)
            && !name.contains('&')
        {
            return 0;
        }

        1 + self.count_inside(ty, module, depth)
    }

    /// How many nodes [`Lowering::lower_node`] adds for what is in `ty`,
    /// as it lowers it, but for the node of `ty` itself, `depth` deep. A
    /// type that can not be lowered adds none, as lowering stops at it,
    /// as it does at [`MAX_DEPTH`].
    fn count_inside(&self, ty: &Type, module: usize, depth: usize) -> usize {
        if depth >= MAX_DEPTH {
            return 0;
        }

        let depth = depth + 1;
        let module = self.module_of(ty, module);
        let member = |member: &Member| -> usize {
            self.count_type(&member.ty, module, depth)
                + member
                    .default
                    .as_ref()
                    .map_or(0, |default| self.count_typed(default, module, depth))
        };
        let members = |items: &[MemberItem]| -> usize {
            items
                .iter()
                .map(|item| match item {
                    MemberItem::Member(item) => member(item),
                    MemberItem::Group(group) => group
                        .iter()
                        .map(|item| match item {
                            MemberItem::Member(item) => member(item),
                            _ => 0,
                        })
                        .sum(),
                    MemberItem::ExtensionMarker => 0,
                })
                .sum()
        };

        match &ty.body {
            // See `Lowering::external`.
            Body::Builtin(Builtin::External) => 7,
            // See `Lowering::character_string`.
            Body::Builtin(Builtin::CharacterString) => 12,
            Body::Referenced(name) if name.contains('&') => {
                match self.field_type(name, module, ty.module_name.as_ref()) {
                    Ok((field, class_module)) => 1 + self.count_inside(field, class_module, depth),
                    Err(_) => 0,
                }
            }
            Body::Sequence(items) | Body::Set(items) | Body::Choice(items) => members(items),
            Body::SequenceOf { element, .. } | Body::SetOf { element, .. } => {
                self.count_type(element, module, depth)
            }
            Body::AnyDefinedBy { choices, .. } => choices
                .iter()
                .map(|choice| self.count_type(&choice.ty, module, depth))
                .sum(),
            _ => 0,
        }
    }

    /// The id of a type that is found where it is used. A reference
    /// with nothing of its own is the type it refers to.
    fn lower_type(&mut self, ty: &Type, module: usize) -> Result<TypeId> {
        let module = self.module_of(ty, module);

        if let Body::Referenced(name) = &ty.body
            && !has_own(ty)
            && !name.contains('&')
        {
            return self.lookup(name, module, ty.module_name.as_ref());
        }

        let node = self.lower_node(ty, module)?;
        let id = self.nodes.len();
        self.nodes.push(node);

        Ok(id)
    }

    fn field_type(
        &self,
        name: &str,
        module: usize,
        module_name: Option<&String>,
    ) -> Result<(&'a Type, usize)> {
        let (class_name, field_name) = name.split_once('.').ok_or(Error::BadNodes("Bad field."))?;
        let start = module_name
            .and_then(|module_name| self.module_named(module_name))
            .unwrap_or(module);

        // The class is in the module the type is found in, or in one
        // the specification has.
        for candidate in core::iter::once(start).chain(0..self.spec.modules.len()) {
            if let Some(class) = self.spec.modules[candidate]
                .object_classes
                .iter()
                .find(|class| class.name == class_name)
                && let Some(field) = class.fields.iter().find(|field| field.name == field_name)
            {
                return Ok((&field.ty, candidate));
            }
        }

        bad("A field of an object class is not found.")
    }

    /// The module a type is found in, if it says, else the one it is used in.
    fn module_of(&self, ty: &Type, module: usize) -> usize {
        ty.module_name
            .as_deref()
            .and_then(|name| self.module_named(name))
            .unwrap_or(module)
    }

    /// Lowers `ty`, in the types being lowered, of which there may be
    /// [`MAX_DEPTH`].
    fn lower_node(&mut self, ty: &Type, module: usize) -> Result<TypeNode> {
        if self.depth >= MAX_DEPTH {
            return bad(
                "Types are nested too deeply, or fields of object classes hold each other.",
            );
        }

        self.depth += 1;

        let node = self.lower_node_in(ty, module);

        self.depth -= 1;

        node
    }

    fn lower_node_in(&mut self, ty: &Type, module: usize) -> Result<TypeNode> {
        let module = self.module_of(ty, module);
        let mut node = placeholder();

        node.tag = ty.tag.clone();
        node.jer = ty.jer.as_ref().map(|jer| {
            Box::new(Jer {
                unwrapped: jer.unwrapped.clone(),
                object: jer.object,
                array: jer.array,
                base64: jer.base64,
                text: jer.text.clone(),
            })
        });

        // A root with no value that is not extensible is written as no
        // element at all, which `range_of` would take for no constraint.
        // The compiler refuses such a type.
        if [
            &ty.size,
            &ty.restricted_to,
            &ty.single_values,
            &ty.real_values,
        ]
        .iter()
        .any(|elements| elements.as_ref().is_some_and(Vec::is_empty))
        {
            return bad("A type has a constraint that permits no value.");
        }

        let range = integer_range(ty.restricted_to.as_deref())?;
        let own = Constraints {
            size: ty.size.as_deref().map(|e| range_of(e, false)).transpose()?,
            range: range.range,
            #[cfg(feature = "bigint")]
            big_range: range.big,
            alphabet: match &ty.permitted_alphabet {
                Some(elements) => alphabet_of(elements)?,
                None => None,
            },
            size_parts: ty.size.as_deref().map(|e| parts_of(e, false)).transpose()?,
            range_parts: range.parts,
            single_values: ty
                .single_values
                .as_deref()
                .map(single_values_of)
                .transpose()?,
            real_values: ty.real_values.as_deref().and_then(real_values_of),
        };

        node.alphabet_given = ty.permitted_alphabet.is_some();
        // Its own until `settle` works them out with those of the type it
        // refers to.
        node.constraints = intern(&mut self.constraints, &mut self.sorted, own)?;
        if matches!(ty.body, Body::Builtin(Builtin::Real)) {
            node.real = real_format(ty.with_components.as_deref())?;
        }
        node.inner =
            inner_of(ty.with_components.as_deref(), ty.with_component.as_deref())?.map(Box::new);

        node.kind = match &ty.body {
            Body::Builtin(builtin) => self.lower_builtin(*builtin)?,
            Body::Referenced(name) if name.contains('&') => {
                // A field of an object class is the type it is, of which
                // the constraints are taken as those of any type it refers
                // to.
                let (field, class_module) =
                    self.field_type(name, module, ty.module_name.as_ref())?;
                let mut field = field.clone();

                field.tag = None;
                // The types in the field are lowered first, and take
                // the ids before its own.
                let lowered = self.lower_node(&field, class_module)?;
                let id = self.nodes.len();
                self.nodes.push(lowered);

                Kind::Ref(id)
            }
            Body::Referenced(name) => {
                Kind::Ref(self.lookup(name, module, ty.module_name.as_ref())?)
            }
            Body::Integer(numbers) => Kind::Integer(
                numbers
                    .iter()
                    .filter_map(|number| number.number.as_int().map(|n| (number.name.clone(), n)))
                    .collect(),
            ),
            Body::BitString(bits) => Kind::BitString(
                bits.iter()
                    .filter_map(|bit| {
                        bit.number
                            .as_int()
                            .and_then(|n| u64::try_from(n).ok())
                            .map(|n| (bit.name.clone(), n))
                    })
                    .collect(),
            ),
            Body::Enumerated(items) => {
                let mut root = Vec::new();
                let mut additions: Option<Vec<(String, i64)>> = None;

                for item in items {
                    match item {
                        EnumItem::Value(number) => {
                            let Some(value) =
                                number.number.as_int().and_then(|n| i64::try_from(n).ok())
                            else {
                                return bad("Bad number of an enumerated value.");
                            };

                            match additions.as_mut() {
                                Some(additions) => additions.push((number.name.clone(), value)),
                                None => root.push((number.name.clone(), value)),
                            }
                        }
                        EnumItem::ExtensionMarker => {
                            if additions.is_none() {
                                additions = Some(Vec::new());
                            }
                        }
                    }
                }

                Kind::Enumerated { root, additions }
            }
            Body::Sequence(items) => Kind::Sequence(Box::new(self.lower_members(items, module)?)),
            Body::Set(items) => Kind::Set(Box::new(self.lower_members(items, module)?)),
            Body::Choice(items) => Kind::Choice(Box::new(self.lower_members(items, module)?)),
            Body::SequenceOf {
                element,
                element_name,
            } => {
                node.element_name = Some(element_name_of(element, element_name.as_deref()));
                node.item_type_name = Some(element_name_of(element, None));

                Kind::SequenceOf(self.lower_type(element, module)?)
            }
            Body::SetOf {
                element,
                element_name,
            } => {
                node.element_name = Some(element_name_of(element, element_name.as_deref()));
                node.item_type_name = Some(element_name_of(element, None));

                Kind::SetOf(self.lower_type(element, module)?)
            }
            Body::AnyDefinedBy { value, choices } => {
                let mut lowered = Vec::new();

                for choice in choices {
                    lowered.push((choice.value.clone(), self.lower_type(&choice.ty, module)?));
                }

                Kind::AnyDefinedBy {
                    value: value.clone(),
                    choices: lowered,
                }
            }
        };

        Ok(node)
    }

    /// An open type, as the value of a field of an object class that is a
    /// type: in BER and DER the encoding of the value as it is, as an ANY,
    /// and in PER, UPER and OER that encoding after its length (X.691 11.2,
    /// X.696 30). JER and XER need the type to encode it with (X.697 41,
    /// X.693 8.5), and so do not support it.
    fn open_type(&self) -> Kind {
        match self.codec {
            Codec::Ber | Codec::Der => Kind::Any,
            _ => Kind::OpenType,
        }
    }

    /// The members of EXTERNAL, as X.690 8.18.1 and X.691 29.1 say them,
    /// in an environment of EXPLICIT TAGS.
    fn external(&mut self) -> Members {
        let open_type = self.open_type();
        let mut add = |kind: Kind, tag: Option<(u64, TagMode)>| {
            let mut node = placeholder();

            node.kind = kind;
            node.tag = tag.map(|(number, mode)| crate::node::Tag {
                number,
                class: TagClass::ContextSpecific,
                mode: Some(mode),
            });
            self.nodes.push(node);

            self.nodes.len() - 1
        };
        let direct = add(Kind::ObjectIdentifier, None);
        let indirect = add(Kind::Integer(Vec::new()), None);
        let descriptor = add(Kind::Str(StrKind::ObjectDescriptor), None);
        // [0] ABSTRACT-SYNTAX.&Type, an open type.
        let single = add(open_type, Some((0, TagMode::Explicit)));
        let octets = add(Kind::OctetString, Some((1, TagMode::Implicit)));
        let arbitrary = add(Kind::BitString(Vec::new()), Some((2, TagMode::Implicit)));
        let member = |name: &str, ty, optional| MemberInfo {
            name: String::from(name),
            ty,
            json_name: None,
            optional,
            default: None,
            default_const: None,
            unknown_default: false,
        };
        let encoding = add(
            Kind::Choice(Box::new(Members {
                root: alloc::vec![
                    member("single-ASN1-type", single, false),
                    member("octet-aligned", octets, false),
                    member("arbitrary", arbitrary, false),
                ],
                additions: None,
                order: Vec::new(),
                addition_order: Vec::new(),
                root_after_additions: 0,
            })),
            None,
        );

        Members {
            root: alloc::vec![
                member("direct-reference", direct, true),
                member("indirect-reference", indirect, true),
                member("data-value-descriptor", descriptor, true),
                member("encoding", encoding, false),
            ],
            additions: None,
            order: Vec::new(),
            addition_order: Vec::new(),
            root_after_additions: 0,
        }
    }

    /// The members of CHARACTER STRING, of its associated type in an
    /// environment of AUTOMATIC TAGS (X.680 44.5), but for its
    /// `data-value-descriptor`, which is always absent, of which
    /// `string-value` keeps the tag [2].
    fn character_string(&mut self) -> Members {
        let mut add = |kind: Kind, number: u64, mode: TagMode| {
            let mut node = placeholder();

            node.kind = kind;
            node.tag = Some(crate::node::Tag {
                number,
                class: TagClass::ContextSpecific,
                mode: Some(mode),
            });
            self.nodes.push(node);

            self.nodes.len() - 1
        };
        let member = |name: &str, ty| MemberInfo {
            name: String::from(name),
            ty,
            json_name: None,
            optional: false,
            default: None,
            default_const: None,
            unknown_default: false,
        };
        let members = |root: Vec<MemberInfo>| {
            Box::new(Members {
                root,
                additions: None,
                order: Vec::new(),
                addition_order: Vec::new(),
                root_after_additions: 0,
            })
        };
        let implicit = TagMode::Implicit;
        let abstract_ = add(Kind::ObjectIdentifier, 0, implicit);
        let transfer = add(Kind::ObjectIdentifier, 1, implicit);
        let syntaxes = add(
            Kind::Sequence(members(alloc::vec![
                member("abstract", abstract_),
                member("transfer", transfer),
            ])),
            0,
            implicit,
        );
        let syntax = add(Kind::ObjectIdentifier, 1, implicit);
        let context = add(Kind::Integer(Vec::new()), 2, implicit);
        let negotiated_context = add(Kind::Integer(Vec::new()), 0, implicit);
        let negotiated_transfer = add(Kind::ObjectIdentifier, 1, implicit);
        let negotiation = add(
            Kind::Sequence(members(alloc::vec![
                member("presentation-context-id", negotiated_context),
                member("transfer-syntax", negotiated_transfer),
            ])),
            3,
            implicit,
        );
        let transfer_syntax = add(Kind::ObjectIdentifier, 4, implicit);
        let fixed = add(Kind::Null, 5, implicit);
        // A CHOICE is tagged explicitly (X.680 31.2.7).
        let identification = add(
            Kind::Choice(members(alloc::vec![
                member("syntaxes", syntaxes),
                member("syntax", syntax),
                member("presentation-context-id", context),
                member("context-negotiation", negotiation),
                member("transfer-syntax", transfer_syntax),
                member("fixed", fixed),
            ])),
            0,
            TagMode::Explicit,
        );
        let string_value = add(Kind::OctetString, 2, implicit);

        Members {
            root: alloc::vec![
                member("identification", identification),
                member("string-value", string_value),
            ],
            additions: None,
            order: Vec::new(),
            addition_order: Vec::new(),
            root_after_additions: 0,
        }
    }

    fn lower_builtin(&mut self, builtin: Builtin) -> Result<Kind> {
        Ok(match builtin {
            Builtin::Any => Kind::Any,
            Builtin::BitString => Kind::BitString(Vec::new()),
            Builtin::Bmp => Kind::Str(StrKind::Bmp),
            Builtin::Boolean => Kind::Boolean,
            Builtin::Date => Kind::Date,
            Builtin::DateTime => Kind::DateTime,
            Builtin::General => Kind::Str(StrKind::General),
            Builtin::Generalized => Kind::Generalized,
            Builtin::Graphic => Kind::Str(StrKind::Graphic),
            Builtin::ObjectDescriptor => Kind::Str(StrKind::ObjectDescriptor),
            Builtin::Ia5 | Builtin::Iso646 => Kind::Str(StrKind::Ia5),
            Builtin::Integer => Kind::Integer(Vec::new()),
            Builtin::Null => Kind::Null,
            Builtin::Numeric => Kind::Str(StrKind::Numeric),
            Builtin::ObjectIdentifier => Kind::ObjectIdentifier,
            Builtin::OctetString => Kind::OctetString,
            Builtin::OpenType => self.open_type(),
            Builtin::Printable => Kind::Str(StrKind::Printable),
            Builtin::Real => Kind::Real,
            Builtin::T61 | Builtin::Teletex => Kind::Str(StrKind::Teletex),
            Builtin::Videotex => Kind::Str(StrKind::Videotex),
            Builtin::TimeOfDay => Kind::TimeOfDay,
            Builtin::Duration => Kind::Duration,
            Builtin::Utc => Kind::Utc,
            Builtin::Utf8 => Kind::Str(StrKind::Utf8),
            Builtin::Universal => Kind::Str(StrKind::Universal),
            Builtin::Visible => Kind::Str(StrKind::Visible),
            Builtin::External => Kind::External(Box::new(self.external())),
            Builtin::CharacterString => Kind::CharacterString(Box::new(self.character_string())),
            Builtin::EmbeddedPdv | Builtin::Unsupported => {
                return bad("A type is not supported.");
            }
        })
    }
}

/// The bounds of the range a part of a REAL is restricted to in an
/// alternative, if it has both and is not extensible.
fn component_range(
    alternative: &[crate::node::ComponentConstraint],
    name: &str,
) -> Result<Option<(i128, i128)>> {
    let Some(component) = alternative.iter().find(|component| component.name == name) else {
        return Ok(None);
    };
    let Some(elements) = &component.constraint.restricted_to else {
        return Ok(None);
    };
    let range = range_of(elements, true)?;

    Ok(match (range.extensible, range.min, range.max) {
        (false, Some(min), Some(max)) if min <= max => Some((min, max)),
        _ => None,
    })
}

/// If the WITH COMPONENTS of a REAL make it an IEEE 754 number. Each part
/// is restricted to the least range that has those of all the
/// alternatives (X.696 12.1), and an extensible constraint is not
/// OER-visible (X.696 8.2.2).
fn real_format(components: Option<&[ComponentItem]>) -> Result<Option<RealFormat>> {
    let Some(components) = components else {
        return Ok(None);
    };
    let mut hulls: [Option<(i128, i128)>; 3] = [None; 3];

    for item in components {
        let ComponentItem::Alternative(alternative) = item else {
            return Ok(None);
        };

        for (hull, name) in hulls.iter_mut().zip(["mantissa", "base", "exponent"]) {
            let Some((lower, upper)) = component_range(alternative, name)? else {
                return Ok(None);
            };

            *hull = Some(match *hull {
                Some((min, max)) => (min.min(lower), max.max(upper)),
                None => (lower, upper),
            });
        }
    }

    let [Some(mantissa), Some(base), Some(exponent)] = hulls else {
        return Ok(None);
    };

    if base != (2, 2) {
        return Ok(None);
    }

    let fits = |(lower, upper): (i128, i128), low: i128, high: i128| {
        low <= lower && lower <= upper && upper <= high
    };

    Ok(
        if fits(mantissa, -16777215, 16777215) && fits(exponent, -149, 104) {
            Some(RealFormat::Binary32)
        } else if fits(mantissa, -9007199254740991, 9007199254740991) && fits(exponent, -1074, 971)
        {
            Some(RealFormat::Binary64)
        } else {
            None
        },
    )
}

/// The constraints of a component or of the elements, to check values
/// against.
fn checked_of(constraint: &Constraint) -> Result<Checked> {
    let range = integer_range(constraint.restricted_to.as_deref())?;

    Ok(Checked {
        size: constraint
            .size
            .as_deref()
            .map(|e| range_of(e, false))
            .transpose()?,
        size_parts: constraint
            .size
            .as_deref()
            .map(|e| parts_of(e, false))
            .transpose()?,
        range: range.range,
        range_parts: range.parts,
        #[cfg(feature = "bigint")]
        big_range: range.big,
        alphabet: match &constraint.permitted_alphabet {
            Some(elements) => alphabet_of(elements)?,
            None => None,
        },
        inner: inner_of(
            constraint.with_components.as_deref(),
            constraint.with_component.as_deref(),
        )?,
    })
}

/// The inner type constraint of a type, a component or the elements.
fn inner_of(
    components: Option<&[ComponentItem]>,
    element: Option<&[ElementItem]>,
) -> Result<Option<Inner>> {
    if let Some(items) = element {
        let mut alternatives = Vec::new();

        for item in items {
            match item {
                ElementItem::Alternative(constraint) => alternatives.push(checked_of(constraint)?),
                ElementItem::ExtensionMarker => return Ok(Some(Inner::Unchecked)),
            }
        }

        return Ok(Some(Inner::Element(alternatives)));
    }

    let Some(items) = components else {
        return Ok(None);
    };
    let mut alternatives = Vec::new();

    for item in items {
        match item {
            ComponentItem::Alternative(alternative) => alternatives.push(
                alternative
                    .iter()
                    .map(|component| {
                        Ok(ComponentCheck {
                            name: component.name.clone(),
                            presence: match component.presence.as_deref() {
                                Some("PRESENT") => Some(true),
                                Some("ABSENT") => Some(false),
                                _ => None,
                            },
                            constraint: checked_of(&component.constraint)?,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?,
            ),
            ComponentItem::ExtensionMarker => return Ok(Some(Inner::Unchecked)),
        }
    }

    Ok(Some(Inner::Components(alternatives)))
}

/// The universal tag number of a kind, if it has one.
fn universal_tag(kind: &Kind) -> Option<(u64, bool)> {
    Some(match kind {
        Kind::Boolean => (1, false),
        Kind::Integer(_) => (2, false),
        Kind::BitString(_) => (3, false),
        Kind::OctetString => (4, false),
        Kind::Null => (5, false),
        Kind::ObjectIdentifier => (6, false),
        Kind::Real => (9, false),
        Kind::Enumerated { .. } => (10, false),
        Kind::Sequence(_) | Kind::SequenceOf(_) => (16, true),
        Kind::External(_) => (8, true),
        Kind::CharacterString(_) => (29, true),
        Kind::Set(_) | Kind::SetOf(_) => (17, true),
        Kind::Str(string) => (
            match string {
                StrKind::ObjectDescriptor => 7,
                StrKind::Utf8 => 12,
                StrKind::Numeric => 18,
                StrKind::Printable => 19,
                StrKind::Teletex => 20,
                StrKind::Videotex => 21,
                StrKind::Ia5 => 22,
                StrKind::Graphic => 25,
                StrKind::Visible => 26,
                StrKind::General => 27,
                StrKind::Universal => 28,
                StrKind::Bmp => 30,
            },
            false,
        ),
        Kind::Utc => (23, false),
        Kind::Generalized => (24, false),
        Kind::Date => (31, false),
        Kind::TimeOfDay => (32, false),
        Kind::DateTime => (33, false),
        Kind::Duration => (34, false),
        // A CHOICE and the types of any kind have no tag of their own.
        Kind::Choice(_) | Kind::Any | Kind::AnyDefinedBy { .. } | Kind::OpenType | Kind::Ref(_) => {
            return None;
        }
    })
}

/// Works out what is left to do with the lowered nodes: the tags on
/// the wire, the constraints of references and the defaults.
fn finish(types: &mut Types, sorted: &mut Vec<u32>) -> Result<()> {
    let count = types.nodes.len();

    settle_all(types, sorted)?;
    compute_beginnings(types)?;
    compute_canonical(types);
    lower_object_identifier_choices(types);

    // Defaults go by the kind of their type.
    for id in 0..count {
        let mut kind = core::mem::replace(&mut types.nodes[id].kind, Kind::Null);

        if let Kind::Sequence(members)
        | Kind::Set(members)
        | Kind::External(members)
        | Kind::CharacterString(members) = &mut kind
        {
            fill_defaults(types, members)?;
        }

        types.nodes[id].kind = kind;
    }

    // The canonical order of the members of a SET and the alternatives
    // of a CHOICE.
    for id in 0..count {
        let (order, addition_order) = match &types.nodes[id].kind {
            Kind::Set(members) => (canonical_order(types, &members.root), Vec::new()),
            Kind::Choice(members) => {
                let additions: Vec<MemberInfo> =
                    members.all().skip(members.root.len()).cloned().collect();

                (
                    canonical_order(types, &members.root),
                    canonical_order(types, &additions),
                )
            }
            _ => continue,
        };

        if let Kind::Set(members) | Kind::Choice(members) = &mut types.nodes[id].kind {
            members.order = order;
            members.addition_order = addition_order;
        }
    }

    fill_open_defaults(types)
}

/// The member at `index` in the order of [`Members::all`].
fn member_at(members: &mut Members, index: usize) -> Option<&mut MemberInfo> {
    if index < members.root.len() {
        return members.root.get_mut(index);
    }

    let mut at = members.root.len();

    for addition in members.additions.iter_mut().flatten() {
        match addition {
            Addition::Member(member) => {
                if at == index {
                    return Some(member);
                }

                at += 1;
            }
            Addition::Group(group) => {
                if index < at + group.len() {
                    return group.get_mut(index - at);
                }

                at += group.len();
            }
        }
    }

    None
}

fn members_of_node(kind: &Kind) -> Option<&Members> {
    match kind {
        Kind::Sequence(members)
        | Kind::Set(members)
        | Kind::External(members)
        | Kind::CharacterString(members) => Some(members),
        _ => None,
    }
}

fn members_of_node_mut(kind: &mut Kind) -> Option<&mut Members> {
    match kind {
        Kind::Sequence(members)
        | Kind::Set(members)
        | Kind::External(members)
        | Kind::CharacterString(members) => Some(members),
        _ => None,
    }
}

/// Encodes a value of a type in the codec of the types, for a value of an
/// open type: BER, DER, PER, UPER and OER have it as the bytes of the
/// encoding, as an open type, or an ANY in BER and DER, is decoded. JER, XER and GSER have no bytes for one (X.697 41, X.693
/// 8.5), and such a default is one of a value not known.
fn encoding_of(types: &Types, ty: TypeId, value: &Value<'static>) -> Option<Vec<u8>> {
    match types.codec {
        Codec::Ber | Codec::Der => crate::ber::encode(types, ty, value).ok(),
        // The complete encoding, which is one octet 0 where it is empty,
        // as of a NULL (X.691 11.2.1, 11.1.3.1, 11.1.4). OER has no such
        // octet (X.696 30, 8.5.2).
        Codec::Per | Codec::Uper => crate::per::encode(types, ty, value).ok().map(|bytes| {
            if bytes.is_empty() {
                alloc::vec![0]
            } else {
                bytes
            }
        }),
        Codec::Oer => crate::oer::encode(types, ty, value).ok(),
        _ => None,
    }
}

/// The defaults with a value of an open type in them, of which that value
/// is the bytes of the encoding of the value of its type (X.681 14.6), in
/// the codec of the types, as [`encoding_of`] makes it.
///
/// An encoding of a value in a default may leave out a member equal to
/// another default of this kind, so they are made again until none
/// changes, as many times at most as there are of them.
fn fill_open_defaults(types: &mut Types) -> Result<()> {
    let mut pending = Vec::new();

    for (id, node) in types.nodes.iter().enumerate() {
        if let Some(members) = members_of_node(&node.kind) {
            for (index, member) in members.all().enumerate() {
                if member.default_const.is_some() {
                    pending.push((id, index));
                }
            }
        }
    }

    for _ in 0..=pending.len() {
        let mut made = Vec::with_capacity(pending.len());

        for (id, index) in &pending {
            let types: &Types = types;
            let member = members_of_node(&types.nodes[*id].kind)
                .and_then(|members| members.all().nth(*index));
            let value = match member
                .and_then(|member| Some((member.ty, member.default_const.as_deref()?)))
            {
                Some((ty, constant)) => default_value(types, ty, constant, &|ty, value| {
                    encoding_of(types, ty, value)
                })?,
                None => None,
            };

            made.push(value.map(Box::new));
        }

        let mut changed = false;

        for ((id, index), value) in pending.iter().zip(made) {
            if let Some(member) = members_of_node_mut(&mut types.nodes[*id].kind)
                .and_then(|members| member_at(members, *index))
            {
                changed |= member.default != value;
                member.unknown_default = value.is_none();
                member.default = value;
            }
        }

        if !changed {
            break;
        }
    }

    for (id, index) in &pending {
        if let Some(member) = members_of_node_mut(&mut types.nodes[*id].kind)
            .and_then(|members| member_at(members, *index))
        {
            member.default_const = None;
        }
    }

    Ok(())
}

/// The choices of an ANY DEFINED BY that is defined by an OBJECT
/// IDENTIFIER have the bytes of the OBJECT IDENTIFIER they are, to be
/// compared with those of the value of the member.
fn lower_object_identifier_choices(types: &mut Types) {
    let mut lowered = Vec::new();

    for node in &types.nodes {
        let (Kind::Sequence(members) | Kind::Set(members) | Kind::External(members)) = &node.kind
        else {
            continue;
        };

        for member in members.all() {
            let id = types.node(member.ty).concrete;
            let Kind::AnyDefinedBy { value, choices } = types.kind(id) else {
                continue;
            };
            let defined_by_oid = members.all().any(|other| {
                &other.name == value && matches!(types.kind(other.ty), Kind::ObjectIdentifier)
            });

            if defined_by_oid {
                let choices = choices
                    .iter()
                    .map(|(key, ty)| match key {
                        Const::Text(text) => match text.parse() {
                            Ok(oid) => (Const::ObjectIdentifier(oid), *ty),
                            Err(_) => (key.clone(), *ty),
                        },
                        _ => (key.clone(), *ty),
                    })
                    .collect();

                lowered.push((id, choices));
            }
        }
    }

    for (id, lowered) in lowered {
        if let Kind::AnyDefinedBy { choices, .. } = &mut types.nodes[id].kind {
            *choices = lowered;
        }
    }
}

/// The indexes of `members` in the canonical order of their tags. A
/// member with no tag, as ANY, is after those with one. The order of
/// members with the same tag, which X.680 forbids, is kept.
fn canonical_order(types: &Types, members: &[MemberInfo]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..members.len()).collect();

    order.sort_by_key(|index| {
        types.nodes[members[*index].ty]
            .canonical
            .map_or((true, TagClass::Universal, 0), |(class, number)| {
                (false, class, number)
            })
    });

    order
}

/// Works out the canonical tag of every type. That of an untagged
/// CHOICE depends on those of its root alternatives, which are worked
/// out first, with a stack of its own and not by recursion, so that a
/// specification can not use up the stack.
fn compute_canonical(types: &mut Types) {
    const NEW: u8 = 0;
    const ON_THE_WAY: u8 = 1;
    const DONE: u8 = 2;

    let count = types.nodes.len();
    let mut state = alloc::vec![NEW; count];

    for start in 0..count {
        if state[start] == DONE {
            continue;
        }

        // (type, if its alternatives are pushed already)
        let mut stack = alloc::vec![(start, false)];

        while let Some((id, expanded)) = stack.pop() {
            if state[id] == DONE {
                continue;
            }

            let node = &types.nodes[id];

            if let Some(tag) = node.tags.first() {
                types.nodes[id].canonical = Some((tag.class, tag.number));
                state[id] = DONE;

                continue;
            }

            let Kind::Choice(members) = &types.nodes[node.concrete].kind else {
                // An ANY or an open type: in no place.
                state[id] = DONE;

                continue;
            };

            if !expanded {
                if state[id] == ON_THE_WAY {
                    // A CHOICE in itself, untagged, which X.680 forbids.
                    state[id] = DONE;

                    continue;
                }

                state[id] = ON_THE_WAY;
                stack.push((id, true));

                for member in &members.root {
                    if state[member.ty] == NEW {
                        stack.push((member.ty, false));
                    }
                }

                continue;
            }

            let least = members
                .root
                .iter()
                .filter_map(|member| types.nodes[member.ty].canonical)
                .min();

            types.nodes[id].canonical = least;
            state[id] = DONE;
        }
    }
}

/// Works out each type that is a reference. It follows a reference to
/// the end of the chain, and then works back, so that a chain of a
/// hundred thousand references is no deeper than one.
fn settle_all(types: &mut Types, sorted: &mut Vec<u32>) -> Result<()> {
    // Not seen, on the way down, and done.
    const NEW: u8 = 0;
    const ON_THE_WAY: u8 = 1;
    const DONE: u8 = 2;

    let mut state = alloc::vec![NEW; types.nodes.len()];

    for start in 0..types.nodes.len() {
        let mut path = Vec::new();
        let mut current = start;

        loop {
            match state[current] {
                DONE => break,
                ON_THE_WAY => return bad("A type is defined by itself."),
                _ => {}
            }

            state[current] = ON_THE_WAY;
            path.push(current);

            match types.nodes[current].kind {
                Kind::Ref(target) => current = target,
                _ => break,
            }
        }

        for id in path.into_iter().rev() {
            settle(types, id, sorted)?;
            state[id] = DONE;
        }
    }

    Ok(())
}

/// The index of `constraints` in `table`, where they are put if they
/// are not there yet. `sorted` has the indexes of the table in the order
/// of their constraints.
fn intern(
    table: &mut Vec<Constraints>,
    sorted: &mut Vec<u32>,
    constraints: Constraints,
) -> Result<u32> {
    match sorted.binary_search_by(|index| table[*index as usize].cmp(&constraints)) {
        Ok(position) => Ok(sorted[position]),
        Err(position) => {
            let index = u32::try_from(table.len())
                .map_err(|_| Error::BadNodes("There are too many constraints."))?;

            table.push(constraints);
            sorted.insert(position, index);

            Ok(index)
        }
    }
}

/// Works out one type, of which the type it refers to is done.
fn settle(types: &mut Types, id: TypeId, sorted: &mut Vec<u32>) -> Result<()> {
    let (concrete, mut tags, inherited, inherited_inner) = match types.nodes[id].kind {
        Kind::Ref(target) => {
            let target = &types.nodes[target];

            (
                target.concrete,
                target.tags.clone(),
                target.constraints,
                target.effective_inner,
            )
        }
        ref kind => {
            let tags = universal_tag(kind)
                .map(|(number, constructed)| {
                    alloc::vec![WireTag {
                        class: TagClass::Universal,
                        number,
                        constructed
                    }]
                })
                .unwrap_or_default();

            (id, tags, 0, None)
        }
    };

    if let Some(tag) = types.nodes[id].tag.clone() {
        let wire = |constructed| WireTag {
            class: tag.class,
            number: tag.number,
            constructed,
        };

        if tag.mode == Some(TagMode::Explicit) {
            tags.insert(0, wire(true));
        } else if let Some(outer) = tags.first_mut() {
            // Implicit: it takes the place of the outermost tag.
            *outer = wire(outer.constructed);
        }
    }

    // A type with no constraints of its own has those of the type it
    // refers to, and one that refers to none its own, which are not
    // copied. An extensible permitted alphabet is none of its own, but
    // still takes the place of that of the type it refers to.
    let own = types.nodes[id].constraints;
    let alphabet_given = types.nodes[id].alphabet_given;
    let constraints = if own == 0 && !alphabet_given {
        inherited
    } else if inherited == 0 {
        own
    } else {
        let merged = types.constraints[own as usize]
            .clone()
            .over(&types.constraints[inherited as usize], alphabet_given);

        intern(&mut types.constraints, sorted, merged)?
    };
    // A reference with no JER encoding instructions of its own has those
    // of the type it refers to (X.697 9.9).
    if types.nodes[id].jer.is_none()
        && let Kind::Ref(target) = types.nodes[id].kind
        && types.nodes[target].jer.is_some()
    {
        types.nodes[id].jer = types.nodes[target].jer.clone();
    }

    let node = &mut types.nodes[id];

    node.concrete = concrete;
    node.tags = tags;
    node.constraints = constraints;
    node.effective_inner = if node.inner.is_some() {
        Some(id)
    } else {
        inherited_inner
    };

    Ok(())
}

/// What a type with no tag of its own can begin with: a CHOICE, the tags
/// of all that is in it. Every one is looked at once, and the work there
/// is for all of them is limited.
fn compute_beginnings(types: &mut Types) -> Result<()> {
    const STEPS: usize = 20_000_000;

    let count = types.nodes.len();
    let mut steps = 0usize;
    // Which choice a type was last looked at for, plus one.
    let mut seen = alloc::vec![0usize; count];

    for start in 0..count {
        if !types.nodes[start].tags.is_empty() {
            continue;
        }

        let concrete = types.nodes[start].concrete;

        if !matches!(types.nodes[concrete].kind, Kind::Choice(_)) {
            // An ANY, or something else that has no tag: anything.
            types.nodes[start].begins_with_any = true;

            continue;
        }

        let mut begins = Vec::new();
        let mut any = false;
        let mut stack = alloc::vec![start];

        seen[start] = start + 1;

        while let Some(id) = stack.pop() {
            steps += 1;

            if steps > STEPS {
                return bad("The specification is too complex.");
            }

            let node = &types.nodes[id];

            if let Some(tag) = node.tags.first() {
                begins.push((tag.class, tag.number));

                continue;
            }

            match &types.nodes[node.concrete].kind {
                Kind::Choice(members) => {
                    for member in members.all() {
                        if seen[member.ty] != start + 1 {
                            seen[member.ty] = start + 1;
                            stack.push(member.ty);
                        }
                    }
                }
                _ => any = true,
            }
        }

        begins.sort_unstable();
        begins.dedup();

        types.nodes[start].begins_with = begins;
        types.nodes[start].begins_with_any = any;
    }

    Ok(())
}

fn fill_defaults(types: &Types, members: &mut Members) -> Result<()> {
    let fill = |member: &mut MemberInfo| -> Result<()> {
        // One with a value of an open type in it is made once the types
        // are, by `fill_open_defaults()`, as that value is the bytes of the
        // encoding of another, and is until then of a value not known.
        if member.default_const.as_deref().is_some_and(has_typed) {
            member.unknown_default = true;

            return Ok(());
        }

        if let Some(constant) = member.default_const.take() {
            member.default =
                default_value(types, member.ty, &constant, &|_, _| None)?.map(Box::new);
            // A `Null` of another type than NULL is no default.
            member.unknown_default = member.default.is_none() && !matches!(*constant, Const::Null);
        }

        Ok(())
    };

    for member in &mut members.root {
        fill(member)?;
    }

    for addition in members.additions.iter_mut().flatten() {
        match addition {
            Addition::Member(member) => fill(member)?,
            Addition::Group(group) => {
                for member in group {
                    fill(member)?;
                }
            }
        }
    }

    Ok(())
}

fn hex_digits(digits: &str) -> Option<Vec<u8>> {
    let mut padded = String::from(digits);

    if padded.len() % 2 == 1 {
        padded.push('0');
    }

    (0..padded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&padded[i..i + 2], 16).ok())
        .collect()
}

fn bits_of(bits: &str) -> Option<Value<'static>> {
    let mut bytes = alloc::vec![0u8; bits.len().div_ceil(8)];

    for (index, bit) in bits.bytes().enumerate() {
        match bit {
            b'1' => bytes[index / 8] |= 0x80 >> (index % 8),
            b'0' => {}
            _ => return None,
        }
    }

    Some(Value::Bits(Cow::Owned(bytes), bits.len()))
}

/// The two's complement of an integer given as its sign and the bytes of
/// its magnitude, most significant first.
pub(crate) fn twos_complement_of(negative: bool, magnitude: &[u8]) -> Vec<u8> {
    let mut bytes = alloc::vec![0u8];

    bytes.extend_from_slice(magnitude);

    if negative {
        for byte in bytes.iter_mut() {
            *byte = !*byte;
        }

        for byte in bytes.iter_mut().rev() {
            let (sum, carry) = byte.overflowing_add(1);

            *byte = sum;

            if !carry {
                break;
            }
        }
    }

    bytes
}

/// Encodes a value of a type, as a value of an open type is the bytes of
/// the encoding of the value of its type: `None` if it can not be.
type Encoder<'e> = dyn Fn(TypeId, &Value<'static>) -> Option<Vec<u8>> + 'e;

/// Whether a default has a value of an open type in it.
fn has_typed(constant: &Const) -> bool {
    match constant {
        Const::Typed { .. } => true,
        Const::Named(_, value) => has_typed(value),
        Const::Sequence(members) => members.iter().any(|(_, value)| has_typed(value)),
        Const::List(items) => items.iter().any(has_typed),
        _ => false,
    }
}

/// What a `DEFAULT` is as a value of a type: none if it is `Null`, but
/// of a NULL, of which it is the value, as `NULL DEFAULT NULL` has it.
fn default_value(
    types: &Types,
    ty: TypeId,
    constant: &Const,
    encode: &Encoder<'_>,
) -> Result<Option<Value<'static>>> {
    match constant {
        Const::Null if !matches!(types.kind(ty), Kind::Null) => Ok(None),
        _ => value_of_default(types, ty, constant, encode),
    }
}

/// What a value in a `DEFAULT` is as a value of a type, as the default
/// is or as an alternative, a member or an item in it.
fn value_of_default(
    types: &Types,
    ty: TypeId,
    constant: &Const,
    encode: &Encoder<'_>,
) -> Result<Option<Value<'static>>> {
    let kind = types.kind(ty);

    Ok(match (kind, constant) {
        // A value of an open type is the bytes of the encoding of the
        // value of its type, in the codec the types are for (X.681 14.6,
        // X.690 8.15, X.691 11.2, X.696 30).
        // BER and DER have an open type as an ANY.
        (
            Kind::OpenType | Kind::Any,
            Const::Typed {
                id: Some(id),
                value,
                ..
            },
        ) => match value_of_default(types, *id, value, encode)? {
            Some(value) => encode(*id, &value).map(|bytes| Value::Bytes(Cow::Owned(bytes))),
            None => None,
        },
        (_, Const::Typed { .. }) => None,
        // The one value of a NULL, whatever it is written as.
        (Kind::Null, _) => Some(Value::Null),
        (_, Const::Null) => None,
        (Kind::Boolean, Const::Bool(value)) => Some(Value::Boolean(*value)),
        (Kind::Real, Const::Real(value)) => Some(Value::Real(*value)),
        (Kind::Real, Const::Int(value)) => Some(Value::Real(*value as f64)),
        (Kind::Real, Const::PlusInfinity) => Some(Value::Real(f64::INFINITY)),
        (Kind::Real, Const::NotANumber) => Some(Value::Real(f64::NAN)),
        (Kind::Real, Const::MinusInfinity) => Some(Value::Real(f64::NEG_INFINITY)),
        (_, Const::Int(value)) => Some(Value::Integer(*value)),
        (
            _,
            Const::Big {
                negative,
                magnitude,
            },
        ) => Some(Value::from_twos_complement(&twos_complement_of(
            *negative, magnitude,
        ))),
        (Kind::Enumerated { root, additions }, Const::Identifier(name) | Const::Text(name)) => {
            if types.numeric_enums {
                root.iter()
                    .chain(additions.iter().flatten())
                    .find(|(candidate, _)| candidate == name)
                    .map(|(_, number)| Value::Integer(i128::from(*number)))
            } else {
                Some(Value::Text(Cow::Owned(name.clone())))
            }
        }
        (Kind::OctetString, Const::Hex(digits)) => {
            hex_digits(digits).map(|bytes| Value::Bytes(Cow::Owned(bytes)))
        }
        (Kind::BitString(_), Const::Binary(bits)) => bits_of(bits),
        (Kind::BitString(_), Const::Hex(digits)) => {
            hex_digits(digits).map(|bytes| Value::Bits(Cow::Owned(bytes), digits.len() * 4))
        }
        (_, Const::Bool(value)) => Some(Value::Boolean(*value)),
        (_, Const::Real(value)) => Some(Value::Real(*value)),
        (Kind::ObjectIdentifier, Const::Text(text)) => {
            text.parse().ok().map(Value::ObjectIdentifier)
        }
        // Of its arcs in braces, each a number (X.680 32.3).
        (Kind::ObjectIdentifier, Const::List(arcs)) => {
            let mut text = String::new();

            for (index, arc) in arcs.iter().enumerate() {
                let Const::Int(arc) = arc else {
                    return Ok(None);
                };

                if index > 0 {
                    text.push('.');
                }

                text.push_str(&arc.to_string());
            }

            text.parse().ok().map(Value::ObjectIdentifier)
        }
        // A time as the value it is decoded as, of its text as JER reads it.
        (
            Kind::Utc | Kind::Generalized | Kind::Date | Kind::TimeOfDay | Kind::DateTime,
            Const::Text(text),
        ) => time_of_default(kind, text),
        (_, Const::Text(text) | Const::Identifier(text)) => {
            Some(Value::Text(Cow::Owned(text.clone())))
        }
        // The value of an alternative, a member or an item is one of its
        // own type.
        (Kind::Choice(members), Const::Named(name, value)) => {
            match members.all().find(|member| &member.name == name) {
                Some(member) => value_of_default(types, member.ty, value, encode)?
                    .map(|value| Value::Choice(Cow::Owned(name.clone()), Box::new(value))),
                None => None,
            }
        }
        (
            Kind::Sequence(members)
            | Kind::Set(members)
            | Kind::External(members)
            | Kind::CharacterString(members),
            Const::Sequence(values),
        ) => {
            let mut converted = Vec::new();

            for (name, value) in values {
                let Some(member) = members.all().find(|member| &member.name == name) else {
                    return Ok(None);
                };

                match value_of_default(types, member.ty, value, encode)? {
                    Some(value) => converted.push((Cow::Owned(name.clone()), value)),
                    None => return Ok(None),
                }
            }

            Some(Value::Map(converted))
        }
        (Kind::SequenceOf(element) | Kind::SetOf(element), Const::List(items)) => {
            let mut converted = Vec::new();

            for item in items {
                match value_of_default(types, *element, item, encode)? {
                    Some(value) => converted.push(value),
                    None => return Ok(None),
                }
            }

            Some(Value::List(converted))
        }
        _ => None,
    })
}

/// A default of a time type, of its text, as the value it is decoded as:
/// `None` if it is not one. A DATE, a TIME-OF-DAY and a DATE-TIME are read
/// as JER reads them, and so are not without its feature or that of XER
/// or GSER, and are then defaults of a value not known.
fn time_of_default(kind: &Kind, text: &str) -> Option<Value<'static>> {
    match kind {
        Kind::Utc => crate::time::utc_time_from_string(text, false)
            .ok()
            .map(Value::DateTime),
        Kind::Generalized => crate::time::generalized_time_from_string(text, false)
            .ok()
            .map(Value::DateTime),
        Kind::Date => crate::time::iso::date_from_string(text)
            .ok()
            .map(Value::Date),
        Kind::TimeOfDay => crate::time::iso::time_from_string(text)
            .ok()
            .map(Value::Time),
        Kind::DateTime => crate::time::iso::date_time_from_string(text)
            .ok()
            .map(Value::DateTime),
        _ => None,
    }
}

/// A bit string with the bits past the length cleared, and, with named
/// bits, the trailing zero bits dropped.
pub fn clean_bits(bytes: &[u8], bits: usize, named: bool) -> (Vec<u8>, usize) {
    let whole = bits / 8;
    let rest = bits % 8;
    let mut data: Vec<u8> = bytes
        .iter()
        .take(whole + usize::from(rest != 0))
        .copied()
        .collect();

    if rest != 0
        && let Some(last) = data.get_mut(whole)
    {
        *last &= !(0xffu8 >> rest);
    }

    if !named {
        return (data, bits);
    }

    while data.last() == Some(&0) {
        data.pop();
    }

    match data.last() {
        None => (data, 0),
        Some(last) => {
            let count = 8 * data.len() - last.trailing_zeros() as usize;

            (data, count)
        }
    }
}

/// If a value is the default of a member: the same abstract value, as
/// [`same_abstract_value`] tells.
pub fn is_default(types: &Types, member: &MemberInfo, value: &Value) -> bool {
    member
        .default
        .as_deref()
        .is_some_and(|default| same_abstract_value(types, member.ty, value, default, 0))
}

/// How deep values are compared in one another, as deep as the codecs go.
const SAME_DEPTH: usize = 128;

/// The number of an INTEGER given as one or by the name of a named number.
fn integer_of(named: &[(String, i128)], value: &Value) -> Option<Value<'static>> {
    match value {
        Value::Text(name) => named
            .iter()
            .find(|(candidate, _)| candidate == name)
            .map(|(_, number)| Value::Integer(*number)),
        // As few bytes as it can be.
        Value::Integer(_) | Value::BigInteger(_) => value
            .to_twos_complement()
            .map(|bytes| Value::from_twos_complement(&bytes).into_owned()),
        _ => None,
    }
}

/// A REAL as a double, of an integer too.
fn real_of(value: &Value) -> Option<f64> {
    match value {
        Value::Real(real) => Some(*real),
        Value::Integer(integer) => Some(*integer as f64),
        _ => None,
    }
}

/// Whether two values of the type `ty` are the same abstract value. A
/// member of a SEQUENCE or a SET left out of one is its default (X.680
/// 25.12), and is so the same as that default in the other; two that are
/// left out are the same. The order of the members does not count, nor
/// that of the items of a SET OF (X.680 27.6, 28 NOTE 1). A BIT STRING is
/// compared without the bits past its length, and of a type with named
/// bits without its trailing zero bits (22.7). An INTEGER is compared as
/// the number it is, also one given by the name of a named number, and a
/// REAL as the number it is, of which NOT-A-NUMBER is the same as itself
/// and the zeros of two signs are not the same (X.680 21.1).
pub fn same_abstract_value(types: &Types, ty: TypeId, a: &Value, b: &Value, depth: usize) -> bool {
    if depth > SAME_DEPTH {
        return false;
    }

    let same = |ty: TypeId, a: &Value, b: &Value| same_abstract_value(types, ty, a, b, depth + 1);

    match (types.kind(ty), a, b) {
        // Its one value, as of `NULL DEFAULT NULL`.
        (Kind::Null, a, b) => matches!(a, Value::Null) && matches!(b, Value::Null),
        (Kind::Integer(named), a, b) => match (integer_of(named, a), integer_of(named, b)) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        },
        (Kind::BitString(named), Value::Bits(a, a_bits), Value::Bits(b, b_bits)) => {
            a.len() * 8 >= *a_bits
                && b.len() * 8 >= *b_bits
                && clean_bits(a, *a_bits, !named.is_empty())
                    == clean_bits(b, *b_bits, !named.is_empty())
        }
        (Kind::Real, a, b) => match (real_of(a), real_of(b)) {
            (Some(a), Some(b)) => {
                (a.is_nan() && b.is_nan())
                    || (a == b && a.is_sign_negative() == b.is_sign_negative())
            }
            _ => false,
        },
        (
            Kind::Sequence(members)
            | Kind::Set(members)
            | Kind::External(members)
            | Kind::CharacterString(members),
            Value::Map(a),
            Value::Map(b),
        ) => {
            let find = |map: &'_ [(Cow<'_, str>, Value<'_>)], name: &str| {
                map.iter().position(|(other, _)| other == name)
            };
            // Each member given is one of the type.
            let known = |map: &[(Cow<'_, str>, Value<'_>)]| {
                map.iter()
                    .all(|(name, _)| members.all().any(|member| member.name == **name))
            };

            known(a)
                && known(b)
                && members.all().all(|member| {
                    let x = find(a, &member.name).map(|at| &a[at].1);
                    let y = find(b, &member.name).map(|at| &b[at].1);

                    match (x, y) {
                        (None, None) => true,
                        (Some(x), Some(y)) => same(member.ty, x, y),
                        (Some(given), None) | (None, Some(given)) => member
                            .default
                            .as_deref()
                            .is_some_and(|default| same(member.ty, given, default)),
                    }
                })
        }
        (Kind::Choice(members), Value::Choice(a, x), Value::Choice(b, y)) => {
            a == b
                && members
                    .all()
                    .find(|member| member.name == **a)
                    .is_some_and(|member| same(member.ty, x, y))
        }
        (Kind::SequenceOf(element), Value::List(a), Value::List(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(*element, x, y))
        }
        (Kind::SetOf(element), Value::List(a), Value::List(b)) => {
            // Each item of one is matched with one of the other, the same,
            // that is not matched yet.
            let mut matched = alloc::vec![false; b.len()];

            a.len() == b.len()
                && a.iter().all(|x| {
                    match (0..b.len()).find(|at| !matched[*at] && same(*element, x, &b[*at])) {
                        Some(at) => {
                            matched[at] = true;
                            true
                        }
                        None => false,
                    }
                })
        }
        _ => a == b,
    }
}
