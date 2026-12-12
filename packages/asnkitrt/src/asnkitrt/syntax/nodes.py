# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: MIT

"""Nodes of the syntax tree of a parsed ASN.1 specification.

Every node is a frozen dataclass whose fields only hold other nodes,
tuples, strings, integers, floats, booleans and ``None``, so that a
tree can be serialized without knowing anything about Python.

"""

from dataclasses import dataclass, field
from typing import Any, Tuple, Union

# Version of an .asnst file, as (major, minor), which is that of the
# layout of its nodes. An .asni file has its own, ASNI_VERSION of
# .container, as its header changed without its nodes changing.
#
# Increment minor when adding a field to a node, which goes last in
# its fields in the compact form, as that is all a reader of an
# earlier minor can ignore. Increment major on any other change, such
# as a new kind of node. Either way, increment that of an .asni file
# too, unless an .asni file never has the field, as ``location``,
# ``pragmas`` and those of an ObjectClassField after them.
#
# A file is written with the lowest version that has all its nodes
# hold: 1.3 if a type has encoding_prefixes or a module encoding_default
# or encoding_control, the JER encoding instructions as written, which
# only a reader of 1.3 tells, and 1.2 otherwise.
SCHEMA_VERSION = (1, 3)

# Where something is found in the ASN.1 files a syntax tree was made
# from: the index of the file among the files parsed, and the line
# and the column it starts at in that file, both counted from 1. A
# column is a number of characters, not bytes.
#
# The sources in the metadata of the file a tree is found in are the
# files parsed, in the same order, unless other metadata was given
# when making it.
#
# It is None when not known, as in a compiled specification, and is
# not part of what makes two nodes equal.
Location = Tuple[int, int, int]

# The pragmas of a module, an assignment, a member or a field of an
# object class: the comments ``--@ key = value`` on the lines before
# it, as pairs of a key and a value in the order they are written. A
# key is only there once, so ``dict(pragmas)`` loses nothing. A pragma
# with no ``=`` has the value ``''``.
#
# It is None when there are none, and in a compiled specification,
# which has none.
Pragmas = Tuple[Tuple[str, str], ...]


@dataclass(frozen=True, kw_only=True)
class Node:
    """Base class of all syntax tree nodes."""


@dataclass(frozen=True, kw_only=True)
class ExtensionMarker(Node):
    """The ``...`` in a member list, an enumeration or a constraint."""


@dataclass(frozen=True, kw_only=True)
class Identifier(Node):
    """A value given by name: a reference to a value, or an identifier
    of an enumeration, a named number or a named bit. Which one
    depends on the type it is a value of.

    """

    name: str


@dataclass(frozen=True, kw_only=True)
class Min(Node):
    """``MIN`` as the lower bound of a range."""


@dataclass(frozen=True, kw_only=True)
class Max(Node):
    """``MAX`` as the upper bound of a range."""


@dataclass(frozen=True, kw_only=True)
class BinaryString(Node):
    """``'0110'B``, with `bits` as ``'0110'``."""

    bits: str


@dataclass(frozen=True, kw_only=True)
class HexString(Node):
    """``'1f'H``, with `digits` as ``'1f'``."""

    digits: str


@dataclass(frozen=True, kw_only=True)
class UnsupportedValue(Node):
    """A value the parser does not support, such as a ``SEQUENCE``
    value.

    """


@dataclass(frozen=True, kw_only=True)
class Null(Node):
    """``NULL``."""


@dataclass(frozen=True, kw_only=True)
class PlusInfinity(Node):
    """``PLUS-INFINITY``."""


@dataclass(frozen=True, kw_only=True)
class MinusInfinity(Node):
    """``MINUS-INFINITY``."""


@dataclass(frozen=True, kw_only=True)
class NotANumber(Node):
    """``NOT-A-NUMBER``."""


@dataclass(frozen=True, kw_only=True)
class NamedValue(Node):
    """A value with a name. What the name is depends on the type it
    is a value of: the alternative of a choice in ``name : value``, a
    member of a sequence or a set in ``{name value, ...}``, or a
    component of an object identifier in ``{name(value) ...}``.

    ``type`` is that of a value of an open type, ``T : v``, of which
    ``name`` is the type as it is written: the type, as it is found, which
    only the compiler writes, in a default of a compiled specification.

    """

    name: str
    value: Any
    type: Any = None


@dataclass(frozen=True, kw_only=True)
class SequenceValue(Node):
    """A value in braces with every item named, as of a sequence or a
    set: ``{name value, ...}``.

    """

    members: Tuple[NamedValue, ...]


@dataclass(frozen=True, kw_only=True)
class NamedNumber(Node):
    """A named number of an ``INTEGER``, a named bit of a ``BIT
    STRING`` or an item of an enumeration.

    """

    name: str
    number: Union[int, Identifier]


# A value:
#
# - A number, a boolean or a character string as an integer, a float,
#   a boolean or a string. A string is never a reference.
# - Identifier, BinaryString, HexString, Null, PlusInfinity,
#   MinusInfinity or NotANumber.
# - NamedValue as the value of a choice.
# - SequenceValue for a value in braces with every item named.
# - A tuple of values for any other value in braces, such as a list
#   of values, a list of named bits or an object identifier, of which
#   a component with both a name and a number is a NamedValue.
# - UnsupportedValue.
Value = Any


@dataclass(frozen=True, kw_only=True)
class Excluded(Node):
    """A bound that is not part of its range, as the lower one in
    ``1<..5``.

    """

    value: Any


@dataclass(frozen=True, kw_only=True)
class Range(Node):
    """``lower..upper``, with values, Min, Max or any of them as
    Excluded as bounds.

    """

    lower: Any
    upper: Any


@dataclass(frozen=True, kw_only=True)
class Tag(Node):
    """``[tag_class number] mode``, for example ``[APPLICATION 1]
    IMPLICIT``.

    """

    number: Union[int, Identifier]
    tag_class: str | None = None
    mode: str | None = None


@dataclass(frozen=True, kw_only=True)
class ObjectField(Node):
    """A field of an object and what it is set to, by the kind of the
    field in its class: a type for a type field such as ``&Type``, a
    value for a value field such as ``&id``, an Identifier or an Object
    for an object field such as ``&error``, and an ObjectSet for an
    object-set field such as ``&Errors``. An object that could not be
    read with its class is an UnresolvedObject.

    A value is read with the type of its field, as a value of that type
    is in a ValueAssignment or a default of a Member, and is any of the
    shapes of a value: ``TRUE`` of a BOOLEAN is True and ``"TRUE"`` of
    an IA5String the string, ``1.5`` stays a float whatever the type,
    an item of an ENUMERATED is an Identifier, an OBJECT IDENTIFIER a
    tuple of its components. A setting the compiler can not read, as
    ``e1.&code`` (X.681 15), is an UnsupportedValue. If the class is not
    known, a value is read as it looks, without a type.

    """

    name: str
    setting: Union["Type", Value]


@dataclass(frozen=True, kw_only=True)
class Object(Node):
    """An object defined in place, as in ``{&id 1, &Type INTEGER}``, or
    the same given with the syntax defined by its class.

    """

    fields: Tuple[ObjectField, ...]


@dataclass(frozen=True, kw_only=True)
class UnresolvedObject(Node):
    """An object given with the syntax defined by its class, which
    could not be found or which syntax it does not match. `source` is
    its text without the braces.

    """

    source: str


# A member of an object set: the name of an object or object set, an
# extension marker, an object defined in place, or an UnsupportedValue
# for members with EXCEPT, ALL EXCEPT, ^ or INTERSECTION, which are not
# supported.
ObjectSetMember = Union[
    str, ExtensionMarker, Object, UnresolvedObject, UnsupportedValue
]


@dataclass(frozen=True, kw_only=True)
class ObjectSet(Node):
    """An object set given in place, as in the actual parameter
    ``{Objects | object, ...}``, or as the setting or the default of an
    object-set field.

    """

    members: Tuple[ObjectSetMember, ...]


@dataclass(frozen=True, kw_only=True)
class ElementConstraint(Node):
    """The constraint of the elements of a ``SEQUENCE OF`` or a ``SET
    OF`` in ``WITH COMPONENT``: any of the constraints of a type.

    """

    size: Tuple["ConstraintElement", ...] | None = None
    restricted_to: Tuple["ConstraintElement", ...] | None = None
    permitted_alphabet: Tuple["ConstraintElement", ...] | None = None
    with_components: Tuple["WithComponentsItem", ...] | None = None
    with_component: Tuple["WithComponentItem", ...] | None = None
    containing: Union["Type", None] = None
    # The single values a string may have, as in Type.
    single_values: Tuple[Union[str, "ExtensionMarker"], ...] | None = None


@dataclass(frozen=True, kw_only=True)
class ComponentConstraint(ElementConstraint):
    """The constraint of a component in ``WITH COMPONENTS``: any of the
    constraints of a type, and `presence` as ``'PRESENT'`` or
    ``'ABSENT'``.

    """

    name: str
    presence: str | None = None


# An item of a ``WITH COMPONENTS`` as the compiler has worked it out: an
# alternative, with the constraints of components of different names, or
# an extension marker if it is extensible. A value satisfies it if it
# satisfies all the constraints of any of the alternatives.
WithComponentsItem = Union[Tuple[ComponentConstraint, ...], ExtensionMarker]

# An item of a ``WITH COMPONENT`` as the compiler has worked it out: an
# alternative, with the constraints of the elements, or an extension
# marker if it is extensible. A value satisfies it if all its elements
# satisfy the constraints of the same alternative.
WithComponentItem = Union[ElementConstraint, ExtensionMarker]


# A value, size or permitted alphabet constraint element: a single
# value, a range, a type for a contained subtype, or an extension
# marker.
ConstraintElement = Union[Range, ExtensionMarker, "Type", Value]


@dataclass(frozen=True, kw_only=True)
class JerTextChange(Node):
    """An item of the list of a ``TEXT`` instruction (X.697 18.1.1): the
    identifier of an item of the enumeration, or None for ``ALL``, and
    what it is written as: a string as `text`, or a keyword telling how
    the case of the identifier is changed, as ``'UPPERCASED'``, as
    `keyword`.

    """

    identifier: str | None = None
    text: str | None = None
    keyword: str | None = None


@dataclass(frozen=True, kw_only=True)
class JerInstruction(Node):
    """A JER encoding instruction as written (X.697 9.1), in a syntax tree
    only: `instruction` is its keyword, as ``'UNWRAPPED'``, ``'OBJECT'``,
    ``'ARRAY'``, ``'NAME'``, ``'TEXT'`` or ``'BASE64'``, and `negated`
    tells ``NOT``. The new name of ``NAME AS`` is a string as `name`, or
    a keyword as `keyword`, as ``'UPPERCASED'``, and `changes` is the list
    of ``TEXT``.

    """

    instruction: str
    negated: bool = False
    name: str | None = None
    keyword: str | None = None
    changes: Tuple[JerTextChange, ...] | None = None
    location: Location | None = field(default=None, compare=False)


@dataclass(frozen=True, kw_only=True)
class JerTargetedInstruction(Node):
    """An instruction of a JER encoding control section and its targets
    (X.697 11, 12), in a syntax tree only: ``'ALL'`` and names of built-in
    types, as ``'SET OF'``, as `targets`, and the modules of ``ALL
    IMPORTS FROM`` as `imports_from`.

    """

    instruction: JerInstruction
    targets: Tuple[str, ...] = ()
    imports_from: Tuple[str, ...] = ()


@dataclass(frozen=True, kw_only=True)
class JerInstructions(Node):
    """The final JER encoding instructions of a type (X.697 13), as the
    compiler works them out, in a compiled specification of version 3.0.

    `unwrapped` is that of ``UNWRAPPED``: the kinds of JSON values each
    alternative of the CHOICE is written as, in the order they are
    defined in, as bits: 1 null, 2 a boolean, 4 a number, 8 a string, 16
    an array and 32 an object. `name` is the name ``NAME`` gives the
    member of which this is the type, and `text` what ``TEXT`` makes each
    item of the enumeration, in the order they are defined in.

    A type with them has those alone, none if it is an empty node. A
    reference without them has those of the type it refers to, but
    `name`, which is never taken from it.

    """

    unwrapped: Tuple[int, ...] | None = None
    object: bool = False
    array: bool = False
    base64: bool = False
    name: str | None = None
    text: Tuple[str, ...] | None = None


@dataclass(frozen=True, kw_only=True)
class TableConstraint(Node):
    """``({ObjectSet})`` or ``({ObjectSet}{@component})`` on a field of
    an object class: the objects it is restricted to, and the
    components selecting one of them.

    """

    object_set: str
    component_ids: Tuple[str, ...] | None = None


@dataclass(frozen=True, kw_only=True)
class ElementSetSpecs(Node):
    """A constraint of sets of values, as written in parentheses: the root,
    and if it is extensible, the additions.

    """

    root: "ElementSet"
    extensible: bool = False
    additions: Union["ElementSet", None] = None


@dataclass(frozen=True, kw_only=True)
class SetUnion(Node):
    """The values of any of the sets: ``|`` or ``UNION``."""

    elements: Tuple["ElementSet", ...]


# The kind is ``Union``, which is also the name of ``typing.Union``.
SetUnion.__name__ = SetUnion.__qualname__ = "Union"


@dataclass(frozen=True, kw_only=True)
class Intersection(Node):
    """The values of all of the sets: ``^`` or ``INTERSECTION``."""

    elements: Tuple["ElementSet", ...]


@dataclass(frozen=True, kw_only=True)
class Except(Node):
    """The values of `elements` but those of `exclusions`."""

    elements: "ElementSet"
    exclusions: "ElementSet"


@dataclass(frozen=True, kw_only=True)
class All(Node):
    """``ALL EXCEPT`` the values of `exclusions`."""

    exclusions: "ElementSet"


@dataclass(frozen=True, kw_only=True)
class SizeConstraint(Node):
    """``SIZE`` and the constraint of the sizes."""

    constraint: "Constraint"


@dataclass(frozen=True, kw_only=True)
class PermittedAlphabet(Node):
    """``FROM`` and the constraint of the characters."""

    constraint: "Constraint"


@dataclass(frozen=True, kw_only=True)
class ContainedSubtype(Node):
    """The values of a type, with ``INCLUDES`` or not."""

    type: "Type"
    includes: bool = False


@dataclass(frozen=True, kw_only=True)
class PatternConstraint(Node):
    """``PATTERN`` and its value."""

    value: Value


@dataclass(frozen=True, kw_only=True)
class InnerTypeConstraint(Node):
    """``WITH COMPONENT`` and the constraint of the elements."""

    constraint: "Constraint"


@dataclass(frozen=True, kw_only=True)
class NamedConstraint(Node):
    """A component in ``WITH COMPONENTS``: its constraints, each applied with
    those before it, and its presence as ``'PRESENT'``, ``'ABSENT'`` or
    ``'OPTIONAL'``.

    """

    name: str
    constraints: Tuple["Constraint", ...] | None = None
    presence: str | None = None


@dataclass(frozen=True, kw_only=True)
class InnerTypeConstraints(Node):
    """``WITH COMPONENTS``, of which a partial one starts with ``...``."""

    partial: bool = False
    components: Tuple[NamedConstraint, ...]


@dataclass(frozen=True, kw_only=True)
class ContentsConstraint(Node):
    """``CONTAINING`` a type, and ``ENCODED BY`` a value."""

    type: Union["Type", None] = None
    encoded_by: Value = None


@dataclass(frozen=True, kw_only=True)
class UserDefinedConstraint(Node):
    """``CONSTRAINED BY { ... }``."""


@dataclass(frozen=True, kw_only=True)
class UnsupportedConstraint(Node):
    """A table constraint of a set of objects that is not given by name."""


# An element of a set of values: a single value, a range, or one of the
# constraints above.
ElementSet = Any

# A constraint as written in parentheses after a type.
Constraint = Union[
    ElementSetSpecs,
    TableConstraint,
    ContentsConstraint,
    UserDefinedConstraint,
    UnsupportedConstraint,
]


@dataclass(frozen=True, kw_only=True)
class Type(Node):
    """Base class of all types, holding what applies to any of them.

    The constraints are ``None`` when not present.

    """

    tag: Tag | None = None
    size: Tuple[ConstraintElement, ...] | None = None
    restricted_to: Tuple[ConstraintElement, ...] | None = None
    permitted_alphabet: Tuple[ConstraintElement, ...] | None = None
    with_components: Tuple[WithComponentsItem, ...] | None = None
    with_component: Tuple[WithComponentItem, ...] | None = None
    table: TableConstraint | None = None
    parameters: Tuple["Parameter", ...] | None = None
    actual_parameters: Tuple["ActualParameter", ...] | None = None
    # The module its references to types and object classes are found
    # in, if not the one it is found in itself. Only in a compiled
    # specification.
    module_name: str | None = None
    # The constraints as they are written, each applied with those before
    # it. Only in a syntax tree: a compiled specification has what the
    # compiler made of them in the fields above.
    constraints: Tuple[Constraint, ...] | None = None
    # The single values of a restricted character string type, each once
    # and in order, with an ExtensionMarker last if the constraint that
    # has them is extensible, when its constraints permit those alone.
    # Only in a compiled specification, of version 2.2: no runtime
    # checks them, and the schemas of asnkitcc schema tell them.
    single_values: Tuple[Union[str, "ExtensionMarker"], ...] | None = None
    # The values a REAL may have, as the compiler works them out of its
    # constraints: numbers, ranges of them and the special values, as
    # the values of JER tell them, with an UnsupportedValue if they may
    # be more than the REAL permits, and an ExtensionMarker last if they
    # are extensible. Only in a compiled specification, of version 2.2:
    # no runtime checks them, and the schemas of asnkitcc schema tell
    # them. restricted_to keeps the constraint as it is written.
    real_values: Tuple[ConstraintElement, ...] | None = None
    # The JER encoding instructions of the encoding prefixes of the type,
    # as written, the outermost first. Only in a syntax tree, of version
    # 1.3.
    encoding_prefixes: Tuple[JerInstruction, ...] | None = None
    # The final JER encoding instructions of the type. Only in a compiled
    # specification, of version 3.0.
    jer: JerInstructions | None = None


@dataclass(frozen=True, kw_only=True)
class Parameter(Node):
    """A parameter of a parameterized type. Its governor is the type
    its value is of, or a reference to the class its object or object
    set is of, and ``None`` for a type.

    """

    name: str
    governor: Type | None = None


# A type, an object set, an object or a value.
ActualParameter = Union[Type, ObjectSet, Object, UnresolvedObject, Value]


@dataclass(frozen=True, kw_only=True)
class BuiltinType(Type):
    """A built-in type without any syntax of its own, for example
    ``BOOLEAN``, ``OCTET STRING`` and ``UTF8String``.

    """

    name: str


@dataclass(frozen=True, kw_only=True)
class ReferencedType(Type):
    """A reference to a type defined elsewhere, or to an object class
    field such as ``ALGORITHM.&id``.

    """

    name: str


@dataclass(frozen=True, kw_only=True)
class IntegerType(Type):
    named_numbers: Tuple[NamedNumber, ...] | None = None


@dataclass(frozen=True, kw_only=True)
class BitStringType(Type):
    named_bits: Tuple[NamedNumber, ...] | None = None


@dataclass(frozen=True, kw_only=True)
class EnumeratedType(Type):
    values: Tuple[Union[NamedNumber, ExtensionMarker], ...]


@dataclass(frozen=True, kw_only=True)
class Member(Node):
    """A named component of a ``SEQUENCE``, ``SET`` or ``CHOICE``."""

    name: str
    type: Type
    optional: bool = False
    # None if it has no default.
    default: Value = None
    location: Location | None = field(default=None, compare=False)
    pragmas: Pragmas | None = None


@dataclass(frozen=True, kw_only=True)
class ComponentsOf(Node):
    """``COMPONENTS OF type_name``."""

    type_name: str


@dataclass(frozen=True, kw_only=True)
class ExtensionAdditionGroup(Node):
    """``[[ ... ]]``."""

    members: Tuple["MemberListItem", ...]


MemberListItem = Union[Member, ComponentsOf, ExtensionMarker, ExtensionAdditionGroup]


@dataclass(frozen=True, kw_only=True)
class SequenceType(Type):
    members: Tuple[MemberListItem, ...]


@dataclass(frozen=True, kw_only=True)
class SetType(Type):
    members: Tuple[MemberListItem, ...]


@dataclass(frozen=True, kw_only=True)
class ChoiceType(Type):
    members: Tuple[MemberListItem, ...]


@dataclass(frozen=True, kw_only=True)
class SequenceOfType(Type):
    element: Type
    element_name: str | None = None


@dataclass(frozen=True, kw_only=True)
class SetOfType(Type):
    element: Type
    element_name: str | None = None


@dataclass(frozen=True, kw_only=True)
class AnyDefinedByChoice(Node):
    """The type to use when the member defining it has given value."""

    value: Any
    type: Type


@dataclass(frozen=True, kw_only=True)
class AnyDefinedByType(Type):
    """``ANY DEFINED BY value``, with `value` as the name of a member.
    The choices are not part of a specification; they are added when
    compiling.

    """

    value: str
    choices: Tuple[AnyDefinedByChoice, ...] = ()


@dataclass(frozen=True, kw_only=True)
class TypeAssignment(Node):
    name: str
    type: Type
    location: Location | None = field(default=None, compare=False)
    pragmas: Pragmas | None = None


@dataclass(frozen=True, kw_only=True)
class ValueAssignment(Node):
    """A value assignment. `type` is the name of its type."""

    name: str
    type: str
    value: Value
    location: Location | None = field(default=None, compare=False)
    pragmas: Pragmas | None = None


@dataclass(frozen=True, kw_only=True)
class ObjectAssignment(Node):
    """`object` is an object defined in place, an Identifier
    referencing another object, or an UnsupportedValue.

    `parameters` are the dummy parameters of a parameterized object,
    as ``po{C:x}`` has, whose names may be in `object`, and
    `actual_parameters` those its class is given, as
    ``p PC{INTEGER}`` has, as of a type.

    """

    name: str
    class_name: str
    object: Union[Object, UnresolvedObject, Identifier, UnsupportedValue]
    location: Location | None = field(default=None, compare=False)
    pragmas: Pragmas | None = None
    parameters: Tuple[Parameter, ...] | None = None
    actual_parameters: Tuple[ActualParameter, ...] | None = None


@dataclass(frozen=True, kw_only=True)
class ObjectClassField(Node):
    """A field of an object class (X.681 9).

    `type` is the type of a value field, the BuiltinType ``OpenType``
    of a type field, and the ReferencedType that names the class of an
    object field or an object-set field. `class_name` is the name of
    that class, and None for any other field.

    `default` is what ``DEFAULT`` gives, as a setting of the field is
    (see ObjectField): a type for a type field, a value for a value
    field, read with the type of the field, an Identifier or an Object
    for an object field, and an ObjectSet for an object-set field. None
    if it has no default.

    A compiled specification has none of `class_name`, `optional`,
    `unique` and `default`.

    """

    name: str
    type: Type
    location: Location | None = field(default=None, compare=False)
    pragmas: Pragmas | None = None
    class_name: str | None = None
    optional: bool = False
    unique: bool = False
    default: Union[Type, Object, UnresolvedObject, ObjectSet, Identifier, Value] = None


@dataclass(frozen=True, kw_only=True)
class OptionalGroup(Node):
    """``[ ... ]`` in the syntax of an object class."""

    tokens: Tuple[Union[str, "OptionalGroup"], ...]


@dataclass(frozen=True, kw_only=True)
class ObjectClassAssignment(Node):
    """`syntax` is what ``WITH SYNTAX`` gives: words, ``','`` and
    field names such as ``'&id'``, and optional groups of those. It
    is ``None`` when the class has no syntax of its own.

    `parameters` are the dummy parameters of a parameterized class, as
    ``PC{T}`` has. A compiled specification never has them.

    """

    name: str
    fields: Tuple[ObjectClassField, ...]
    syntax: Tuple[Union[str, OptionalGroup], ...] | None = None
    location: Location | None = field(default=None, compare=False)
    pragmas: Pragmas | None = None
    parameters: Tuple[Parameter, ...] | None = None


@dataclass(frozen=True, kw_only=True)
class ObjectSetAssignment(Node):
    """`parameters` and `actual_parameters` are as those of an
    ObjectAssignment.

    """

    name: str
    class_name: str
    members: Tuple[ObjectSetMember, ...]
    location: Location | None = field(default=None, compare=False)
    pragmas: Pragmas | None = None
    parameters: Tuple[Parameter, ...] | None = None
    actual_parameters: Tuple[ActualParameter, ...] | None = None


@dataclass(frozen=True, kw_only=True)
class Import(Node):
    """``symbols FROM module``."""

    module: str
    symbols: Tuple[str, ...]


@dataclass(frozen=True, kw_only=True)
class Module(Node):
    name: str
    tags: str | None = None
    extensibility_implied: bool = False
    imports: Tuple[Import, ...] = ()
    types: Tuple[TypeAssignment, ...] = ()
    values: Tuple[ValueAssignment, ...] = ()
    objects: Tuple[ObjectAssignment, ...] = ()
    object_classes: Tuple[ObjectClassAssignment, ...] = ()
    object_sets: Tuple[ObjectSetAssignment, ...] = ()
    location: Location | None = field(default=None, compare=False)
    pragmas: Pragmas | None = None
    # The default encoding reference, as ``'JER'`` of ``JER
    # INSTRUCTIONS``, if it is not TAG (X.680 13.5), and the instructions
    # of the JER encoding control section, in their order (X.697 11). Of
    # version 1.3.
    encoding_default: str | None = None
    encoding_control: Tuple[JerTargetedInstruction, ...] | None = None


@dataclass(frozen=True, kw_only=True)
class SyntaxTree(Node):
    """Root of the tree: all modules of a specification."""

    modules: Tuple[Module, ...]


@dataclass(frozen=True, kw_only=True)
class CompiledModule(Node):
    name: str
    types: Tuple[TypeAssignment, ...] = ()
    object_classes: Tuple[ObjectClassAssignment, ...] = ()


@dataclass(frozen=True, kw_only=True)
class CompiledSpecification(Node):
    """A specification resolved to what encoding and decoding its
    types needs, which is what an ``.asni`` file holds.

    Unlike in a syntax tree:

    - Every type is what it is with ``COMPONENTS OF``,
      ``EXTENSIBILITY IMPLIED``, the tagging of its module and any
      actual parameters applied. No type has parameters.

    - Sizes, ranges, tags, named numbers, named bits and enumeration
      numbers are numbers, never an :class:`Identifier`.

    - A reference to a type or object class of another module tells
      which in `module_name`.

    - There are only types and object classes.

    """

    modules: Tuple[CompiledModule, ...]
