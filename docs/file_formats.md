# File formats

This is the specification of the two files a parsed ASN.1
specification is stored in. It is written for those reading or
writing them without this package, in C, Rust or anything else.

> **Note:** This document, with its code blocks, is licensed under the Apache License 2.0. See `LICENSE-COMPILER` in the root of the repository.

> **Note:** This describes versions 2.2 and 3.0 of `.asni` and version 1.3 of `.asnst`. [Not yet specified](#not-yet-specified) lists what is missing.

## The two files

- `.asni` — A compiled specification: all that is needed to encode and decode
  its types, with nothing left to look up or work out. It is what a
  runtime loads, and it is made to be small and simple to read.

- `.asnst` — A syntax tree: everything found in a specification, as it is
  written. It is what plugins are given, with the text of the ASN.1
  files it was made from and where in them things are found. Its
  size matters less than how easy it is to look at. A runtime never
  loads one. It is compiled to an `.asni` file first.

Both hold nodes of the same kinds. They differ in which kinds are
found in them, in how a node is written and in what is around the
nodes: an `.asni` file has a header a small device can check, and
an `.asnst` file is [nothing but CBOR](#syntax-tree-files).

## Media types

| File | Media type | Extension |
|---|---|---|
| Compiled specification | `application/vnd.asnkit.asni` | `.asni` |
| Syntax tree | `application/vnd.asnkit.asnst+cbor` | `.asnst` |

These are claimed for the two files, in the vendor tree of RFC 6838,
and are not registered with IANA yet. Neither takes parameters.

An `.asnst` file has the suffix `+cbor`, as it is nothing but CBOR
and anything that reads CBOR can read it. An `.asni` file has no
suffix: its header comes before the CBOR.

A file has the same media type whatever its version. One
that sends a file, as over HTTP, gives its media type. One that receives
it does not rely on the media type, nor on the extension, but on what
is in the file: an `.asni` file begins with the four bytes
`41 53 4E 49` (`ASNI` in ASCII), and an `.asnst` file is a CBOR map
whose `format` is `asnst`.

## Layout

This is the layout of a version 2.2 or 3.0 `.asni` file. All numbers of
more than one byte have the most significant byte first.

| Offset | Bytes | What |
|---|---|---|
| 0 | 4 | `ASNI` in ASCII. |
| 4 | 1 | Major version, 2, or 3 if the file has [JER encoding instructions](#jer-encoding-instructions). |
| 5 | 1 | Minor version, currently 2 of version 2 and 0 of version 3: the lowest one that has all the file holds (see [Versions](#versions)). |
| 6 | 4 | The [CRC-32](#crc-32) of every byte from offset 10 to the end. |
| 10 | variable | The [metadata](#metadata), as one CBOR map. |
| after metadata | variable | The [nodes](#nodes), as one CBOR item. |

The fixed header is 10 bytes. Nothing follows the nodes. A reader
rejects a file with anything after them.

Version 1 files are rejected as an unsupported version. Recompile the
ASN.1 sources to make version 2 files. Signing, encryption, nonces and
binding are not part of the format. Authentication, confidentiality and
replay protection belong in the system that distributes the file, such
as a firmware update or patching system.

> **Note:** 2.0.0-rc4 wrote version 2.0 files with two bytes of flags
> at offset 6, and the metadata at offset 8. Those files are not
> version 2.0 files as told here, and a reader rejects them, most often
> as corrupt. Recompile them. Release candidates of a new major version
> make no promise of compatibility with each other.

## CRC-32

The four bytes at offset 6 are the CRC-32 of the rest of the file, the
metadata and the nodes, as an unsigned number with its most
significant byte first. It is the CRC-32 of zlib, gzip and PNG
(CRC-32/ISO-HDLC): the polynomial `0x04C11DB7`, reflected, starting
from `0xFFFFFFFF`, and with the result XORed with `0xFFFFFFFF`. The
CRC-32 of the nine bytes `123456789` is `0xCBF43926`. Python has it as
`zlib.crc32()`.

A reader computes the CRC-32 of every byte after offset 10, and
rejects the file if it is not the one in the header, before it reads
any of the CBOR. A file that is cut short, has bytes added to it or has
any of them changed after the header is so rejected as corrupt, and
never parsed.

The magic and the version are not covered: a reader checks them
itself, and a later minor version of a file stays readable without the
CRC-32 changing.

The CRC-32 tells a file that is corrupt, as by a bad storage or
transfer. It is not authentication: anyone who changes a file can
compute its CRC-32 again. A reader treats a file as being as trusted as
where it came from.

## Order of checks

A reader checks a file in this order, and stops at the first check
that fails:

1. The fixed header: its length, the four first bytes and the major
   version.
2. The CRC-32 of the rest of the file.
3. The metadata as CBOR.
4. The nodes as CBOR, then that nothing follows them.

Parsing limits apply to both the metadata and the nodes.

## Syntax tree files

An `.asnst` file is one CBOR map and nothing else, so that a plugin
needs nothing but something that reads CBOR to read it. The map has:

- `format` — The text string `asnst`.

- `version` — A list of the major and the minor version, `[1, 2]`, or
  `[1, 3]` if the tree has encoding instructions.
- `metadata` — The [metadata](#metadata).

- `tree` — The [nodes](#nodes), in [the readable form](#the-readable-form).

A reader ignores the keys it does not know of. It rejects a file of
another major version.

## Metadata

The metadata is a CBOR map with text strings as keys. Keys are
optional. A reader ignores those it does not know of.

- `generator` — A text string naming what wrote the file and its version.

- `sources` — A list of the ASN.1 files the file was made from, in the order
  they were parsed. Each is a map with any of:

  - `name` — The name of the file, without its folder.
  - `sha256` — The SHA-256 digest of its text encoded as UTF-8, as 64
    lowercase hexadecimal digits.

  - `text` — Its text. An `.asnst` file has it unless told otherwise. An
    `.asni` file never does.

- `other` — A map of anything else those making the file want it to tell.

A reader rejects a file with one of these keys of another type than
told here. `bound_to`, which 2.0.0-rc4 wrote, is a key it does not
know of, and ignores.

## CBOR

The metadata and the nodes are CBOR (RFC 8949), of which only this is
used:

- Unsigned and negative integers. Those that do not fit in 64 bits
  are bignums, with tag 2 or 3.

- Floating point numbers. A writer only writes those of 64 bits. A
  reader accepts those of 16, 32 and 64 bits.

- Text strings of a known length, as UTF-8.

- `false`, `true` and `null`.

- Arrays of a known length.

- Maps of a known length, with text strings as keys.

There are no byte strings but those of a bignum, nothing of
indefinite length and no other tags.

- A writer writes integers, lengths and floats in as few bytes as
  they take. A reader also takes them in more bytes.

- A map has no key twice. A reader rejects a map that has, or takes
  the last of them, as the reader of this package does. It never takes
  another one, so that two readers never read a file differently.

- A reader takes arrays and maps nested 64 deep, the outermost counted
  as 1, and may reject one nested deeper, as the reader of this
  package does. The metadata and the nodes are counted each on their
  own. A file nested deeper is not one that every reader loads.

## Nodes

What a file holds is a tree of nodes. A node is of a kind and has
fields, which hold text strings, numbers, booleans, other nodes and
lists of any of those. [Kinds of nodes](#kinds-of-nodes) lists them.

The top node of an `.asni` file is a `CompiledSpecification` and
that of an `.asnst` file is a `SyntaxTree`.

A node is written in one of two forms.

### The compact form

This is the form of an `.asni` file.

- A node is an array of the number of its kind followed by its
  fields, in the order of [Kinds of nodes](#kinds-of-nodes).

- A field that is what it is by default is `null`. The default of
  each field is in [Kinds of nodes](#kinds-of-nodes).

- Fields that are `null` last in the array are left out. A node
  with nothing but such fields is an array of the number of its kind
  alone.

- A list is an array of 0 followed by its items. No kind of node has
  the number 0, which is how a list is told from a node.

- A text string, a number or a boolean is itself.

A reader takes a field that is `null` or left out as its default.
It ignores fields after those it knows of, which are those of a later
minor version. It rejects a kind of node it does not know of.

This is `A ::= SEQUENCE { a INTEGER (0..7), b BOOLEAN OPTIONAL }`
in a module `Foo`, shown as JSON:

```text
[1,                                    CompiledSpecification
  [0,                                    modules
    [2, "Foo",                           CompiledModule
      [0,                                  types
        [3, "A",                           TypeAssignment
          [15,                               SequenceType
            [0,                                members
              [4, "a",                         Member
                [12, null, null, null,           IntegerType
                  [0, [6, 0, 7]]]],                restricted_to: Range
              [4, "b",                         Member
                [10, "BOOLEAN"],                 BuiltinType
                true]]]]]]]]                     optional
```

It is 50 bytes as CBOR.

### The readable form

This is the form of an `.asnst` file.

- A node is a map with the name of its kind as `kind` and each of
  its fields by name.

- A field that is `null` is left out. Any other field is there,
  also when it is what it is by default.

- A list is an array of its items.

A reader ignores the fields it does not know of, which are those of a
later minor version. It rejects a kind of node it does not know of.

This is `A ::= INTEGER` in a module `Foo`, shown as JSON:

```text
{"kind": "SyntaxTree",
 "modules": [
   {"kind": "Module",
    "name": "Foo",
    "extensibility_implied": false,
    "imports": [],
    "types": [
      {"kind": "TypeAssignment",
       "name": "A",
       "type": {"kind": "IntegerType"},
       "location": [0, 1, 27]}],
    "values": [],
    "objects": [],
    "object_classes": [],
    "object_sets": [],
    "location": [0, 1, 1]}]}
```

## Kinds of nodes

The number of a kind is what tells it in the compact form, and its
fields are in the order they have in that form. A field with a
default has it after `=`.

*type fields* stands for the fields all types have, in this order and
all `null` by default: `tag`, `size`, `restricted_to`,
`permitted_alphabet`, `with_components`, `with_component`,
`table`, `parameters`, `actual_parameters`, `module_name`,
`constraints`, `single_values`, `real_values`, `encoding_prefixes`
and `jer`.

*constraint fields* stands for `size`, `restricted_to`,
`permitted_alphabet`, `with_components`, `with_component`,
`containing` and `single_values`, all `null` by default.

<!-- kinds-begin -->

| No. | Kind | Fields |
|---|---|---|
| 1 | CompiledSpecification | modules |
| 2 | CompiledModule | name, types = [], object_classes = [] |
| 3 | TypeAssignment | name, type, location = null, pragmas = null |
| 4 | Member | name, type, optional = false, default = null, location = null, pragmas = null |
| 5 | Tag | number, tag_class = null, mode = null |
| 6 | Range | lower, upper |
| 7 | NamedNumber | name, number |
| 8 | ExtensionMarker | -- |
| 9 | ExtensionAdditionGroup | members |
| 10 | BuiltinType | name, *type fields* |
| 11 | ReferencedType | name, *type fields* |
| 12 | IntegerType | named_numbers = null, *type fields* |
| 13 | BitStringType | named_bits = null, *type fields* |
| 14 | EnumeratedType | values, *type fields* |
| 15 | SequenceType | members, *type fields* |
| 16 | SetType | members, *type fields* |
| 17 | ChoiceType | members, *type fields* |
| 18 | SequenceOfType | element, element_name = null, *type fields* |
| 19 | SetOfType | element, element_name = null, *type fields* |
| 20 | Min | -- |
| 21 | Max | -- |
| 22 | Identifier | name |
| 23 | HexString | digits |
| 24 | BinaryString | bits |
| 25 | Null | -- |
| 26 | PlusInfinity | -- |
| 27 | MinusInfinity | -- |
| 28 | NotANumber | -- |
| 29 | NamedValue | name, value, type = null |
| 30 | SequenceValue | members |
| 31 | UnsupportedValue | -- |
| 32 | Excluded | value |
| 33 | TableConstraint | object_set, component_ids = null |
| 34 | ComponentConstraint | name, presence = null, *constraint fields* |
| 35 | ElementConstraint | *constraint fields* |
| 36 | AnyDefinedByType | value, choices = [], *type fields* |
| 37 | AnyDefinedByChoice | value, type |
| 38 | ComponentsOf | type_name |
| 39 | ObjectClassAssignment | name, fields, syntax = null, location = null, pragmas = null, parameters = null |
| 40 | ObjectClassField | name, type, location = null, pragmas = null, class_name = null, optional = false, unique = false, default = null |
| 41 | SyntaxTree | modules |
| 42 | Module | name, tags = null, extensibility_implied = false, imports = [], types = [], values = [], objects = [], object_classes = [], object_sets = [], location = null, pragmas = null, encoding_default = null, encoding_control = null |
| 43 | Import | module, symbols |
| 44 | ValueAssignment | name, type, value, location = null, pragmas = null |
| 45 | ObjectAssignment | name, class_name, object, location = null, pragmas = null, parameters = null, actual_parameters = null |
| 46 | ObjectSetAssignment | name, class_name, members, location = null, pragmas = null, parameters = null, actual_parameters = null |
| 47 | Object | fields |
| 48 | ObjectField | name, setting |
| 49 | UnresolvedObject | source |
| 50 | ObjectSet | members |
| 51 | OptionalGroup | tokens |
| 52 | Parameter | name, governor = null |
| 53 | ElementSetSpecs | root, extensible = false, additions = null |
| 54 | Union | elements |
| 55 | Intersection | elements |
| 56 | Except | elements, exclusions |
| 57 | All | exclusions |
| 58 | SizeConstraint | constraint |
| 59 | PermittedAlphabet | constraint |
| 60 | ContainedSubtype | type, includes = false |
| 61 | PatternConstraint | value |
| 62 | InnerTypeConstraint | constraint |
| 63 | InnerTypeConstraints | partial = false, components |
| 64 | NamedConstraint | name, constraints = null, presence = null |
| 65 | ContentsConstraint | type = null, encoded_by = null |
| 66 | UserDefinedConstraint | -- |
| 67 | UnsupportedConstraint | -- |
| 68 | JerInstructions | unwrapped = null, object = false, array = false, base64 = false, name = null, text = null |
| 69 | JerInstruction | instruction, negated = false, name = null, keyword = null, changes = null, location = null |
| 70 | JerTextChange | identifier = null, text = null, keyword = null |
| 71 | JerTargetedInstruction | instruction, targets = [], imports_from = [] |

<!-- kinds-end -->

### The fields

These are the values of the fields of the kinds of a compiled
specification, where their names do not tell them. A reader rejects a
file with a field of another type than told here.

- `name` of any kind, `module_name` and `element_name` are text strings.
  An `element_name` that is empty is as if there was none.

- `optional`, `extensible`, `includes` and `partial` are booleans.

- `number` of a `Tag` is an integer from 0 to 2^64 - 1. `tag_class` is
  the text string `UNIVERSAL`, `APPLICATION` or `PRIVATE`, and a tag
  with none is context-specific. `mode` is the text string `IMPLICIT`
  or `EXPLICIT`.

- `number` of a `NamedNumber` is a value, as in [Values](#values).
  `named_numbers` of an `IntegerType` and `named_bits` of a
  `BitStringType` are lists of `NamedNumber` nodes, and `values` of an
  `EnumeratedType` a list of `NamedNumber` nodes and an
  `ExtensionMarker`.

- `members` of a `SequenceType`, a `SetType` and a `ChoiceType` is a
  list of `Member`, `ExtensionMarker` and `ExtensionAdditionGroup`
  nodes, and `members` of an `ExtensionAdditionGroup` a list of `Member`
  nodes.

- `type` of a `TypeAssignment`, a `Member`, an `ObjectClassField` and an
  `AnyDefinedByChoice`, and `element` of a `SequenceOfType` and a
  `SetOfType`, are types: nodes of the kinds 10 to 19 and 36.

- `default` of a `Member` is a value, as in [Defaults](#defaults).

- `value` of an `AnyDefinedByType` is the name of the member of the
  same `SEQUENCE` or `SET` that tells its type. `choices` is a list of
  `AnyDefinedByChoice` nodes, of which `value` is an integer for an
  `INTEGER`, a text string for an `OBJECT IDENTIFIER` (as `1.2.3`), the
  name of an item of an `ENUMERATED` or a character string, or a
  boolean. The value of the member is that of a choice if it is equal
  to it.

- `size`, `restricted_to` and `permitted_alphabet` are lists of values,
  `Range` nodes and an `ExtensionMarker`. See [Constraints](#constraints).
  `lower` and `upper` of a `Range` are values, `Min`, `Max` or
  `Excluded`.

- `with_components` is a list of alternatives, each a list of
  `ComponentConstraint` nodes, and an `ExtensionMarker`.
  `with_component` is a list of `ElementConstraint` nodes and an
  `ExtensionMarker`. `presence` of a `ComponentConstraint` is the text
  string `PRESENT` or `ABSENT`. See [Constraints](#constraints).

- `single_values` (version 2.2) is a list of text strings and an
  `ExtensionMarker`. See [Single values of a
  string](#single-values-of-a-string).

- `real_values` (version 2.2) is a list of numbers, special values,
  `Range` nodes, an `UnsupportedValue` and an `ExtensionMarker`. See
  [Values of a REAL](#values-of-a-real).

- `jer` (version 3.0) is a `JerInstructions` node: `unwrapped` a list of
  integers, `object`, `array` and `base64` booleans, `name` a text
  string and `text` a list of text strings. See [JER encoding
  instructions](#jer-encoding-instructions).

- `table` is a `TableConstraint`, with the name of the object set as a
  text string in `object_set` and a list of text strings in
  `component_ids`. `containing` is a type. No runtime here looks at
  either.

- `object_classes` of a `CompiledModule` is a list of
  `ObjectClassAssignment` nodes, and `fields` of one a list of
  `ObjectClassField` nodes. The compiler never writes `syntax` or
  `parameters` in a compiled specification.

- `parameters` of an `ObjectClassAssignment`, an `ObjectAssignment` and
  an `ObjectSetAssignment` are its dummy parameters (X.683 8), as
  `PC{T}`, `po{C:x}` and `PSet{C:x}` have: a list of `Parameter` nodes,
  as those of a type, whose names may be in the class, the object or
  the members of the set. `actual_parameters` of an `ObjectAssignment`
  and an `ObjectSetAssignment` are the actual parameters its class is
  given, as `p PC{INTEGER}` has: a list as that of a `ReferencedType`.
  The parser does not apply either.

- `type` of an `ObjectClassField` is the type of a value field, as
  `&id INTEGER`, and the `BuiltinType` `OpenType` of a type field, as
  `&Type`. Of an object field, as `&error ERROR`, and of an object-set
  field, as `&Errors ERROR`, it is the `ReferencedType` that names the
  class.

- `class_name` of an `ObjectClassField` is the name of that class, as
  a text string, for an object field and an object-set field. Any
  other field has none. Whether a name after a field is that of a
  class or of a type is told by looking it up as the compiler does,
  following imports. A name that is not found is that of a class
  after `&Objects`, and that of a type after `&value`.

- `optional` and `unique` of an `ObjectClassField` are booleans, true
  when the field is `OPTIONAL` or `UNIQUE`. Only a value field can be
  `UNIQUE`. `default` is what `DEFAULT` gives, as a setting of the
  field is (see below): that of a value field is a value of its type.

- `setting` of an `ObjectField` is told by the kind of the field in
  its class. That of a type field is a type, and `Module.Type` is a
  `ReferencedType` with `Module` in `module_name`. That of a value
  field is a value of the type of the field, as a value of that type
  is in a `ValueAssignment` or a `default` of a `Member`: `TRUE` of a
  `BOOLEAN` is `true` and `"TRUE"` the text, an item of an `ENUMERATED`
  an `Identifier`, an `OBJECT IDENTIFIER` a list of its components, a
  `SEQUENCE` a `SequenceValue`, and `1.5` a real number whatever the
  type, never the integer 1. A value field of a class that is not
  found, or a value the parser does not read with its type, is what
  it looks like. A type setting may have a tag, as `[1] INTEGER`, as a
  type anywhere may, and a string may span lines (X.680 12.14). A
  setting in a form the parser knows it does not read, as information
  from objects (`e1.&code`, X.681 15), `INSTANCE OF`, `EMBEDDED PDV`, a
  selection type or a name given actual parameters, as `po{plain}`, in
  an object that otherwise follows the syntax of its class, is an
  `UnsupportedValue`. That of an object field is an `Identifier`, the
  name of an object, or an `Object` in place. That of an object-set
  field is an `ObjectSet`, whose `members` are as those of an
  `ObjectSetAssignment`: names of objects or of object sets as text
  strings, objects in place as `Object` nodes, and an
  `ExtensionMarker` for `...`. A name stays a name. An object that can
  not be read with its class, or whose class is not found, is an
  `UnresolvedObject` with its text, or what it looks like without the
  class.

- A field of a class whose type is another field, as `&value &Type`,
  and a value-set field, as `&Values INTEGER`, are not supported: the
  parser refuses them.

- A member of the `members` of an `ObjectSetAssignment` or an
  `ObjectSet` that has `EXCEPT`, `ALL EXCEPT`, `^` or `INTERSECTION`
  in it, that is objects of objects, as `o.&Errors` (X.681 15), or a
  name given actual parameters, as `Set{o}`, is an `UnsupportedValue`,
  as the compiler does not support them.

- Names are not followed, defaults of classes are not applied, and a
  value is not checked against its type: `CODE 1.5` for an `INTEGER`
  is the real number 1.5. The Rust crate `asnkit-compiler` resolves
  them, and tells what is wrong, with `information_objects()` (see
  [Information objects](plugins.md#information-objects)).

- `pragmas` is a list of [pragmas](#pragmas), each a list of two text
  strings, its key and its value.

What the kinds of a compiled specification mean is told in
[What the nodes mean](#what-the-nodes-mean). The others, which are
only found in syntax trees, are told in `asnkitrt.syntax.nodes` (see
the [reference](index.md)), and those of constraints in
[Constraints in a syntax tree](#constraints-in-a-syntax-tree).

## Constraints in a syntax tree

A syntax tree has the constraints of a type as they are written, in
`constraints`: a list of the constraints in parentheses after the
type, each applied to the type with those before it (X.680 49.1,
50.11). Its `size`, `restricted_to`, `permitted_alphabet`,
`with_components`, `with_component` and `table` are not used, which a
compiled specification has instead, with what the compiler made of the
constraints. A constraint is one of:

- `ElementSetSpecs`, for sets of values (X.680 50): the `root` set, if
  it is `extensible` with `...`, and the `additions` after it.

- `TableConstraint`, for `{ObjectSet}` or `{ObjectSet}{@component}`
  (X.682 10), and `UnsupportedConstraint` for one of a set of objects
  that is not given by name.

- `ContentsConstraint`, for `CONTAINING` a `type` and `ENCODED BY` a
  value (X.682 11), and `UserDefinedConstraint` for `CONSTRAINED BY`
  (X.682 9).

A set of values is a `Union` or an `Intersection` of its `elements`,
which are sets, an `Except` of the values of `elements` but those of
`exclusions`, an `All` but its `exclusions`, or an element (X.680 51):

- A single value, or a `Range` of values.

- `SizeConstraint` and `PermittedAlphabet`, for `SIZE` and `FROM`, with
  the `constraint` of the sizes or of the characters.

- `ContainedSubtype`, the values of a `type`, written with `INCLUDES`
  or not.

- `PatternConstraint`, for `PATTERN` and its `value`.

- `InnerTypeConstraint`, for `WITH COMPONENT` and the `constraint` of
  the elements, and `InnerTypeConstraints`, for `WITH COMPONENTS` and
  its `components`, which is `partial` if it starts with `...`. Each
  component is a `NamedConstraint` with its `name`, its `constraints`
  and its `presence`: `PRESENT`, `ABSENT` or `OPTIONAL`.

An element that is not supported, as an object in braces, is an
`UnsupportedValue`. So is a single value in braces, which the parser
does not read; one of a choice, as `syntax : { 1 2 3 }`, is a
`NamedValue` of the name of its alternative and an `UnsupportedValue`.
Parentheses are not kept, as the sets nest.

## Values

A value, as the default of a member or a bound of a range, is one of:

- An integer, a floating point number or a boolean.

- A text string, which is a character string given in quotes. It is
  never the name of something.

- `Identifier`, for a value given by name: a reference to a value,
  or an item of an enumeration, a named number or a named bit.

- `BinaryString` and `HexString`, with the bits and the
  hexadecimal digits as a text string.

- `Null`, `PlusInfinity`, `MinusInfinity` and `NotANumber`.

- `NamedValue`, as the value of a choice. In a default of a compiled
  specification, one with a `type` is a value of an open type, `T : v`
  (X.681 14.6): `name` is `T` as it is written, `type` the type `T`,
  found as any other type is (see [Finding a type](#finding-a-type)),
  and `value` the value of that type. A syntax tree has no `type`.

- `SequenceValue`, for a value in braces with every item named.

- A list of values, for any other value in braces.

- `UnsupportedValue`, for what the parser does not support.

`Min`, `Max` and `Excluded` are only found as the bounds of a
`Range`.

## Compiled specifications

An `.asni` file only has the kinds of nodes numbered 1 to 40 and 68
(`JerInstructions`), and of those `ComponentsOf`, `location`, `pragmas`,
`parameters`, `actual_parameters`, `constraints` and
`encoding_prefixes`, and `class_name`, `optional`,
`unique` and `default` of an `ObjectClassField`, are never found in
one. Unlike in a syntax
tree:

- Every type is what it is with `COMPONENTS OF`, `EXTENSIBILITY IMPLIED`, the tagging of its module and any actual parameters
  applied.

- Every `Tag` of a type has a `mode`. That is the case for the tags of
  members and of elements, and for the tags that `AUTOMATIC TAGS`
  gives. The only tags that may have no mode are those of the types
  of the fields of object classes, which are never applied (see
  [Finding a type](#finding-a-type)).

- Tags, named numbers, named bits and enumeration numbers are
  numbers, never an `Identifier`.

- The `size`, `restricted_to`, `permitted_alphabet`,
  `single_values` and `real_values` of a type are its effective
  constraints, which the
  compiler works out of the constraints as they were written. See
  [Constraints](#constraints).

- A default given as a named number, or as a reference to a number, a
  boolean or a character string, is that number, boolean or string.
  The default of a `BIT STRING` is a `BinaryString` and that of an
  `OCTET STRING` a `HexString`, however they were written.

- A reference to a type or an object class of another module tells
  which module in `module_name`, which is always the name of a module
  of the file. There are no imports.

- The names of the modules are all different, and so are the names of
  the types of a module and those of its object classes.

- There are only types and object classes. There are no values and
  no object sets.

- An object class has only its type fields and its value fields. Its
  object fields and object-set fields are left out, as no type can
  be one.

A reader does not have to check these. What it does with a file that
does not keep to them is not specified.

Two things are still left to look up by name in version 1.0:

- A default given as a reference to a value that is not a number, a
  boolean or a character string is an `Identifier`, with no value
  to find. See [Defaults](#defaults).

- A field of an object class, as in `ALGORITHM.&id`, is a
  `ReferencedType` with that as its name, and the class is found in
  `object_classes`. See [Finding a type](#finding-a-type).

## What the nodes mean

This is for those writing a runtime. It tells what the runtimes in
this repository do with the nodes of a compiled specification, which
is the same in all of them. `tests/vectors` holds more than 5,700
encodings and decodings by the one for Rust, the runtime of reference,
in BER, DER, OER, PER, UPER, JER and XER, and encodings in GSER, with the compiled
specifications they were made with, for a runtime to be tried against.

The codecs themselves are those of the standards: X.690 for BER and
DER, X.691 for PER and UPER, X.696 for OER, X.697 for JER and X.693 for
XER. This section tells which ASN.1 type a node is, which is what a
codec needs to know, and what the runtimes write where a standard
leaves a choice, so that a runtime can write the same bytes. Where the
runtimes here do not do what a standard says, it is told in
[Where the runtimes differ from the standards](#where-the-runtimes-differ-from-the-standards).

A runtime reads all the types of a file when it loads it, and rejects
the file if one of them is not supported, also one that is not used.

### Finding a type

A `ReferencedType` is the type it names. It is found in the module
that `module_name` tells or, without it, in the module of the type it
is part of. That is the module of the nearest type around it that has a
`module_name`, or else the module of the `TypeAssignment` or the
`ObjectClassAssignment` it is found in. A type of a member, of an
element or of a choice of an `ANY DEFINED BY` is part of the type
it is in.

A `ReferencedType` with no tag, `size`, `restricted_to` or
`permitted_alphabet` of its own is the type it names, and nothing
else. One with any of those is a new type: the type it names, with
them applied, as [Tags](#tags) and [Constraints](#constraints) tell.

A type can be part of itself through a member, an element or a choice
of an `ANY DEFINED BY`, as `A ::= SEQUENCE { a A OPTIONAL }`. A type
that is a `ReferencedType` of itself, or of a chain of
`ReferencedType` that comes back to it, is not a type, and a runtime
rejects the file.

A name with a `.` in it, as `ALGORITHM.&id`, is a field of an object
class: the class, a `.`, then the field, with its `&`. The class is
the `ObjectClassAssignment` with that name in `object_classes` of
the module the type is found in, as above. The compiler copies a class
to each module that imports it, so that it is always found there. The
type is the `type` of the `ObjectClassField` with that name, with
its constraints, but without its tag. The names in it are found in the
module of the class. The tag and the constraints of the
`ReferencedType` are applied to it as to any other type.

A field of an object class that holds a type, as `&Type`, has the type
`OpenType`: the value of a type that is not known when compiling. A
runtime gives and takes its value as the bytes of the encoding of that
value. BER and DER write those bytes as they are, as for an `ANY`, and
PER, UPER and OER after their length (X.691 11.2, X.696 30). PER and
UPER write them as an unconstrained `OCTET STRING`, in fragments if
there are 16384 bytes or more (X.691 11.9). JER and XER need the
type of the value to encode it with (X.697 41, X.693 8.5), and reject
a value of an open type.

### Built-in types

A `BuiltinType` is the ASN.1 type with its `name`, and
`IntegerType`, `BitStringType`, `EnumeratedType`,
`SequenceType`, `SetType`, `ChoiceType`, `SequenceOfType`,
`SetOfType` and `AnyDefinedByType` are the types they are named
after. These are the names a `BuiltinType` can have:

| `name` | Universal tag |
|---|---|
| `BOOLEAN` | 1 |
| `INTEGER` | 2 |
| `BIT STRING` | 3 |
| `OCTET STRING` | 4 |
| `NULL` | 5 |
| `OBJECT IDENTIFIER` | 6 |
| `ObjectDescriptor` | 7 |
| `EXTERNAL` | 8, constructed |
| `REAL` | 9 |
| `UTF8String` | 12 |
| `NumericString` | 18 |
| `PrintableString` | 19 |
| `TeletexString`, `T61String` | 20 |
| `VideotexString` | 21 |
| `IA5String`, `ISO646String` | 22 |
| `UTCTime` | 23 |
| `GeneralizedTime` | 24 |
| `GraphicString` | 25 |
| `VisibleString` | 26 |
| `GeneralString` | 27 |
| `UniversalString` | 28 |
| `CHARACTER STRING` | 29, constructed |
| `BMPString` | 30 |
| `DATE` | 31 |
| `TIME-OF-DAY` | 32 |
| `DATE-TIME` | 33 |
| `DURATION` | 34 |
| `ANY` | none |
| `OpenType` | none |

`ENUMERATED` has the universal tag 10, `SEQUENCE` and
`SEQUENCE OF` 16, and `SET` and `SET OF` 17, all constructed. A
`CHOICE` has none.

A `BuiltinType` with any other name, as `EMBEDDED PDV`, is not
supported.

The characters of `TeletexString`, `VideotexString`, `GraphicString`,
`GeneralString` and `ObjectDescriptor` are written as one byte each,
as ISO 8859-1, and so a runtime only supports the characters of ISO
8859-1 in them. Those of `UniversalString` are four bytes each and
those of `BMPString` two, the most significant first. A `BMPString`
has the characters of the BMP only (X.690 8.23.8): a runtime rejects
another one when encoding, and a surrogate when decoding.

A `REAL` is written by BER, DER, PER and OER in the form of DER
(X.690 11.3.1, X.691 15.2, X.696 12.4): in base 2, with no scaling
factor, and an odd mantissa and its exponent each in as few bytes as
they need. Plus zero has no contents, and minus zero is the special
value 0x43 (X.690 8.5.3). A BER decoder reads every form of X.690
8.5, in base 2, 8 or 16 and in decimal, as the float nearest to the
value, with ties to even, and rejects one too large for a float. A
DER, PER or OER decoder rejects any form but that of DER.

A DER decoder reads a `UTCTime` as `YYMMDDHHMMSSZ` only, and a
`GeneralizedTime` as `YYYYMMDDHHMMSSZ`, with a fraction of a second
after a `.` if it is not 0, without trailing zeros (X.690 11.7,
11.8). Both are a time in UTC, with no offset.

`EXTERNAL` is encoded as this type, in an environment of `EXPLICIT
TAGS`, by all the codecs (X.690 8.18.1, X.691 29.1, X.696 26, X.693
8.4, X.697 37):

```text
EXTERNAL ::= [UNIVERSAL 8] IMPLICIT SEQUENCE {
    direct-reference      OBJECT IDENTIFIER OPTIONAL,
    indirect-reference    INTEGER OPTIONAL,
    data-value-descriptor ObjectDescriptor OPTIONAL,
    encoding              CHOICE {
        single-ASN1-type  [0] ABSTRACT-SYNTAX.&Type,
        octet-aligned     [1] IMPLICIT OCTET STRING,
        arbitrary         [2] IMPLICIT BIT STRING
    }
}
```

Its value is one of that type. `single-ASN1-type` is an open type, as
[Finding a type](#finding-a-type) tells.

`CHARACTER STRING` is encoded as its associated type (X.680 44.5), in
an environment of `AUTOMATIC TAGS`, but for its
`data-value-descriptor`, which is always absent, by BER, DER, JER, XER
and GSER (X.690 8.24, X.697 39, X.693 8.3.1):

```text
CHARACTER STRING ::= [UNIVERSAL 29] IMPLICIT SEQUENCE {
    identification        [0] EXPLICIT CHOICE {
        syntaxes                [0] IMPLICIT SEQUENCE {
            abstract            [0] IMPLICIT OBJECT IDENTIFIER,
            transfer            [1] IMPLICIT OBJECT IDENTIFIER },
        syntax                  [1] IMPLICIT OBJECT IDENTIFIER,
        presentation-context-id [2] IMPLICIT INTEGER,
        context-negotiation     [3] IMPLICIT SEQUENCE {
            presentation-context-id [0] IMPLICIT INTEGER,
            transfer-syntax         [1] IMPLICIT OBJECT IDENTIFIER },
        transfer-syntax         [4] IMPLICIT OBJECT IDENTIFIER,
        fixed                   [5] IMPLICIT NULL },
    string-value          [2] IMPLICIT OCTET STRING
}
```

Its value is one of that type, with no `data-value-descriptor`, and a
decoder rejects one, `[1]`. PER, UPER and OER encode that type, which
has no bit-map of the members that are there (X.691 31.3, X.696 28.3),
but if the `with_components` of the type, not extensible, makes
`fixed` the alternative of `identification` in each of its
alternatives, with `PRESENT` or with every other alternative `ABSENT`:
they then encode only the `string-value`, as an `OCTET STRING` with no
size (X.691 31.2, X.696 28.2), and a decoder gives `fixed` as the
`identification`. An encoder rejects a value of such a type with
another `identification`. In XER, the elements of a `SEQUENCE OF` or a
`SET OF` of a `CHARACTER STRING` with no name are named `SEQUENCE`
(X.680 12.36).

An `ANY` is encoded as the open type that took its place in ASN.1, as
[Finding a type](#finding-a-type) tells: its value is the bytes of the
encoding of a value, which BER and DER write as they are, PER, UPER
and OER after their length, and JER and XER reject. The bytes are
those of the codec that writes them: a value decoded with BER is not
one to encode with PER.

An `AnyDefinedByType` with no choices is an `ANY`. With choices, it
has the type of the choice of the value of the member it names, which
has to be there before it in the same `SEQUENCE` or `SET`, and a
runtime rejects a value of that member that no choice has. BER and DER
write the value of that type as it is, PER, UPER and OER as the value
of an open type of that type (X.691 11.2, X.696 30), and JER and XER as
the value of that type (X.697 41, X.693 8.5). A PER or UPER decoder
rejects one that does not fill the bytes of the open type, but for the
padding of the last byte and the one byte 0 of an empty encoding
(X.691 11.1), and an OER decoder one that does not fill its length.
Each choice is an `AnyDefinedByChoice`, with the value of that member
and the type of the `ANY` when it has that value.

The `named_numbers` of an `IntegerType` are the names that can be
given instead of a number when encoding. One with a `number` that is
not an integer is left out. The `named_bits` of a `BitStringType`
are only looked at to tell that there are some, which changes how the
value is encoded and compared, as X.680 22.7 says: a value with
trailing zero bits is the same as one without them.

The `values` of an `EnumeratedType` are `NamedNumber` nodes, and
one `ExtensionMarker` if it is extensible. Those after the marker are
the additions. Each has its number, which is what BER, DER, OER, JER
and XER write and how PER and UPER sort the items of the root.

### Tags

Each type has the tags it has on the wire, the outermost first. A type
of a kind that has a universal tag starts with it, as
[Built-in types](#built-in-types) tells. A `CHOICE`, an `ANY` and an
`OpenType` have none of their own.

A `Tag` of a type is then applied. Its `tag_class` is
context-specific when there is none. With the mode `EXPLICIT` it is
put in front of the tags the type has, constructed. With `IMPLICIT`
it takes the place of the first of them, and is constructed if that
one was. The compiler makes a tag of an untagged `CHOICE`, open type
or `ANY` explicit, whatever the tagging of the module (X.680 31.2.7),
and rejects `IMPLICIT` on them (31.2.9).

Only BER and DER write tags, with one exception: OER writes the
outermost tag of the alternative of a `CHOICE` that is chosen, with
the class and the number. That of an untagged `CHOICE` as the
alternative is the tag of the alternative chosen in it, which that
`CHOICE` writes again (X.696 20.1).

A type is told from the others by its first tag when a member of a
`SEQUENCE` or a `SET` is left out, or an alternative of a
`CHOICE` is found. A `CHOICE` has the tags of all of its
alternatives.

The canonical order of tags is the class (universal, application,
context-specific, private) and then the number (X.680 8.6). The place
of an untagged `CHOICE` in it is that of the least tag of the
alternatives of its root, and of those of untagged `CHOICE` types in
them, and a type with no tag, as an `ANY`, is last. PER and OER write
the root members of a `SET` in that order, and its additions in the
order they are declared in (X.691 21, X.696 18.2). PER numbers the
alternatives of a `CHOICE`, those of the root and the additions each
from 0, in that order (X.691 23.2, 23.3). BER writes the members of a
`SET` in that order too, though any order is BER. DER writes them in
the order of the tags they are encoded with, which for an untagged
`CHOICE` is the tag of the alternative chosen (X.690 10.3), and rejects
another order when decoding.

### What BER writes

BER can write a value in more than one way. The runtimes write it as
DER does (X.690 10, 11): lengths of a known size in as few bytes as
they take, strings in one piece, `TRUE` as the byte 0xFF, the bits
past the length of a `BIT STRING` as 0 and no member with its default.
They differ from DER only in this:

- The members of a `SET` are in the canonical order of their tags, as
  [Tags](#tags) tells, and the items of a `SET OF` in the order they
  are given. Neither is sorted by its encoding.

- `UTCTime` and `GeneralizedTime` are in the forms of
  [Dates and times](#dates-and-times), which are not those of DER.

A BER decoder reads every form X.690 8 allows: lengths of an unknown
size, strings in pieces, any byte for `TRUE` and so on. A DER decoder
reads only what DER writes, unless it is told to be lenient, when it
reads what BER allows.

Neither reads a tag number that is not in as few bytes as possible
(X.690 8.1.2), nor a value that ends after the contents it is in. After
the members of a `SEQUENCE` or a `SET` that it knows, a decoder reads
nothing if the type has no extension marker, and if it has one the
additions of a later version, each all of a tag, a length and its
contents, which are those of DER for a DER decoder. After what an
explicit tag is around it reads nothing. A decoder of BER or of DER
that is told to be lenient leaves out whatever is there, up to the end
of the contents.

### What OER and PER read

A decoder of OER, PER or UPER reads what its codec writes, and has
nothing to be lenient about. An OER decoder rejects a tag number that
is not in as few bytes as possible (X.696 8.7.2), a length or an
`ENUMERATED` in the long form of no bytes, an `INTEGER` of no bytes,
and a `BIT STRING`, or the presence bits of the additions, with more
than 7 unused bits, or with unused bits and no byte. A PER or UPER
decoder rejects an `INTEGER` with no bounds of no bytes, and the index
of an addition of a `CHOICE` or an `ENUMERATED` of 64 or more of no
bytes (X.691 11.6.2).

### Limits of a decoder

A decoder reads values nested 128 deep and rejects one nested deeper,
with every codec, and an encoder does not write one.

An element of no bits, as a `NULL`, and a character of an alphabet of
one character, take none of the data, so a length of a few bytes can
tell of more of them than a decoder can hold. A decoder of OER, PER or
UPER therefore has a number of items it may read from the data it is
given: 8 for each byte of it, and 1024 more. Each element of a
`SEQUENCE OF` or a `SET OF` and each character of a string is one, and
data that has more is rejected.

PER and UPER write and read a `SEQUENCE` or a `SET` of no more than
127 extension additions, the most whose number is a length of one byte
(X.691 11.9.3.4, 11.9.3.6). A value with additions of one of more, or
data that tells of more, is an error.

### Members

The members of a `SEQUENCE`, a `SET` or a `CHOICE` are the
`Member` nodes in their list, and the `ExtensionMarker` nodes tell
where the extension is. The first marker begins the extension
additions, and a second one ends them: members after it are root
members again, as the ones before the first are. There is an
extension if there is a marker, also if it has no additions. A list
has no more than two markers.

PER and UPER write each addition of a `SEQUENCE` or a `SET`, and an
alternative of a `CHOICE` that is an addition, in an open type: its
complete encoding, which is one byte 0 if it is empty (X.691 11.1), as
an unconstrained `OCTET STRING`, in fragments if it is 16384 bytes or
more (X.691 11.2). A decoder also reads an empty one.

An `ExtensionAdditionGroup` is a group of additions that are all
there or none are. It is only found between the markers, and it holds
`Member` nodes only. PER and UPER write it as one addition, which
has the presence bits of its own optional members, and does not write
the addition at all if all of them are left out. The others write its
members as the additions they are, one by one.

`optional` is `OPTIONAL`. A `default` is `DEFAULT`, as
[Defaults](#defaults) tells. A member with its default value is left
out when encoding by BER, DER, PER, UPER and OER (but in PER, UPER and
OER if it is an extension addition), and DER rejects it when decoding.
JER and XER write every member the value has. When decoding, a member
that is not there has its default, if it has one of a value the
runtime knows, and is not in the value if its default is one it does
not know.

A value to encode may be one of an earlier version of its type, made
before some additions were. BER, DER, PER, UPER and OER write the
additions in their order, up to the first one that can not be
written, as one that is not there and is not `OPTIONAL`, and leave out
that one and all after it. Any error in an addition ends them so,
whatever it is. JER and XER reject a value without a member that is
not `OPTIONAL` and has no default, also an addition.

### Defaults

A `default` is the value of the type of its member as this table
says. One that is not in it, as an `UnsupportedValue`, is a default of
a value the runtime does not know. The member is still a `DEFAULT`
member on the wire: PER, UPER and OER give it a presence bit (X.691
19.2, X.696 16.2), and every codec takes an encoding that leaves it
out. A value that does not have it is decoded from such an encoding,
as one without an absent `OPTIONAL` member is. A value given for it
is always written, as no value is known to be equal to the default.

| Type of the member | `default` | Value |
|---|---|---|
| any | `Null` | No default, but of a `NULL`, of which it is the value, as `NULL DEFAULT NULL` has it. In a `NamedValue`, a `SequenceValue` or a list, it is the value of a `NULL`. |
| `BOOLEAN` | `true` or `false` | The boolean. |
| `INTEGER` | an integer, also a bignum | The integer. |
| `REAL` | a floating point number or an integer | The number, of which `-0.0` is minus zero. |
| `REAL` | `PlusInfinity`, `MinusInfinity` or `NotANumber` | Infinity, positive or negative, or NaN. |
| `ENUMERATED` | `Identifier` | The item with that name, or its number if the runtime is told to give numbers. |
| `BIT STRING` | `BinaryString` | The bits, as many as there are digits. |
| `OCTET STRING` | `HexString` | The bytes. An odd number of digits has a `0` added. |
| `OBJECT IDENTIFIER` | a list of integers | The object identifier of those arcs. |
| character strings | a text string | The text. |
| `UTCTime`, `GeneralizedTime`, `DATE`, `TIME-OF-DAY`, `DATE-TIME` | a text string | The date, the time or both that the text tells, as JER reads it (X.697 7.4.5, 40): a value of the type as it is decoded. |
| `CHOICE` | `NamedValue` | The alternative with its name, with the value as this table says. |
| open type | `NamedValue` with a `type` | The bytes of the encoding, in the codec, of `value` as a value of `type` (X.681 14.6), as a value of the open type is decoded: in BER and DER the encoding (X.690 8.15), in PER and UPER its complete encoding, one byte 0 if it is empty (X.691 11.2.1, 11.1), in OER the encoding (X.696 30). JER, XER and GSER have no bytes for it (X.697 41, X.693 8.5), and it is then a default of a value not known. |
| `SEQUENCE`, `SET` | `SequenceValue` | The members it names, with their values as this table says. |
| `SEQUENCE OF`, `SET OF` | a list | The items, with their values as this table says. |
| any other | `Identifier` | The name, as text. |

The compiler writes each default as the value itself, as the same
value written in place is written: a reference to a value is followed
to its end, through imports and at every depth in braces, an object
identifier is the list of the numbers of its arcs, with the names X.660
gives arcs, the numbers of `name(number)` and the arcs of a value of an
OBJECT IDENTIFIER that comes first (X.680 32.3, 32.7, 32.8), a named bit
and a named number are what they name, and a character string in braces
is its text (X.680 41.8). A `REAL` in braces, `{ mantissa M, base B,
exponent E }`, is the double of IEEE 754 nearest M x B^E (X.680 21.3),
and `-0` minus zero (21.6 NOTE, 21.8); one beyond what a double holds is
an `UnsupportedValue`, told as a `LimitReached`, and one held with fewer
digits than it is written with is told so too. `{}` of a `SEQUENCE` or a
`SET` is the value of which every member is left out (25.19, 27.8). A
value the runtimes do not hold as its notation tells, `CONTAINING v` of
an `OCTET STRING` or a `BIT STRING`, of which the value is an encoding,
and a value of an `ANY`, which the runtimes hold as the bytes of an
encoding, is an `UnsupportedValue`, told as a `NotRead`. A default of a `BIT STRING` is a
`BinaryString` of the bits it is: those of a bstring as they are
written, four for each digit of an hstring (X.680 22.16, 22.17), and
those named in braces as ones at their numbers (22.15). Of a type with
named bits, the trailing zero bits are no part of the value (22.18), so
`'1100'B` of one is the two bits `11`. A value of an open type, `T : v`, is a
`NamedValue` with the type `T`, a `ReferencedType` with the name of its
module, or a `BuiltinType`, and the value `v` written as a value of `T`
is. One it can not resolve so, as a name imported from a module that
is not given, or a value of an open type of which it does not find the
type, is an `UnsupportedValue`, and is told as a `NotRead`.

A runtime makes the value of an open type in a default once the types
are lowered, by encoding `value` with the codec it is loaded for. An
encoding may leave out a member equal to another such default, so the
runtimes here make them again until none changes.

The last row is that of a default given as a reference to a value
that an earlier compiler did not resolve, as an `OBJECT IDENTIFIER`
by name, which the compiler no longer writes. A value of the type is
never equal to it, so the member is always encoded, and a member that is
not there decodes to the name.

A default of a `SEQUENCE` or a `SET` has the members of which the value
written leaves out with a default, with that default (X.680 25.12), at
any depth: `in In DEFAULT { x 1 }` with `In ::= SEQUENCE { x INTEGER
DEFAULT 1, y BOOLEAN DEFAULT TRUE }` is `{ x 1, y TRUE }`. A default
met again in itself, as `s S DEFAULT { a 1 }` in `S`, is left out there,
as it is then that default again.

A value is the default, and is left out, when it is the same abstract
value. A member of a `SEQUENCE` or a `SET` left out of one of the two is
its default, and is so the same as that default in the other, and two
left out are the same; the order of the members does not count, nor
that of the items of a `SET OF` (X.680 27.6, 28). A `BIT STRING` is
compared without the bits past its length, and, if it has named bits,
without its trailing zero bits (22.7). An `INTEGER` given by the name
of a named number is compared as its number, and a `REAL` that is an
integer as the number it is; `NOT-A-NUMBER` is the same as itself, and
the zeros of two signs are two values (21.3).

### Constraints

A type has a size, a range, a permitted alphabet and an inner type
constraint, each of which may be none. They are its effective
constraints, which the compiler has worked out of all the constraints
that apply to it, as X.680 50 and 51 and X.691 10.3 say:

- A union has the values of each of its parts, and an intersection
  those of all of them (X.680 50.2, 50.4). What follows `EXCEPT` is left out
  (X.691 10.3.21).

- A constraint applied to a type that has constraints is applied to
  their root, and the result is extensible only if the last one is
  (X.680 50.11). So the size of `A ::= B (SIZE (1..10))` with
  `B ::= OCTET STRING (SIZE (1..4))` is 1 to 4. It is the same for a
  field of an object class, of which the constraints are applied
  first. A table, contents or user-defined constraint changes
  neither (X.680 50.11 NOTE).

- A contained subtype, as `INTEGER (A)`, has the root of `A`, and is
  not extensible because `A` is (X.680 51.3.3).

- An `...` makes each of the size, the range and the permitted
  alphabet of its constraint extensible (X.691 B.2.3.8).

- A constraint that is not PER-visible is all values: a single value
  of a string, a pattern and an inner type constraint (X.691 10.3.8,
  10.3.17, 10.3.18). So is a union of which a part is not visible (X.691
  10.3.21). The single values of a string are also worked out on their
  own, for the schemas; see [Single values of a
  string](#single-values-of-a-string). A permitted alphabet that is extensible is not visible,
  and is as if it was not there (X.691 10.3.11, 10.3.20), so the
  effective permitted alphabet is never extensible.

The compiler writes the root of each as values and ranges in
ascending order that neither overlap nor touch, followed by an
`ExtensionMarker` if it is extensible: `INTEGER (1..5 | 10..20, ...)`
has `restricted_to` `[Range(1, 5), Range(10, 20), ExtensionMarker]`.
A size or a range with no bound has `Min` or `Max` as one. A size is
never less than 0, so `SIZE (MIN..4)` is `Range(0, 4)`. Only an
`INTEGER` has a `restricted_to`, but a `REAL` has the one it was
written with, which no codec looks at, and of which the values are in
`real_values`; only a `BIT STRING`, an
`OCTET STRING`, a `SEQUENCE OF`, a `SET OF` and a character string
have a `size`; and only a character string has a
`permitted_alphabet`, as `Range` nodes of single characters.

A type with no `size`, `restricted_to`, `permitted_alphabet`,
`single_values` or `real_values` of its own has those of the type its
`ReferencedType`
names, if it is one. A `ReferencedType` has one of its own if its constraints change
that of the type it names, and that one takes its place.

Reading them:

- The elements of a `size` and a `restricted_to` before an
  `ExtensionMarker` are the root, and the type has any value that is
  one of them, or in one of them. A single value `v` is the range `v`
  to `v`. A `Min` or a `Max` bound is no bound. The codecs use the
  least and the greatest values of the root as its bounds (X.691
  10.3.10).

- An `Excluded` bound of a `size`, or of a `restricted_to` that is an
  integer, is the next integer in: `0<..10` is the range 1 to 10
  (X.680 51.4.3). A size with no lower bound has 0 as one (X.691
  16.4, 17.2, 20.2, 30.3). The compiler writes neither, but a reader
  takes them so.

- A bound that is not an integer is no bound for a codec. A bound that
  is a bignum is the integer it is. A runtime that can not hold it
  rejects the specification; that for Rust holds bounds of up to 128
  bits.

- An `ExtensionMarker` anywhere among the elements means the size or
  the range is extensible. What follows it is not looked at.

- A `size` or a `restricted_to` of a type with no element at all is a
  root with no value that is not extensible, which permits no value.
  The compiler refuses such a type, as `INTEGER (5..1)`, and a runtime
  rejects the specification. One that is extensible, as
  `INTEGER (5..1, ...)`, is an `ExtensionMarker` alone, and every
  value is outside its root. Those of a
  `ComponentConstraint` and of an `ElementConstraint` may have no
  element, and permit no value of the component or of the elements.

The permitted alphabet is all the characters of the text strings among
the elements of `permitted_alphabet`, and all the characters from the
first character of the lower bound to that of the upper bound of each
`Range` of text strings. The characters are in the order of their code
points, as PER needs them. An `ExtensionMarker` among the elements
means there is no permitted alphabet, as one that is extensible is not
PER-visible (X.691 10.3.11). There is none either if any other element
is found there. Such a `permitted_alphabet` of a `ReferencedType`
still takes the place of the one of the type it names.

The inner type constraint is `with_components` for a `SEQUENCE`, a
`SET`, a `CHOICE`, a `REAL`, a `DURATION` and a `CHARACTER STRING`,
and `with_component` for a `SEQUENCE OF` and a `SET OF` (X.680 51.8).
Those of a `DURATION` are of its equivalent `SEQUENCE` (X.680
38.4.4.2), with the components `years`, `months`, `weeks`, `days`,
`hours`, `minutes`, `seconds` and `fractional-part`. Those of a
`CHARACTER STRING` are of its associated type (X.680 44.5), with the
components `identification` and `string-value`: its
`data-value-descriptor` is always absent, and is not written. A
`CHARACTER STRING` has no `size`, as its `SIZE` counts characters of
its character abstract syntax (X.680 51.5.4), which no codec can. The compiler works it out as it does
the others, with these rules of its own:

- `with_components` is a list of alternatives, each a list of
  `ComponentConstraint` nodes with different names. A value satisfies
  it if it satisfies all the constraints of any of the alternatives. A
  union is the alternatives of each part, and an intersection, also of
  constraints applied one after the other, has an alternative for each
  pair of alternatives of its parts, made into one. An alternative that
  can not be satisfied, as one with a component both `PRESENT` and
  `ABSENT`, is left out, so a list of no alternatives has no value.

- The `presence` of a `ComponentConstraint` is `PRESENT` or `ABSENT`,
  and only for what can be absent: a member of a `SEQUENCE` or a `SET`
  that is `OPTIONAL`, or an alternative of a `CHOICE` (X.680 51.8.10).
  An alternative of a `CHOICE` is present if it is the one chosen. A
  `WITH COMPONENTS` that is not partial is made one that is, with the
  presence it implies: `ABSENT` for what can be absent and is not
  listed, and `PRESENT` for a listed member that is `OPTIONAL` and has
  no presence (X.680 51.8.7, 51.8.10.3).

- The `size`, `restricted_to`, `permitted_alphabet` and
  `single_values` of a `ComponentConstraint`, and of each
  `ElementConstraint` of `with_component`, are those of the constraint
  of the component or of the elements alone, as those of a type are
  written. They are
  read in the same way, and are checked with those of the type of the
  component. Its `with_components` and `with_component` are its inner
  type constraint, and `containing` is never there.

- `with_component` is a list of alternatives, each an
  `ElementConstraint`. A value satisfies it if all its elements satisfy
  the constraints of the same alternative: a union of two is not the
  elements having those of either. A union and an intersection are
  made as those of `with_components`, an intersection of two
  alternatives being one with the constraints of both.

- An `ExtensionMarker` at the end of `with_components` or
  `with_component` means the constraint is extensible, and it is not
  checked then. The compiler only writes it to take the place of one
  of the type referred to.

- What the compiler can not work out is all values, so that no value
  is rejected that should not be: a component that is not one of the
  type, and a union or an intersection that would have more than 64
  alternatives.

A `REAL` is an IEEE 754 number of 32 bits, binary32, if
`with_components` is not extensible, and in each of its alternatives
`mantissa`, `base` and `exponent` have a `restricted_to` with two
bounds that is not extensible, and if, of the least ranges that have
those of all the alternatives (X.696 12.1), that of the base is the
single value 2, that of the mantissa is in -16777215 to 16777215 and
that of the exponent in -149 to 104. It is one of 64 bits, binary64,
if instead the mantissa is in -9007199254740991 to 9007199254740991
and the exponent in -1074 to 971. Only OER uses this, as X.696 says.

`containing` and `table` are not looked at by any codec, and
`with_component` and `with_components`, but for a `REAL` in OER and
a `CHARACTER STRING` in PER, UPER and OER, only by a constraints
checker.

This is what each codec uses:

| Codec | What is used |
|---|---|
| BER, DER, XER | Nothing. |
| PER, UPER | The range of an `INTEGER`, with an upper and a lower bound, or a lower bound only (X.691 13.2). The size of a `BIT STRING`, an `OCTET STRING`, a `SEQUENCE OF` and a `SET OF`. The size and the permitted alphabet of the strings of a known multiplier: `NumericString`, `PrintableString`, `VisibleString`, `IA5String`, `BMPString` and `UniversalString` (X.691 30.1). If a size or a range is extensible, and then a value outside its root is encoded as if there was no constraint (13.1, 16.6, 17.3, 20.4, 30.4). Every value is outside a root with no value, as that of `INTEGER (5..1, ...)`, and one decoded as in it is rejected. A value outside the bounds of a size or a range that is not extensible is rejected; one between them that is not in the root, as 3 of `INTEGER (1..2 \| 4..5)`, is encoded, and only a constraints checker rejects it. The `with_components` of a `CHARACTER STRING` that fixes its `identification` (X.691 31.1). |
| OER | The range of an `INTEGER` that is not extensible, which tells how many bytes it takes (X.696 8.2.1, 10). A size of one value only, and not extensible, of a `BIT STRING`, an `OCTET STRING` and the strings of a known multiplier, which is then not written (X.696 27.2). A string of a known multiplier is one of those of PER, which `UTF8String` is not. If a `REAL` is IEEE 754. The `with_components` of a `CHARACTER STRING` that fixes its `identification` (X.696 28.1). |
| JER | A size of one value only of a `BIT STRING`, which is then not written. |

A runtime with a constraints checker checks the sizes
of strings, OCTET STRINGs, BIT STRINGs and SEQUENCE OFs, the range of
an INTEGER, the permitted alphabet of a string, that the name of
an alternative is one of the CHOICE, also in a member, and the inner
type constraints of the `SEQUENCE`, `SET`, `CHOICE`, `SEQUENCE OF`,
`SET OF` and `CHARACTER STRING` types. A size or a
range is checked against each of the values and ranges of its root,
and not at all if it is extensible. A string with no permitted
alphabet of its own has to have the characters of its kind:

| Kind | Characters |
|---|---|
| `NumericString` | The digits and the space. |
| `PrintableString` | The letters A to Z and a to z, the digits, the space and `'()+,-./:=?`. |
| `IA5String` | The code points 0 to 127. |
| `VisibleString` | The code points 32 to 126. |
| `BMPString` | The code points 0 to 65535, but those of surrogates. |
| any other | Any. |

#### Single values of a string

`single_values` (version 2.2) are the values a restricted character
string type permits, when its constraints permit those alone: as
`UTF8String ("a" | "b")`, but not `UTF8String ("a" | SIZE (3))`.
Only the types of X.680 41 have them, not a `CHARACTER STRING`
or a time type. They are not PER-visible (X.691 10.3.17), so no codec
uses them and no runtime checks them; the JSON Schema and the XML
Schema of `asnkitcc schema` tell them. The compiler writes the text
strings each once and in the order of their code points, followed by
an `ExtensionMarker` if the constraint is extensible. The compiler
works them out as X.680 50 and 51 say, and as the size and the range:

- A single value is one, written in quotes or as a reference to a
  value. A union has the values of its parts, and a union with a part
  that permits more than single values, as a size, has none. An
  intersection has those of its parts that the others permit, and
  `EXCEPT` those that what follows it does not. A contained subtype
  has the root of its type.

- A value is kept only if the size and the permitted alphabet of the
  part it is in permit it, and those of the constraints applied
  before it (X.680 50.11). So `IA5String (("a" | "bb") ^ SIZE (1))`
  has `["a"]`, and `UTF8String ("abc") (SIZE (1))` permits no value,
  which the compiler refuses, as it does `INTEGER (5..1)`.

- What the compiler does not read, as a `PATTERN` or a value in
  braces, is taken to permit any value: a value intersected with it is
  kept, and a union with it has no single values. So the values
  written are never fewer than those the type permits.

- A part with a size or a permitted alphabet that is extensible makes
  them extensible, as an `...` does (X.691 B.2.3.8). A type of which
  the values are extensible permits any other value, as its additions.

A `ReferencedType` has `single_values` of its own if its constraints
change those of the type it names. A reader takes an empty list, of
no value and not extensible, as a type that permits no value, and
rejects the specification. A reader of version 2.1 ignores them,
which it may, as no codec uses them.

#### Values of a REAL

`real_values` (version 2.2) are the values a `REAL` permits, as the
compiler works them out of its constraints, for the schemas of
`asnkitcc schema`: no codec uses them and no runtime checks them. The
`restricted_to` of a `REAL` stays its constraint as it was written.
They are the values of a number as JER writes it (X.697 22), of the
order of X.680 51.4.2 NOTE: `MinusInfinity`, the numbers, minus zero
just below plus zero, `PlusInfinity`, then `NotANumber`, the
greatest. The compiler writes them as it writes a `restricted_to`, in
ascending order, with `Min` and `Max` for `MinusInfinity` and
`NotANumber` (X.680 51.4.4), so `REAL (0<..MAX)` has `PlusInfinity`
and `NotANumber`. A single value is a number, written as an integer
if it is one of less than 2^53 and else as a floating point number,
of which `-0.0` is minus zero, or one of the three special values. An
end that a range leaves out (X.680 51.4.3) is an `Excluded` node of
it, which leaves out that value alone: `REAL (0<..<10)` is
`[Range(Excluded(0), Excluded(10))]`. There is no value between minus
zero and plus zero, so `REAL (MIN..-0 | 0..MAX)` is `[Range(Min,
Max)]`.

The values are never fewer than those the type permits. They may be
more, of values a number of JER does not tell apart, and then an
`UnsupportedValue` follows them, before the `ExtensionMarker` if the
values are extensible:

- A number is one of base 2 or one of base 10, which are different
  values (X.680 21.3), and a value written as a number is that of
  base 10 (X.680 21.8); JER writes either as the binary64 of IEEE 754
  nearest to it. So `EXCEPT` with a number other than a zero leaves
  in its binary64, which is also that of the number of the other base,
  and of the numbers near it, and the values have it. A number written
  with more precision than a binary64 has, of more than 17 significant
  digits or a whole number written without an exponent that it does
  not hold, is the nearest it holds, which is that of numbers near it
  too, of which some may not be values: as an end of a range, which
  the range then does not leave out.

- A `WITH COMPONENTS` is taken for all the numbers but the zeros
  (X.680 21.5 NOTE 2), which it may permit.

- What the compiler does not read, as a user-defined constraint, a
  value in braces or a type it does not find, is taken to permit any
  value: a union with it permits any value, and `EXCEPT` it leaves out
  none.

A `REAL` that is extensible may have values its root does not have,
of a later version, but only those of the root of the type its last
constraint is applied to (X.680 50.11). The values that are known
follow the `ExtensionMarker`, written as those of the root, with an
`UnsupportedValue` after them if they may be more: `REAL (0 | WITH
COMPONENTS {..., base (10)}) (0, ...)` is `[0, UnsupportedValue,
ExtensionMarker, Range(Excluded(MinusInfinity), Excluded(-0.0)),
Range(0, Excluded(PlusInfinity)), UnsupportedValue]`, a number, which
JER never writes as a string.
Nothing follows the `ExtensionMarker` if the `REAL` may have any
value, as `REAL (0, ...)` may.

A `REAL` none of whose constraints changes the values it has, of its
own or of the type it names, has no `real_values`. A
`ReferencedType` has them of its own if its constraints change those
of the type it names. A reader takes an empty list as a type that
permits no value, and rejects the specification. A reader of version
2.1 ignores them, which it may, as no codec uses them; a file of 2.0
or 2.1 has no `real_values`, and its `restricted_to` of a `REAL` is
that as written too.

### Values

| ASN.1 | Value |
|---|---|
| BOOLEAN | true or false |
| INTEGER | an integer of any size, or the name of a named number when encoding |
| REAL | a floating point number |
| NULL | nothing |
| BIT STRING | bytes and the number of bits |
| OCTET STRING | bytes |
| OBJECT IDENTIFIER | text, as `1.2.3` |
| ENUMERATED | text with the name, or a number if the runtime is told to |
| SEQUENCE, SET, EXTERNAL and CHARACTER STRING | the members that are there, by name |
| SEQUENCE OF and SET OF | a list |
| CHOICE | the name of the alternative and its value |
| character strings | text |
| UTCTime, GeneralizedTime and DATE-TIME | a date and a time |
| DATE | a date |
| TIME-OF-DAY | a time |
| DURATION | text, as an ISO 8601 duration |
| ANY and OpenType | the bytes of its encoding |

The text of an `OBJECT IDENTIFIER` is its arcs in decimal, with a `.`
between them and nothing else, as no sign. There are two at least, the
first is 0, 1 or 2, and the second is 39 at most under 0 and 1 (X.690
8.19.4), as the first two are written as one number: an encoder rejects
any other, and so does a decoder of JER and of XER.

An `ENUMERATED` that is extensible and has a value that is not one
of its own decodes to nothing, and so does a `CHOICE` with an
alternative of a later version, with no name.

### Dates and times

A date is a year, a month and a day. A time is an hour, a minute, a
second, a number of microseconds and an offset, in minutes east of
UTC, or none for local time. The value of a `UTCTime`, a
`GeneralizedTime` and a `DATE-TIME` is both. A runtime holds time to
the microsecond: a decoder rounds a finer one down.

`UTCTime` and `GeneralizedTime` are written as text, in these forms.
`hh`, `mm` and `ss` are the hour, the minute and the second, and
`±hhmm` is the offset, as `+0130` or `-0500`:

| Type | BER and OER | DER, PER and UPER |
|---|---|---|
| `UTCTime` | `YYMMDDhhmm`, then `ss` if the second is not 0, then `Z` if there is no offset and `±hhmm` if there is one. | The time in UTC, as `YYMMDDhhmmssZ`. |
| `GeneralizedTime` | `YYYYMMDDhhmm`, then `ss` if the second or the microseconds are not 0, then `.` and the microseconds without their trailing zeros if they are not 0, then nothing if there is no offset, `Z` if it is 0 and `±hhmm` else. | The time in UTC, as `YYYYMMDDhhmmss`, then the microseconds as in the other column, then `Z`. A time with no offset is taken as one in UTC. |

JER, XER and GSER write the forms of BER and OER, but always with
`ss`, when the second is 0 too: `20261213035100Z`, and not
`202612130351Z`.

A decoder reads a `UTCTime` as `YYMMDDhhmm`, then `ss` or not, then
`Z` or `±hhmm` (X.680 47.3). It reads a `GeneralizedTime` as
`YYYYMMDDhh`, then `mm` or not, then, after `mm`, `ss` or not, then `.`
or `,` and any number of digits or not, then `Z`, `±hh`, `±hhmm` or
nothing (X.680 46.3). The digits are a fraction of the last of the
hour, the minute and the second there is, so `198511062106.456` is
21:06:27.36. In DER, PER and UPER, it reads only the forms they
write.
The `Z` of a `UTCTime` is read as no offset, and that of a
`GeneralizedTime` as the offset 0, but in DER, PER and UPER, where it
is read as no offset too. The two digits of the year of a `UTCTime`
are 1969 to 1999 from 69 to 99, and 2000 to 2068 from 00 to 68. That is
not the rule of RFC 5280, which has 1950 to 2049. A year outside 1969
to 2068 is written with its two last digits, and so read back as
another year.

`DATE`, `TIME-OF-DAY` and `DATE-TIME` are written by BER and DER as
`YYYYMMDD`, `hhmmss` and `YYYYMMDDhhmmss`, by JER and XER as
`YYYY-MM-DD`, `hh:mm:ss` and `YYYY-MM-DDThh:mm:ss`, and by PER, UPER and
OER as X.691 32 and X.696 31 say. When reading the forms of JER and
XER, the month, the day, the hour, the minute and the second may have
one digit. These types have no fraction of a second and no offset
(X.680 38.4.2, 38.4.3), and an encoder rejects a value that has one.
A decoder of any codec rejects one that is not a date or a time: a
year that is not 1 to 9999, a month that is not 1 to 12, a day the
month has not, an hour above 23, or a minute or a second above 59.

A `DURATION` is written by XER without its elements that are 0, but
the last one, so `P1Y0M2D` is `P1Y2D`, and as it is given by the
others.

### JER

JER writes a value in one form of those X.697 allows:

- Without spaces or line breaks, unless it is asked for `indent`
  spaces for each level. It then writes a line break and the spaces of
  the level after each `{`, `[` and `,`, and before each `}` and `]`, but
  in `{}` and `[]`, and a space after each `:`.

- In ASCII only: in a string, `"` and `\` are `\"` and `\\`, a line feed,
  a carriage return, a tab, a backspace and a form feed are `\n`, `\r`,
  `\t`, `\b` and `\f`, and every other character that is not 0x20 to
  0x7E is `\u` and the four hexadecimal digits, in lower case, of each
  of its UTF-16 code units.

- The members of a `SEQUENCE` and a `SET` in the order they are
  defined in, the additions before the root members after them, and a
  `CHOICE` as an object with the name of the alternative.

- An `INTEGER` as a number, of any size. A `REAL` as the shortest
  number that reads back as the same float, as `repr()` of Python
  writes it: with a `.` and at least one digit after it if it is at
  least 0.0001 and less than 10<sup>16</sup>, as `1.0` and `0.0001`,
  and else with one digit before the `.`, if more, then `e`, the sign
  of the exponent and at least two of its digits, as `1e-05` and
  `1.5e+16`. A `REAL` given to the encoder as an integer, an `int` in
  Python, a `Value::Integer` or a `Value::BigInteger` in Rust, a
  `Value.Integer` on the JVM or a `bigint` in WebAssembly, is written
  as that integer if a float of 64 bits holds it, if only to the
  nearest one: `40` as `40`, and 2<sup>60</sup> + 1 as
  `1152921504606846977`, which a decoder reads as the nearest float,
  2<sup>60</sup>. One a float does not hold, as 10<sup>400</sup>, is an
  error of encoding. A `number` of JavaScript is always a float. A
  `REAL` that is decoded is always a float, so JSON `40` read as a
  `REAL` is written again as `40.0`. Minus zero, the infinities and NaN
  are the strings `"-0"`, `"-INF"`, `"INF"` and `"NaN"` (X.697 23.2). A
  `REAL` is never written as the `base10Value` object of X.697 23.4,
  as a runtime holds it as a float, and a decoder does not read one.

- An `OCTET STRING` as a string of hexadecimal digits in upper case. A
  `BIT STRING` with a size of one value as the digits of the bytes of
  its bits, the bits past them 0, and any other as an object with
  those digits in `value` and the number of bits in `length` (X.697
  24). One with named bits is given or left the trailing 0 bits that
  make its size of one value, and is rejected if it can not have it.

- An `ENUMERATED` as the name of its item, also when the runtime is
  told to give numbers (X.697 22).

A decoder rejects what X.697 does not write of the type:

- An object of a `SEQUENCE` or a `SET` with a member its type does not
  have (X.697 27.3.1, 29), unless the type has an extension marker: the
  member may then be an addition of a later version, which a decoder
  does not take as an error (X.680 6, 7.1), and it is left out. A
  decoder told to be lenient leaves out such a member of a type without
  an extension marker too, as BER leaves out what is after the members.
- An object of a `SEQUENCE` or a `SET` without a member that is not
  `OPTIONAL` and has no default. An `OPTIONAL` or `DEFAULT` member may
  be given as `null` for not being there, unless its type has a value
  that is `null`, a `NULL` or an open type (X.697 27.3.4): a `DEFAULT`
  one is then its default, and a `null` given twice is still a name
  given twice. A group of additions is there or not as a whole (X.680
  25.13), so one with none of its members is not there, though it has
  members that are not `OPTIONAL`, and an object with an addition has
  every addition before it that is not `OPTIONAL`. One with no addition
  after a `DEFAULT` one is of the version before it, and so has no
  default of it, as PER decodes it.
- An object of a `CHOICE` without exactly one member (X.697 31.3.1), and
  one whose member is not an alternative of a `CHOICE` without an
  extension marker. An alternative of a later version, of a `CHOICE`
  with one, decodes to nothing, with no name.
- An object with a name given more than once, which no object of X.697
  has (27.3.1, 31.3.1, 24.3), lenient or not.
- An object of a `BIT STRING` with any member but `value` and `length`
  (X.697 24.3).
- `NaN`, `Infinity` and `-Infinity` outside a string, which are not
  JSON (ECMA-404 8).

It reads a `REAL` from any JSON number, also one with no fraction, as
`1`, and from `"-0"`, `"-INF"`, `"INF"` and `"NaN"`. A number is the
value it denotes (X.697 23.3), as the float nearest to it, of two as
near the one of an even significand, of any size: `-0` and
`-0.0` are 0, as minus zero is only `"-0"` (X.697 23.1.1, 23.2). A
number that a float of 64 bits does not hold, as `1e400`, which would
be infinite, or `1e-400`, which would be 0, is rejected, and never read
as another value. It rejects a value that is not of the kind of JSON
its type is written as: an `INTEGER` is a number with no fraction and
no exponent, and not a string or a boolean, an `ENUMERATED` a string,
also of an item of a later version, a `SEQUENCE OF` an array, and so
on. Hexadecimal digits are those only, and a `BIT STRING` has as many
bytes as its length takes. A JSON integer has 4300 digits at most, and
an error of an item of a `SEQUENCE OF` or a `SET OF` tells its index,
as `L[1]`.

#### JER encoding instructions

The JER encoding instructions of X.697 are read and applied, and those
of no other encoding reference (see
[Known limitations](https://github.com/boxtheta/asnkit#known-limitations)). The compiler
reads them as X.697 9 to 13 tell, in a syntax tree as they are written:

- In a prefix of a type, as `[JER:UNWRAPPED]`, or as `[UNWRAPPED]` in a
  module of `JER INSTRUCTIONS`, where a tag is then written with `TAG:`
  (X.680 31.2.2, 31.3), as `encoding_prefixes` of the type, a list of
  `JerInstruction` nodes in the order they are written. A prefix of an
  actual parameter or of the type of a field of a class is an error.
- In the `ENCODING-CONTROL JER` section of a module, at most one, after
  its assignments (X.680 54), as `encoding_control` of the `Module`, a
  list of `JerTargetedInstruction` nodes. `targets` is a list of `ALL`,
  `CHOICE`, `ENUMERATED`, `OCTET STRING`, `SEQUENCE` and `SET OF`, and
  `imports_from` of the names of modules of `ALL IMPORTS FROM` (X.697
  12). `encoding_default` of the `Module` is `JER` in a module of `JER
  INSTRUCTIONS`.

A `JerInstruction` has the keyword of its `instruction`, `negated` for
`NOT`, the new name of `NAME AS` in `name`, a text in quotes, or in
`keyword`, as `UPPERCAMELCASED`, and the `changes` of `TEXT`, each a
`JerTextChange` of an `identifier`, or of none for `ALL`, with a `text`
or a `keyword`. A new name or text given as a reference to a value is an
error.

The instructions assigned to a type are those of the targets of the
encoding control section of its module (`ALL` for the types of its
assignments, the others for every type of that kind written in the
module), then those of `ALL IMPORTS FROM` for a reference to a type
imported from that module, then those of its prefixes, the one nearest
the type first (X.697 13.1). Each replaces one of its category before
it, and one with `NOT` takes it away (13.2, 13.3). A reference has those
of the type it refers to, but `NAME`, before its own (9.9). The final
instructions are checked as X.697 14 to 19 tell, with what X.680 and
X.697 7.2 make of the JER-visible constraints, and an error tells the
type, the instruction and the clause.

A compiled specification has the final instructions of a type in its
`jer`, all of them, where they are not those of the type it refers to:
a reference with no `jer` has those of the type it refers to, and
`[68]` is none. `NAME` is only in the `jer` of the type of a member.

- `unwrapped`, of a `CHOICE`, is for each alternative, in the order they
  are defined in, the kinds of JSON values it is written as, as the sum
  of 1 for null, 2 for a boolean, 4 for a number, 8 for a string, 16 for
  an array and 32 for an object. At most one alternative has each but
  32, and those of 32 are all a `SEQUENCE` or a `SET` with no extension
  marker, told apart by their members that must be there (X.697 19.2).
  A `REAL` is 4, as a runtime never writes the `base10Value` object of
  X.697 23.4, and 8 too unless its JER-visible constraints leave out
  minus zero, the infinities and NaN (X.697 7.2, 23.2): single values of
  plus zero, a `WITH COMPONENTS` with single values or value ranges of
  its base, which leaves out the zeros and the special values (X.680
  21.5 NOTE 2), and their unions and intersections, as `REAL (0 | WITH
  COMPONENTS {..., base (10)})`. A value range of a `REAL` is not
  JER-visible (X.697 7.2.2 m), as `REAL (0<..<PLUS-INFINITY)`, nor what
  follows `EXCEPT` (7.2.6) nor a constraint with an extension marker
  (7.2.2 g), which leaves those before it as they are: `REAL (0 | WITH
  COMPONENTS {..., base (10)}) (0, ...)` is 4. And `REAL
  (MINUS-INFINITY<..<PLUS-INFINITY)` has minus zero anyway, which is
  greater than every negative number (X.680 51.4.2 NOTE). A `BIT STRING` is 8 if its size has one value, and else 32.
- `object`, of a `SET OF` of a `SEQUENCE` of two members (X.697 17.2).
- `array`, of a `SEQUENCE` (X.697 14.2).
- `base64`, of an `OCTET STRING` (X.697 15.2).
- `name`, the name of the member in JSON (X.697 16), with the keyword
  applied: `CAPITALIZED` and `UNCAPITALIZED` change the first letter,
  `UPPERCASED` and `LOWERCASED` every letter, and `UPPERCAMELCASED` and
  `LOWERCAMELCASED` leave out each `-` and write the letter after it in
  upper case, and the first letter in upper or lower case (16.1.5).
- `text`, of an `ENUMERATED`, the text of each item, in the order they
  are defined in, the root and then the additions (X.697 18).

JER writes and reads them so, in every runtime alike:

- A `CHOICE` with `unwrapped` is the value of its alternative alone
  (X.697 31.2). A decoder takes the alternative of the kind of JSON
  value given, and of an object the one of which the object has every
  member that must be there and no other; a decoder told to be lenient
  then takes the only one of which the object has every member that
  must be there. A value that is of no alternative is one of a later
  version of a `CHOICE` with an extension marker, which decodes to
  nothing, as a `CHOICE` written with its name does, and an error of
  one with none. An encoder refuses a value of an alternative that it
  would write as a kind of JSON value that is not of those `unwrapped`
  has of the alternative, which a decoder would take as another or as
  none: minus zero, an infinity or NaN of a `REAL` that is a number
  only, and a number of one that is a string only. An `OPTIONAL` member
  of such a `CHOICE`, if it has an extension marker or an alternative
  written as null, may not be given as null for not being there (X.697
  27.3.4).
- A `SET OF` with `object` is an object of a member for each item, named
  by the JER of its first member, a string, and of the JER of its second
  (X.697 30.3). An item of a name given by another before it is an error
  of encoding, and a name given twice of decoding, as in any object.
- A `SEQUENCE` with `array` is an array of its members in the order they
  are defined in, the root and then the additions, `null` for one that
  is not there, and which ends at the last that is (X.697 27.2). A
  decoder takes `null` for a member that is not there, as of an object,
  an array that ends before the last members for those not being there,
  and leaves out what is after the members of a type with an extension
  marker, or of any type when it is told to be lenient: else that is an
  error.
- A member with `name` is named so in JSON, in an object of a `SEQUENCE`
  or a `SET` and of a `CHOICE`, and not by its identifier.
- An `ENUMERATED` with `text` is the text of its item, and not its name.
- An `OCTET STRING` with `base64` is a string of base64 (X.697 25.2),
  with `=` and no line breaks, as RFC 4648 4 writes it. A decoder
  rejects anything else, as a character of another alphabet, a length
  that is not a multiple of 4 or bits past the bytes that are not 0.

The JSON Schema of `asnkitcc schema` describes the same: an `anyOf` of
the alternatives of a `CHOICE` with `unwrapped`, with values of none of
them if it has an extension marker; an object with `propertyNames` and
`additionalProperties` of a `SET OF` with `object`; an array with
`prefixItems` of a `SEQUENCE` with `array`, which has no more items if
it has no extension marker; the names of `name`, the texts of `text`;
and a pattern and `"contentEncoding": "base64"` of an `OCTET STRING`
with `base64`, of which the size is told by the length of the base64,
the same for up to 3 sizes, as a warning tells. The XML Schema and the
DTD, of XER, have none of the instructions of JER.

As a value of any JSON:

```asn1
JsonValue ::= [JER:UNWRAPPED] CHOICE {
    null     NULL,
    boolean  BOOLEAN,
    number   REAL (0 | WITH COMPONENTS {..., base (10)}),
    string   UTF8String,
    array    SEQUENCE OF JsonValue,
    object   [JER:OBJECT] SET OF SEQUENCE { key UTF8String, value JsonValue }
}
```

`tests/files/jer_instructions.asn` has types with each instruction,
and `tests/files/jer_instructions.json` what a decoder makes of JSON
given as them and what it rejects, worked out of X.697.

### XER

XER writes a value in one form of those X.693 allows:

- With no XML declaration. The outermost element is named after the
  type that is encoded, a member after the member and an item of a
  `SEQUENCE OF` or a `SET OF` as [Values](#values) tells, but for an
  item that is a `BOOLEAN`, an `ENUMERATED` or a `CHOICE`, which has no
  element of its own, as the type of the items is or refers to, and so
  one of a `CHOICE` that refers to itself (X.680 26.5, 26.8, Table 5,
  X.693 8.3.5, 8.3.7).

- An element with no text and no elements in it as `<name />`, with a
  space before the `/`. In text, `&`, `<` and `>` are `&amp;`, `&lt;`
  and `&gt;`, and every character that is not ASCII is `&#` and its code
  point in decimal, then `;`. In a character string, a control
  character but tab, line feed and carriage return is the empty
  element of its name in X.680 12.15.5, with no space, as `<bel/>`.

- With `indent`, each element in another one on a line of its own,
  after the spaces of its level, the end tag of an element with
  elements in it on a line of its own, and a line feed after the
  outermost element if it has elements in it.

- A `BOOLEAN` as `<true />` or `<false />` and an `ENUMERATED` as the
  element of the name of its item, in the element of the value. `NULL`
  as an empty element, which as an item of a `SEQUENCE OF` or a `SET OF`
  is named as its type, `<NULL />` or the name of the type it is
  defined as, whatever name the items are given (X.680 26.4, Table 5).

- An `INTEGER` in decimal. A finite `REAL` as `0`, and minus zero as
  `-0` (X.680 21.6, X.693 9.2.1). Any other as the digits that JER
  writes, then `E0`, if it is less than 10 away from 0 and JER writes it
  with no `e`, as `1.5E0`, and else as the fewest digits that read back
  as the same float, with
  one before the `.` and at least one after it, then `E` and the
  exponent, as `1.0E-5` and `1.2345E4`. The infinities and NaN as
  `<PLUS-INFINITY />`, `<MINUS-INFINITY />` and `<NOT-A-NUMBER />`.

- An `OCTET STRING` as hexadecimal digits in upper case, and a `BIT
  STRING` as its bits, each `0` or `1`.

A decoder reads any of the forms of BASIC-XER (X.693 7.3), with white
space between elements (X.693 8.1.4, 8.3.4), and rejects what X.693
does not have of the type:

- A document with a document type declaration, so that there are no
  entities but the five of XML, and an element with a name that is not
  one of XML, lenient or not.
- Anything before the document element but the XML declaration
  `<?xml version="1.0" encoding="UTF-8"?>`, spelled so, and white space
  after it (X.693 8.2.1, 8.2.2), and so a byte order mark, another
  declaration and white space without one, unless the decoder is told
  to be lenient, when it reads them. A declaration of another version of
  XML or another encoding than UTF-8 is an error even then, as the text
  is read otherwise.
- An attribute, a namespace, a comment, a processing instruction and a
  CDATA section, which BASIC-XER does not have (X.693 8.1.2), unless the
  decoder is told to be lenient, when it leaves them out, takes the
  local name of an element, of a prefix declared or not, and the text of
  a CDATA section.
- A document element not named after the type that is decoded (X.693
  8.3.1).
- An element in a `SEQUENCE` or a `SET` of a member its type does not
  have, unless the type has an extension marker and the element is
  where an addition of a later version is (X.693 8.6.2, X.680 6, 7.1):
  in a `SET` anywhere, in a `SEQUENCE` after the root members before
  the additions and the additions themselves, and before those after
  them. It is left out. A decoder told to be lenient leaves out such an
  element of any `SEQUENCE` or `SET`.
- A member given twice, the members of a `SEQUENCE` in another order
  than they are defined in (X.680 25.20), and a `SEQUENCE` or a `SET`
  without a member that is not `OPTIONAL` and has no default, lenient
  or not. The error is at the member. Additions are as in JER: a group
  is there or not as a whole (X.680 25.13), an addition has those that
  are not `OPTIONAL` before it, and a value with no addition after a
  `DEFAULT` one has no default of it.
- A `CHOICE` without exactly one element in it (X.680 29.11), and one
  whose element is not an alternative of a `CHOICE` without an
  extension marker. An alternative of a later version, of a `CHOICE`
  with one, decodes to nothing, with no name (X.693 8.6.3).
- An `ENUMERATED` without exactly one empty element in it (X.693 8.3.7),
  and one of an item it does not have, unless it has an extension
  marker, when it decodes to nothing (X.693 8.6.4). A `BOOLEAN` is
  likewise `<true/>` or `<false/>` (X.693 8.3.5).
- An item of a `SEQUENCE OF` or a `SET OF` in an element not named as
  [Values](#values) tells, but for a `BOOLEAN`, an `ENUMERATED` and a
  `CHOICE`, which have none, and a `NULL`, which is named as its type
  (X.680 26.3 to 26.10). A decoder told to be lenient reads a `NULL`
  named as the items are too, as XER was written before, and a `CHOICE`
  in an element named as the items are, as the runtime for Python wrote
  an item of a `CHOICE` that refers to itself before. The error
  tells the index of the item, as `L[1]`.
- Text where there are elements, as in a `SEQUENCE`, a `CHOICE` or an
  `ENUMERATED`, but white space, and elements where there is text, as in
  an `INTEGER` or a string, but the control characters of X.680
  12.15.5. A `NULL` with anything in it but white space (X.680 24.3).
- An `INTEGER` but decimal digits, after `-` or not, with no `+`, no 0
  before another digit and no `-0` (X.680 19.9, 12.8), with white
  space around them or not, of 4300 digits at most. White space is
  taken around the text of an `OBJECT IDENTIFIER`, a `DATE`, a
  `TIME-OF-DAY`, a `DATE-TIME` and a `DURATION` too, which is around
  lexical items (X.680 12.1.4), and not around that of a `UTCTime` or a
  `GeneralizedTime`, an `xmlcstring` of which it is a character.
- A `REAL` that is not a `realnumber` (X.680 12.9): one with a 0 before
  its first digit but before a point and a fraction that is not all 0,
  as `00`, `01.5` or `0.0E0`, and one with a 0 before the first digit
  of its exponent, as `1E05` (X.693 9.2.4). A decoder told to be lenient
  reads them, as XER was written with `0.0E0`.
- A `REAL` that a float of 64 bits does not hold, as `1E400`, which
  would be infinite, or `1E-400`, which would be 0, rejected and never
  read as another value. `-0` is minus zero (X.680 21.8), unlike in JER,
  where minus zero is only `"-0"`. The infinities and NaN are only the
  empty elements (X.693 8.3.8), with white space around them or not,
  and not `INF` or `NaN`.

### Where the runtimes differ from the standards

What the runtimes here write is what `tests/vectors` holds, and a
runtime that is to agree with them does the same. Where that is
known not to be what a standard says, so that a runtime that follows
the standard writes other bytes, it is told here, to be fixed. There
is no such place known now.

## Locations

`location` tells where in the ASN.1 files something is found, as a
list of three numbers:

1. The index of the file among the files parsed, counted from 0. It
   is the index in `sources` of the metadata, unless other metadata
   was given when the file was made.

2. The line, counted from 1.

3. The column, counted from 1, as a number of characters and not of
   bytes.

It is the place of the first character of the name of a module, an
assignment, a member or a field of an object class. Only an
`.asnst` file has locations.

## Pragmas

A pragma is a comment that tells a plugin something the ASN.1 has no
way to, as what a type is to an RPC framework built on asnkit:

```text
--@ rpc.package = greeter.v1
Greeter DEFINITIONS AUTOMATIC TAGS ::= BEGIN

--@ rpc.message
--@ go-name = HelloRequest
HelloRequest ::= SEQUENCE {
    --@ json.name = the_name
    name UTF8String
}

END
```

- A pragma is a single line comment that begins with `--@`, on a line
  of its own. Anything else, as `-- @`, or `--@` in a comment of
  several lines, is a comment and nothing more.

- It is `--@ key = value`, or `--@ key`, whose value is the empty
  string. The key is a letter followed by letters, digits, `.`, `-`
  and `_`. The value is the text after the first `=`, up to where the
  comment ends: the end of the line, or the next `--`. Both are
  trimmed of whitespace.

- It is of the module, the assignment, the member of a `SEQUENCE`, a
  `SET` or a `CHOICE`, or the field of an object class that comes
  after it, with nothing but whitespace and other comments between
  them. A pragma is not of a member of a type in a constraint.

- What it is of has it in `pragmas`, with the others of the same, in
  the order they are written. A key is only given once to the same.

A pragma that is not on a line of its own, that comes before something
else, as an item of an `ENUMERATED`, an extension marker or `END`, or
before nothing, a key that is not one and a key given twice are
errors.

Only an `.asnst` file has pragmas. What a key means is for the plugins
to tell, and they had better use a prefix of their own, as `rpc.`. The
one key asnkit itself reads is `schema_comment`, of a module, which is
the comment of the schemas `asnkitcc schema` writes of its types.

## Versions

The minor version is incremented when a field is added to a kind of
node, which is always last in its fields, or a key to the metadata. A
reader of an earlier minor version reads such a file by ignoring what
it does not know of. A file is written with the lowest minor version
that has all it holds.

- 2.1 added `type` to `NamedValue`, for a value of an open type in a
  default. A reader of 2.0 takes such a default for one it does not
  read, a default of a value not known.

- 2.2 added `single_values` to the types and to `ComponentConstraint`
  and `ElementConstraint`, the [single values of a
  string](#single-values-of-a-string). A reader of 2.0 or 2.1 ignores
  them, which it may, as no codec uses them. The `.asnst` file is
  still 1.2, as a syntax tree never has them. It added `real_values`
  to the types too, the [values of a REAL](#values-of-a-real), which
  a reader of 2.0 or 2.1 ignores as well.

- 3.0 added `jer` to the types, the [JER encoding
  instructions](#jer-encoding-instructions), and the kind 68,
  `JerInstructions`. It is a major version, as a reader that ignored
  them would write and read other JSON: a file is of version 3.0 only
  if a type has `jer`, and else of version 2, as before. The readers of
  this release read both, and those of 2.0.0-rc91 and before reject
  3.0. The `.asnst` file is 1.3 if its tree has `encoding_prefixes`,
  `encoding_default` or `encoding_control`, and else 1.2: the kinds 69
  to 71 are only found in them, and a reader of 1.2, which ignores keys
  it does not know of, reads the tree without its instructions.

The major version is incremented on any other change, as a new kind
of node, a field that is removed or a field that changes meaning. A
reader rejects a file of another major version.

A number of a kind and a place of a field are never given to
something else.

## Not yet specified

- The registration of the [media types](#media-types) with IANA.

- A description of the nodes in CDDL (RFC 8610).

- Files to test a reader of the container with beyond the corpus of
  `examples/corpus`.

- Whether the size of the file is to be part of it, for a device
  that is not told by what it receives it over.

- Compression. A file of RRC 14.4.0 is 441 kB, and 72 kB with
  Zstandard.
