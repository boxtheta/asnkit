# Changelog

All packages of asnkit are released together, with one version. The
format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the versions [Semantic Versioning](https://semver.org/), as
`docs/versioning.md` says: a major release may break the public API, a
minor release may change what is encoded and decoded, and a patch
release changes neither. `SECURITY.md` tells which releases get
security fixes.

## [Unreleased]

### Added

- `asnkitrt` (Rust): `time::generalized_time_to_string_with_seconds()`
  and `time::utc_time_to_string_with_seconds()`, the strings the text
  codecs write.
- `asnkitrt` (Python): the `with_seconds` argument of
  `generalized_time_from_datetime()` and `utc_time_from_datetime()`.
- The release workflow publishes `org.boxtheta:asnkitrt`, the runtime
  for the JVM, to Maven Central, signed, as well as to GitHub Packages.
  2.0.0 is on Maven Central too, published by hand. `RELEASING.md`
  names the secrets of the repository the workflow needs.
- `asnkitrt::wire` (Rust): `ber::Reader::open()`, `enter()`, `leave()`
  and `below()`, and `per::Reader::below()`, with which the code
  `asnkit-gen-rust-codec` makes counts the levels of a value as the
  runtime does.

### Changed

- `asnkit-gen-rust-codec`: the code it makes decodes data as deep as
  the runtime does, 128 levels below the type decoded, and refuses it a
  level deeper. Each member, alternative and element is a level, in an
  open type too, and an explicit tag is at the level of what it is
  around. In BER and DER it counted each constructed TLV, and so
  decoded a level less than the runtime, as a string in parts 127 deep
  in a member, far less through explicit tags, and more where a
  `CHOICE` has no tag of its own. In UPER it did not count a `SEQUENCE
  OF` or a `SET OF`, and decoded `Json ::= CHOICE { number INTEGER,
  array SEQUENCE OF Json }` with 64 arrays around a number, which the
  runtime refuses. Generate the code again: code that 2.0.0 made still
  builds with this runtime, and counts as it did, but for a string in
  parts of BER, which it reads a level deeper.
- The offset of a decoding error of OER is in bytes, as it is
  documented, in the runtimes for Rust and Python and in those made of
  the runtime for Rust. It was in bits, but for a `REAL` and an `OBJECT
  IDENTIFIER` in Rust, and `asnkitcc convert` told the bits as `(at
  byte 16)` where it now tells `(at byte 2)`.
- `asnkitrt` (Python): `check_constraints` leaves a value of another
  Python type than that of its type, as an `int` for an `IA5String`, to
  the type checker and the codec, as the other runtimes do. It raised a
  bare `TypeError` or `IndexError`. An `INTEGER` that is neither an
  `int` nor the name of a named number is an `EncodeError` at its
  member.

### Fixed

- JER, XER and GSER write the seconds of a `GeneralizedTime` and of a
  `UTCTime` when they are 00, as DER does, in every runtime that has
  the codec: the `GeneralizedTime` `20261213035100Z` was written
  `202612130351Z`, and is now written as it is read. The offset is
  written as before, and the form with no seconds is still read. BER
  and OER encode as before.
- `asnkit-gen-rust`: a type that is a `SEQUENCE OF` or a `SET OF` of
  itself with no `SEQUENCE`, `SET` or `CHOICE` between, as `LL ::=
  SEQUENCE OF LL`, or of another list that comes back to it, is a
  struct of its own that holds the `Vec`, `pub struct LL(pub Vec<LL>);`,
  and is encoded as the list. The alias it wrote, `pub type LL =
  Vec<LL>;`, did not compile.
- `asnkit-gen-python`: such a type is a type alias of a list of itself,
  `LL: TypeAlias = "list[LL]"`, where the plugin ended in a
  `RecursionError`, and a list that holds itself through a `CHOICE`
  written in it, as `Inline ::= SEQUENCE OF CHOICE { list Inline, ...
  }`, is generated, where it was an error of two types of one name.
- `asnkitrt` (Python): octets that are not the characters of a string
  in BER, DER, OER, PER and UPER are told as the runtimes for Rust and
  the JVM tell them, as `Question.question: The string is not UTF-8.`
  with the offset of the string, and no longer as `Malformed data:
  UnicodeDecodeError` with neither member nor offset. A character
  outside the permitted alphabet in PER and UPER has the words and the
  offset of the runtime for Rust, and a `UniversalString` with a value
  beyond U+10FFFF is a `DecodeError`, where it was a `ValueError`.
- `asnkitrt` (Python), DER: a `BMPString` with a pair of surrogates is
  refused, and a character beyond the Basic Multilingual Plane is not
  written as one, as in BER and the other runtimes.

## [2.0.0] - 2026-12-12

The stable release of 2.0. It is 2.0.0-rc91 with the null of the JSON
Schema, the offsets of the errors of JER and XER, and the JER encoding
instructions of X.697, told below.
This section tells what changed since 1.2.0, as it is in 2.0.0: what a
release candidate added and a later one changed or removed is told as
it ended. The sections of the release candidates, from 2.0.0-rc1 to
2.0.0-rc91, in
[CHANGELOG.md](https://github.com/boxtheta/asnkit/blob/v2.0.0/CHANGELOG.md),
tell each change in full, with the values it affects.

To upgrade from 1.2.0, compile every specification again, as 2.0.0
does not read the version 1 `.asni` files of 1.2.0, nor 1.2.0 the
version 2 files of 2.0.0; leave out the signing, the encryption, the
nonces and the binding of `.asni` files, which are removed; load a
specification in Python with `asnkitrt.load()`, as the dictionaries of
specifications, deprecated in 1.2.0, are removed; and expect the
compiler to refuse specifications it compiled in silence, and some
values to be encoded and decoded otherwise. What breaks code, files or
scripts that worked with 1.2.0 is marked **Breaking:**.

### Added

- `org.boxtheta:asnkitrt`, a runtime for the JVM, in Kotlin, for Java
  17 or later, in `packages/asnkitrt-jvm`: it loads `.asni` files,
  encodes and decodes with BER, DER, JER and XER, and checks
  constraints. It is published to GitHub Packages, at
  `https://maven.pkg.github.com/boxtheta/asnkit`, which needs a token of
  GitHub that can `read:packages`, and is not on Maven Central yet.
- `asnkitrt-c`: `include/asnkitrt.hpp`, the runtime for C++17 and
  later, a header only over `asnkitrt.h`; `asnkit_last_error_status()`;
  and `ASNKIT_OBJECT_IDENTIFIER`, with
  `asnkit_value_new_object_identifier()`,
  `asnkit_value_object_identifier()` and
  `asnkit_value_object_identifier_bytes()`.
- `asnkit-gen-rust-codec`, a plugin that makes Rust code that encodes
  and decodes the types of a specification with BER, DER or UPER
  (`--plugin-opt codec=ber|der|uper`) without loading it, for embedded
  targets: it encodes into a buffer that is given, and a decoded value
  borrows the data. It does not support `REAL`, `EXTERNAL`, `CHARACTER
  STRING`, `DATE`, `TIME-OF-DAY`, `DATE-TIME`, `DURATION`, the table of
  an `ANY DEFINED BY` and a `SEQUENCE OF` or `SET OF` of itself, as `T
  ::= SEQUENCE OF T`, yet. Data nested more than 128 levels deep, as
  the code counts them, is an error, in UPER also in an open type, and
  open types in one another are written in a time of the square of
  their depth. It is built on `asnkitrt::wire`, new in the runtime for
  Rust, of which the readers and writers do not allocate.
- GSER in the runtime for Rust, written as the runtime for Python
  writes it, and read too, with the feature `gser`, on by default, and
  so in the runtimes for WebAssembly and C and in `asnkitcc convert`.
- `asnkitcc schema`, which writes a JSON Schema (draft 2020-12) of the
  JER of the types of a specification, or an XML Schema (XSD 1.0) or a
  DTD of their BASIC-XER (`--format json-schema`, `xsd` or `dtd`), of
  all of them or of those given with `-t`. What a schema can not tell,
  as an `ANY`, is an error, or left out with `--skip-unsupported`. The
  schemas have the sizes, alphabets and single values of strings, the
  values of a `REAL` and the defaults of members, and never refuse a
  value of the type: the JSON Schema takes `null` for an `OPTIONAL` or
  `DEFAULT` member that is not a `NULL`, as the JER decoders read it
  as the member not being there (X.697 27.3.4). `asnkit-compiler` on
  npm has `schema()`, and the playground makes them.
- Warnings of the compiler: `RecursiveType`; `UnknownObjectClass`,
  `ObjectNotOfSyntax`, `UnknownType`, `SettingOfWrongKind`,
  `MissingSetting` and `UnknownObject`, of information objects that are
  wrong; `NotRead`, of what it does not read or check, as a constraint
  no runtime checks; and `LimitReached`, of what meets a limit of the
  compiler. `asnkitcc compile`, `generate`, `schema` and `convert` print
  them on standard error, and `--quiet` leaves out `NotRead`.
  `compile_to_asni_with_warnings()` of `asnkit-compiler` gives them, as
  does `compileWithSummary()` of the compiler on npm.
- `asnkitcc --any-defined-by FILE`, of `compile`, `generate` and
  `schema`: the types of an `ANY DEFINED BY`, in TOML, which the `.asni`
  file carries to the runtimes. `CompileOptions` and
  `compile_to_asni_with_options()` of `asnkit-compiler` take them.
- `asnkitcc -h`, `--help` and `help`, which write the usage to standard
  output, and `-V`, `--version` and `version`, which tell the versions
  of `asnkitcc` and of the plugins it finds.
- Pragmas: comments `--@ key = value` before a module, an assignment, a
  member or a field of a class, to tell plugins what ASN.1 has no way
  to, as `pragmas` in the syntax tree and in `asnkitrt.syntax`.
- Information objects: the compiler reads the object fields and
  object-set fields of classes, `OPTIONAL`, `UNIQUE` and `DEFAULT` of
  every field, and `EXCEPT`, `ALL EXCEPT`, `^` and `INTERSECTION` in
  object sets. `information_objects()` of `asnkit-compiler` gives the
  classes, objects and object sets resolved; it is not yet stable, and
  may change in a minor release.
- `CHARACTER STRING` (X.680 44), which the runtimes did not support:
  the compiler checks its values as those of its associated type, and
  every runtime encodes and decodes it so with each of its codecs. Its
  `SIZE` is not checked, and is told as a `LimitReached`.
  `asnkit-gen-rust` makes a struct of it, and `asnkit-gen-python` a data
  class.
- The runtime for Rust: `asnkitrt::value::ObjectIdentifier`,
  `Specification::decode_owned()`, `Value::into_owned()`,
  `Value::reborrow()` and `Error::BufferTooSmall`.
- `asnkit-gen-rust`: the named numbers of an `INTEGER` are constants,
  as `OneAsymmetricKey::VERSION_V1`.
- The JER encoding instructions of X.697: `UNWRAPPED`, which writes a
  `CHOICE` as the value of its alternative alone, `OBJECT`, which
  writes a `SET OF` of pairs as an object, `ARRAY`, which writes a
  `SEQUENCE` as an array, `NAME`, which renames a member, `TEXT`, which
  gives the items of an `ENUMERATED` other texts, and `BASE64`, which
  writes an `OCTET STRING` in base64. The compiler reads them in
  prefixes, as `[JER:UNWRAPPED]`, in an `ENCODING-CONTROL JER` section,
  of which the targets are `ALL`, `CHOICE`, `ENUMERATED`, `OCTET
  STRING`, `SEQUENCE`, `SET OF` and `ALL IMPORTS FROM` a module, and
  with no encoding reference in a module of `JER INSTRUCTIONS`; works
  out the final instructions of each type (X.697 13); and refuses those
  that X.697 does not allow, as two alternatives of a `CHOICE` that is
  `UNWRAPPED` that are both written as a string. A `REAL` is written as
  a string for minus zero, the infinities and NaN, and so is a number
  only if its JER-visible constraints leave them out (X.697 7.2): single
  values of zero and a `WITH COMPONENTS` of its base, of single values
  or value ranges, as `REAL (0 | WITH COMPONENTS {..., base (10)})`. A
  value range of a `REAL`, as `REAL (0<..<PLUS-INFINITY)`, is not
  JER-visible, and the error tells so. Nor is a constraint with an
  extension marker, which leaves those it is applied to as they are:
  `REAL (0 | WITH COMPONENTS {..., base (10)}) (0, ...)` is a number,
  and the schemas of `asnkitcc schema` have it so, of the values of the
  root of the type its constraint is applied to (X.680 50.11, I.4.2.3),
  which `real_values` of `.asni` 2.2 has after the extension marker. A
  JER encoder refuses a value of an alternative of a `CHOICE` that is
  `UNWRAPPED` that it would write as a kind of JSON value the
  alternative is not written as, as minus zero, an infinity or NaN of
  such a `REAL`, which a decoder would take as another alternative. The
  JER of the runtimes for Rust, Python and the JVM, and so of
  WebAssembly, C and
  `asnkitcc convert`, encodes and decodes with them, and the JSON
  Schema of `asnkitcc schema` describes the JSON they make; the XML
  Schema and the DTD, of XER, do not change. A value of any JSON is
  `[JER:UNWRAPPED] CHOICE { ..., object [JER:OBJECT] SET OF SEQUENCE {
  key UTF8String, value JsonValue } }`, as `docs/file_formats.md`
  tells. A new name or text is a string in quotes or a keyword, as
  `LOWERCAMELCASED`.
- `.asni` 2.1, 2.2 and 3.0, and `.asnst` 1.3: a value of an open type
  in a default, and the single values of a string and the values of a
  `REAL`, for the schemas, which a reader of 2.0 reads, and the JER
  encoding instructions of the types, which only a reader of 2.0.0
  reads, as a file that has them is of version 3.0, and so the syntax
  tree. A file is written with the lowest version that has all it
  holds: one with no JER encoding instruction is as it was.
- Builds of `asnkitcc`, `asnkit-gen-rust` and `asnkit-gen-rust-codec`
  for Linux (x86-64 and ARM64, linked statically), macOS (Apple silicon
  and Intel) and Windows (x86-64), on
  [BoxTheta Warehouse](https://warehouse.boxtheta.com/products/asnkit),
  to download without an account.

### Changed

- **Breaking:** `.asni` files are of version 2, with a header of 10
  bytes that has the CRC-32 of the rest of the file at offset 6, which
  every runtime checks before it reads any CBOR. It detects corruption,
  not tampering. A version 1 file is rejected: compile it again.
- `.asnst` files are of version 1.2, of which a reader of 1.0 ignores
  what it does not know: the pragmas, the fields of classes and the
  parameters of classes, objects and object sets. A value setting of an
  object and the `DEFAULT` of a field of a class are values of the type
  of the field, where they were text: `TRUE` is `true`.
- **Breaking:** the runtime for Rust: `Value` is `Value<'a>`, and a
  decoded value borrows from the specification and the data where it
  can: the names, `Value::Text`, `Value::Bytes` and `Value::Bits` are
  `Cow`s. Build a value with `("id".into(), …)` and
  `Value::Text("…".into())`.
- **Breaking:** the runtime for Rust: an `OBJECT IDENTIFIER` is a
  `Value::ObjectIdentifier`, no longer a `Value::Text`, and an arc of
  2^127 or more is an error. The runtimes for Python and WebAssembly
  still have it as a string.
- **Breaking:** the runtime for Rust: an error with a value tells where
  in it it is, as `Certificate.tbsCertificate.extensions[1].critical:
  Expected data of type bool.` `Error::Encode`, `Error::Decode`,
  `Error::Constraints` and `Error::Unsupported` have a `Location`, and
  `Error` is no longer `Copy`. The messages of the C API and of
  `asnkitcc convert` start with it, and an error of the runtime for
  WebAssembly has it as `path`.
- **Breaking:** the runtime for Rust: the effective constraints of a
  type are `Types::constraints(id)`, in place of the `effective_*`
  fields of its `TypeNode`, and the fields of the constraints of the
  type itself are no more. `TypeNode::inner`, the `Members` of a kind
  and `MemberInfo::default` are boxed, `Kind` has `CharacterString`,
  and `node::Type` and `node::Constraint` have fields more. `Checks`
  holds only `max_depth`, and a corrupt file is `Error::BadChecksum`.
- The runtime for Rust, and so the runtimes for WebAssembly and C and
  `asnkitcc`, encode and decode several times as fast, with the same
  bytes, and a loaded specification keeps about a fifth of the memory.
- **Breaking:** `asnkit-compiler`: `compile_to_asni()` and
  `compile_to_asni_with_summary()` take only the `Input`. `Input`,
  `ast::Value` and `ast::Type` are `#[non_exhaustive]`, a `Type` is made
  with `Type::new()`, and nodes of `ast` have fields more.
- **Breaking:** `asnkitrt` (Python): `load()`, `load_asni()` and
  `load_asni_file()` no longer take the options of nonces, binding,
  signatures and decryption, and take `lenient` by keyword only.
  `syntax.from_asni()` and `syntax.from_asni_file()` take only the file,
  as does `use_asni()` of a module that `asnkit-gen-python` makes with
  `embed=false`.
- `asnkitrt` (Python): `decode()` raises a `DecodeError` for any data
  that is not what the codec writes, and `load()` a `CompileError` for a
  file that is not a compiled specification, where some were a
  `ValueError`, a `KeyError` or another exception that is not an
  `asnkitrt.Error`. The messages of JER and XER are those of the other
  runtimes.
- **Breaking:** `asnkitrt` (Python): a value nested more than 128 levels
  below the type encoded or decoded is refused, as the runtimes for Rust
  and the JVM refuse it, with every codec and the checker of
  constraints, where 1.2.0 went as deep as the recursion limit of Python
  let it and raised a `RecursionError` deeper. The levels are counted
  as the other runtimes count them, and the error is theirs, at the
  same location and offset: a `DecodeError`, `The data is nested too
  deeply.`, and an `EncodeError` or a `ConstraintsError`, `The value is
  nested too deeply.`. The recursion limit of Python is left as it is:
  a value as deep as may be, or deeper, takes up to 920 frames below
  the call, with BER, which the default limit of 1000 holds for a call
  made less than 80 frames deep, and a thread with a stack of 256 KiB
  is enough. With a lower limit, a `RecursionError` is raised as it is,
  and not said to be of the data. The checker of types leaves a value
  nested too deeply to the encoder, which refuses it as its codec
  counts the levels. An error in an item of a `SEQUENCE OF` or a
  `SET OF` tells its index with BER, DER, OER, PER, UPER and GSER and
  of the checker of constraints too, as
  `A[1]: Expected an integer between 3 and 5, but got 6.`, and one in a
  type in itself each level of it, as `T.a.a.a`, where they were left
  out.
- **Breaking:** `asnkit-gen-rust`: a `BIT STRING` with named bits is a
  newtype of `BitString`, with a constant, a getter and a setter for
  each bit: code that used the `BitString` uses `.0`. An `OBJECT
  IDENTIFIER` is an `asnkitrt::value::ObjectIdentifier<'static>`, and an
  `ANY` an `asnkitrt::value::Value<'static>`.
- **Breaking:** the compiler refuses what it compiled in silence, into
  a file that the runtimes refused or that did not mean what was
  written, with an error that tells what is wrong and where:
  - A value that is not of its type, wherever it is written, as
    `INTEGER DEFAULT 1.5`, `BOOLEAN DEFAULT 1`, `INTEGER (0..7) DEFAULT
    9`, `REAL (0..10) DEFAULT -0`, an `OBJECT IDENTIFIER` with a name
    that names nothing or an arc that is not valid, as `{ 1 40 }`, and
    a value defined by itself.
  - A constraint of a form its type can not have (X.680 51.1), as
    `IA5String (5)` or `BOOLEAN (SIZE (1))`, which was dropped, and one
    that permits no value, as `INTEGER (5..1)`, `REAL (5..1)` or
    `UTF8String ("abc") (SIZE (1))`, which the runtimes took for no
    constraint. A root that is extensible, as `(5..1, ...)`, is taken.
  - A type defined by itself alone, as `A ::= B` and `B ::= [0] A`, and
    one of which every value holds another, as `Never ::= SEQUENCE {
    next Never }`.
  - Two members, alternatives, named numbers, named bits or items of an
    `ENUMERATED` of one name, or of one number, and two objects of a set
    with the same value of a `UNIQUE` field.
  - A number with a zero before its other digits, as `[00]`, `-0` as a
    named number, a real number beyond a double, as `1e309`, a tag
    number beyond 2^64 - 1, and what is nested more than 64 levels
    deep, some of which panicked or aborted.
- The compiler tells that an encoding instruction of an encoding
  reference but JER, as `[XER:UNTAGGED]` or `XER INSTRUCTIONS`, is not
  supported, where it was an `Invalid ASN.1 syntax`; those of JER are
  compiled, as told above. It holds a real number as the double nearest
  it, and has limits, which the README of `asnkit-compiler` tells.

What is encoded and decoded changes as follows:

- Defaults are compiled to the values they are, which the runtimes for
  Rust, Python and the JVM use alike, where some were left as written
  and taken for no default, or for another value: a default by
  reference or with names in it, a `REAL` in braces or of a special
  value, `REAL DEFAULT -0`, which is minus zero, `DEFAULT {}`, a time
  type, `NULL DEFAULT NULL`, an `OBJECT IDENTIFIER` in braces, a bstring
  or an hstring of a `BIT STRING`, as `'1100'B`, which was `0011`, and a
  dummy value of a parameterized type. A value is compared with a
  default as the same abstract value, with the defaults of its members
  filled in. A member equal to its default is so left out in DER, PER,
  UPER and OER, and one left out is decoded as its default.
- A default the runtimes can not know, as one imported from a module
  that is not given, makes a member with a presence bit in PER, UPER and
  OER that may be left out, where it was mandatory. A default with a
  value of an open type, as `hashAlgorithm DEFAULT sha1` of RFC 4055, is
  its encoding in BER, DER, PER, UPER and OER, so that DER `3000` of
  `RSASSA-PSS-params`, which was refused, decodes to its four defaults.
- A `SEQUENCE` with two extension markers: automatic tagging numbers the
  root members after the second marker before the additions (X.680
  25.10), and BER, DER, JER and XER write the members in the order they
  are defined in (X.690 8.9.2, X.680 25.20): of `SEQUENCE { a INTEGER,
  ..., b BOOLEAN, ..., c NULL }`, `c` is `[1]` and after `b`.
- `EXTENSIBILITY IMPLIED` also makes extensible an `ENUMERATED`, the
  element of a `SEQUENCE OF` or a `SET OF` and a type written in place
  as an actual parameter, whatever the order of the files (X.680 13.4).
  A type written in place as an actual parameter is tagged as its module
  has it, and `COMPONENTS OF` takes in members with the tags of the type
  they are written in.
- The items of an `ENUMERATED` without a number are numbered as X.680
  20.3 and 20.6 say, with the numbers given by reference counted: `d` of
  `ENUMERATED { a, b(2), ..., c, d }` is 3, where it was refused.
- BER and DER, in every runtime: data after the members of a `SEQUENCE`
  or a `SET` other than additions, a value that ends after the contents
  it is in, and a tag number not in as few bytes as possible (X.690
  8.1.2) are a `DecodeError`. `lenient`, which the BER codec now looks
  at too, leaves out what follows the members.
- OER, PER and UPER: a tag number of OER not in as few bytes as
  possible, an `INTEGER` or a length of no bytes, a `BIT STRING` with
  more than 7 unused bits, and the index of an addition in a length of
  no bytes, which was read as 0, are a `DecodeError`, and the runtime
  for Rust rejects a `DATE`, a `TIME-OF-DAY` or a `DATE-TIME` that is
  not one.
- An `OBJECT IDENTIFIER` given as text with a first arc above 2, or a
  second arc above 39 under 0 and 1, is an error, where `3.7` was
  encoded as `2.47`.
- JER: the decoder rejects what X.697 does not write of the type: an
  object of a `CHOICE` with more than one member, a member that a type
  without an extension marker does not have, which `lenient` leaves
  out, a name given twice, a number for an extensible `ENUMERATED`,
  `NaN` and `Infinity` outside a string, and, in the runtime for Python,
  a value not of the kind of JSON of its type and a missing mandatory
  member. A number is the value it denotes: `-0.0` is 0, and `1e400` is
  an error. An `OPTIONAL` or `DEFAULT` member that is not there may be
  given as `null` (X.697 27.3.4), and an extension addition group is
  there or not as a whole (X.680 25.13).
- XER: the decoder rejects what BASIC-XER (X.693 8) does not have: more
  than one alternative of a `CHOICE`, a member given twice, out of
  order or that the type does not have, an element of another name,
  attributes, namespaces, comments, processing instructions, CDATA, a
  declaration other than `<?xml version="1.0" encoding="UTF-8"?>`, an
  `INTEGER` as `+1` or `01`, and a `REAL` that is not a `realnumber`.
  `lenient` leaves out or reads some of them, as `0.0E0`, which earlier
  versions wrote. The encoders write 0 as `0` and minus zero as `-0`,
  where they wrote `0.0E0` and `-0.0E0`, and an item of a `SEQUENCE OF`
  that is a `NULL` as `<NULL />`, whatever name the items are given
  (X.680 26.4). An addition group is there or not as a whole, as in
  JER.

### Removed

- **Breaking:** the signing, the encryption, the nonces and the binding
  of `.asni` files, which belong in the system that distributes them,
  as a firmware update system: the options `--nonce`, `--bound-to`,
  `--signing-key-file`, `--signing-key-id`, `--encryption-key-file` and
  `--encryption-key-id` of `asnkitcc`, and those of the compiler and the
  runtime for WebAssembly, which fail if given; the setters of them and
  `ASNKIT_KEY_*` of the C API; the features `signing` and `encryption`,
  `Protection`, `derive_key_id`, `container::Binding` and
  `Metadata::bound_to` in Rust; and the extras `signing` and
  `encryption` and `Metadata.bound_to` in Python.
- **Breaking:** the dictionaries of specifications in the runtime for
  Python, deprecated in 1.2.0: `asnkitrt.runtime.load_dict()` and
  `asnkitrt.syntax.from_dict()`, `to_dict()`, `compiled_from_dict()`
  and `compiled_to_dict()`. Load an `.asni` file or a compiled
  specification with `asnkitrt.load()`, and read the nodes of a syntax
  tree or a compiled specification instead.

### Fixed

- `GeneralizedTime`, in every runtime: a time read from DER, CER, PER or
  UPER is in UTC, where it was read as a local time.
- Aligned PER: an index of 64 or more of an addition of a `CHOICE` or an
  `ENUMERATED`, and the number of 65 to 127 additions of a `SEQUENCE`
  or a `SET`, are written with the padding before their length (X.691
  11.6.2): `x64` of a `CHOICE` was `C0 50 00 01 80` and is `C0 01 40 01
  80`. What earlier versions wrote of such a value is no longer read as
  that value.
- PER and UPER: a value of an extensible constraint whose root has no
  value, as `INTEGER (5..1, ...)`, has the extension bit 1 (X.691 13.1),
  and the index of an addition of 2^64 or more is one of a later
  version, where it was taken modulo that number.
- BER: a `SEQUENCE` or a `SET` of indefinite length with additions not
  known was not decoded.
- XER, in the runtime for Python: an item of a `SEQUENCE OF` or a
  `SET OF` of a `CHOICE` that refers to itself, as `JsonValue ::=
  CHOICE { number REAL, array SEQUENCE OF JsonValue }`, is the element
  of its alternative (X.680 26.5, 26.8, Table 5), as in the other
  runtimes, where it was in an element named as the items are:
  `<number>1.5E0</number>` in an `array`, where it was
  `<JsonValue><number>1.5E0</number></JsonValue>`. Neither runtime read
  what the other wrote. Told to be lenient, every runtime reads what
  the runtime for Python wrote.
- XER: an item of a `SEQUENCE OF` of `EXTERNAL` is `<SEQUENCE>` (X.680
  Table 4), where it was `<EXTERNAL>`. The runtime for Python wrote a
  tab, a line feed or a carriage return that was the whole text of a
  string, or alone between control characters, as `<ctl-- />`, which no
  decoder read.
- JER and XER, in every runtime: a decoding error tells where it is, in
  bytes of the UTF-8 of the data, where its offset was 0 (Rust, the JVM)
  or none (Python): the quote of the name of a member that the type does
  not have or that is given twice, the `{` of the object or the `<` of
  the element a member is not found in, the first byte of a JSON value
  or the `<` of the element of a value that is wrong, the `<` of an
  element that is given twice or out of order, and where what XER does
  not have begins. JSON that is not JSON is an error where the runtime
  for Rust finds it, in every runtime, in place of `Malformed data:
  JSONDecodeError: ...` (Python) and `Bad JSON: ...` (the JVM), and XML
  that is not XML tells what is wrong, and where, the same in every
  runtime, in place of `Bad XML.`: an end of the data before the
  document element is closed, an end tag that does not match, a tag,
  reference, character or markup that is not well formed, or what is
  outside the document element. XML nested more than 128 deep is refused
  in Python too, and a tag too deep that is not well formed is told as
  such, in every runtime. The name given twice in a JSON object that an
  error tells is the first in the object, in Rust as in the other
  runtimes, where it was the first in alphabetical order. The runtime
  for Rust refuses a comment with `--`, `]]>` in text, a processing
  instruction named `xml`, `&#X` and attributes that are not well
  formed, as the others did. `asnkitcc convert` decodes JER, XER and
  GSER data as it is given, with the white-space it ends in, where it
  left that out first, so that an error of data that ends too soon is at
  the end of the data, as in every runtime, and white-space in a string
  or a comment the data ends in is not lost.
- A `REAL` given as an integer of 2^127 or more is the nearest float in
  the runtime for Rust, where it was another.
- The runtime for Python: a `SEQUENCE OF` in DER with an element of
  another tag was decoded without end, one in OER or PER of `NULL` as
  long as its length said, and OER took time with the square of the
  size of the data; an `OBJECT IDENTIFIER` of a first subidentifier of
  120 or more was decoded as other arcs; and more than 127 additions in
  PER were a `NotImplementedError`.
- A specification of classes whose fields hold each other aborted the
  runtimes as it was loaded.
- The compiler looks up a name where it is written, in a type given
  actual parameters and in a member that `COMPONENTS OF` takes in from
  another module, where it took one of another module in silence.
  `COMPONENTS OF` is taken in at any depth, of a type by reference and
  of a dummy parameter, where it took in nothing or was left in the
  file, and a dummy value in a `DEFAULT` is given its actual value.
- The compiler reads what it refused: a tag as `[TAG: APPLICATION 3]`,
  `TAG INSTRUCTIONS`, two quotes in a string as one, a string over
  lines, `1e5`, a value of a `CHOICE` and an item of an `ENUMERATED` as
  single values of a constraint, a tagged type as an actual parameter,
  a reference as `SEQUENCE-Foo`, and a number or a tag by reference
  through a value that names another.
- The compiler no longer aborts on a module that imports a name from
  itself, nor takes time that grows exponentially with the depth of
  types in constraints, or with the square of the assignments of a
  module.

## [2.0.0-rc91] - 2026-12-10

### Added

- `asnkitcc schema`: the single values of a restricted character string
  type are in the schemas, though no runtime checks them (X.691
  10.3.17). `format UTF8String ("example.doc")` is `{"type": "string",
  "const": "example.doc"}` in the JSON Schema and `kind UTF8String ("a"
  | "b")` is `{"type": "string", "enum": ["a", "b"]}`, with the size and
  the alphabet beside them, and the XML Schema has an `xs:enumeration`
  of each. They are worked out through unions, intersections, `EXCEPT`,
  the constraints applied after others, contained subtypes and value
  references, each held to the `SIZE` and the `FROM` it is under, and
  in a `WITH COMPONENT(S)` to the type of the component; what
  the compiler does not read, as a `PATTERN`, is taken to permit any
  value, so the schemas never refuse a value the type permits. A
  constraint that is extensible, as `("a" | "b", ...)`, leaves the
  string unconstrained. A document that was valid, as one with
  `"format": "other.doc"`, is now refused, as it is not a value of its
  type. A `CHARACTER STRING`, the time types, `BOOLEAN`, `ENUMERATED`
  and `OCTET STRING` are as they were: their single values are not
  written, and are told.
- `.asni` 2.2: `single_values`, a field after `constraints` of every
  type and after `containing` of `ComponentConstraint` and
  `ElementConstraint`, a list of the text strings and an
  `ExtensionMarker` if it is extensible, as `docs/file_formats.md`
  tells. A file is written with the lowest minor version that has all
  it holds, so with 2.2 if it has single values. A reader of 2.0 or 2.1
  ignores them, which it may, as no codec uses
  them; the runtimes for Rust, Python and the JVM read them, and reject
  an empty list, which permits no value. The `.asnst` file is still
  1.2.
- The compiler refuses a string type of which no single value is of
  its size or of its alphabet, as `UTF8String ("abc") (SIZE (1))`, as it
  does `INTEGER (5..1)`: it permits no value.
- `asnkitcc schema` warns of what the XML Schema and the DTD do not
  tell, with where in the types it is: the `SIZE`, the permitted
  alphabet and the single values of a string that may have control
  characters, which XER writes as elements (X.680 12.15.5), of which
  the XML Schema then has no text, and, once, that a DTD has no
  constraint of the values of the types, as it tells no text. The `SIZE`
  and the alphabet were left out in silence. `asnkitcc::schema::Schema` has them in `warnings`, and the
  result of `schema()` of `@boxtheta/asnkit-compiler` in `warnings`.
- `asnkitcc schema`: the values of a `REAL`, which no runtime checks,
  are in the JSON Schema. `REAL (0..10)` is `{"type": "number",
  "minimum": 0, "maximum": 10}`, an end left out (X.680 51.4.3) is an
  `exclusiveMinimum` or `exclusiveMaximum`, and a union an `anyOf` of
  each range, never a range that has them all. The strings `"-0"`,
  `"INF"`, `"-INF"` and `"NaN"` of the special values are there if the
  values have them, in the order of X.680 51.4.2 NOTE: minus zero is
  less than plus zero, so `REAL (0..10)` leaves it out, and
  `NOT-A-NUMBER` is the greatest, so `MAX` is `NOT-A-NUMBER` (51.4.4)
  and `REAL (0<..MAX)` has `"INF"` and `"NaN"`; the positive numbers
  alone are `REAL (0<..<PLUS-INFINITY)`. `{"r": 99}` and `{"r": "INF"}`
  are no longer valid for `r REAL (0..10)`. A constraint that is
  extensible leaves the `REAL` unconstrained. The JSON Schema never
  refuses a value of the `REAL`, and where it may permit more, it is
  told: a `WITH COMPONENTS` of a `REAL` is all the numbers but the zeros
  (X.680 21.5 NOTE 2); `EXCEPT` with a number other than a zero leaves
  in that number of the other base, which JER writes as it does the one
  written (X.680 21.3, 21.8), so `REAL (0..10 EXCEPT 5)` is `0..10`;
  and what the compiler does not read, as a user-defined constraint, is
  any value, which `EXCEPT` does not leave out. The XML Schema has only
  the elements of the special values the values have, and tells that it
  has not the numbers.
- `.asni` 2.2: `real_values`, a field after `single_values` of every
  type, the values of a `REAL` as the compiler works them out, for the
  schemas: ranges and single values in ascending order of X.680 51.4.2
  NOTE, with `Excluded` ends, `Min` and `Max` for `MINUS-INFINITY` and
  `NOT-A-NUMBER`, an `UnsupportedValue` if they may be more than the
  `REAL` permits and an `ExtensionMarker` if they are extensible, as
  `docs/file_formats.md` tells. A file with them is of 2.2. The
  `restricted_to` of a `REAL` is as it was, the constraint as it is
  written. A file of 2.0 or 2.1 has no `real_values`, and the schemas
  then leave its `REAL` unconstrained, and tell it; a file that is read
  and written again, as by `asnkitrt.syntax`, keeps its version. The
  runtimes for Rust, Python and the JVM read them, and reject an empty
  list.
- `asnkitcc schema`: the JSON Schema has the default of each member
  that has one, as its JER, in `"default"`: `INTEGER DEFAULT 7` is
  `"default": 7`, `SEQUENCE OF Frame DEFAULT {}` is `"default": []`
  and `UTF8String DEFAULT ""` is `"default": ""`. It is an annotation:
  what is valid is as it was, and what the runtimes and `convert`
  encode is too, which still leave out a member of its default. One
  the runtimes do not know, as a value imported from a module that is
  not given, is told. The XML Schema has none, as the `default` of XSD
  is put in an element that is there and empty, where XER leaves the
  member out.
- The compiler tells a `WITH COMPONENTS` of a `REAL` as not enforced,
  where it was left out in silence: no runtime checks it, and OER reads
  it only to choose binary32 or binary64 (X.696 12).

### Changed

- The compiler tells encoding instructions (X.680 31.3, 13.5 and 54),
  as the JER instructions of X.697 and the XER instructions of X.693,
  are not supported, with the encoding reference and where it is: an
  encoding prefix, as `[JER:UNWRAPPED]` before a type, a default
  encoding reference in the header of a module, as `XER INSTRUCTIONS`,
  and an encoding control section, as `ENCODING-CONTROL XER` before
  `END`. Each was an `Invalid ASN.1 syntax` that did not tell why, as
  `Expected UNIVERSAL or APPLICATION or PRIVATE or number or
  identifier` for the prefix, and is a `ParseError` that does, as `The
  encoding prefix '[JER: ...]' gives an encoding instruction of JER,
  and encoding instructions are not supported (X.680 31.3)`. An
  encoding reference that X.680 Annex E does not list is refused the
  same way, and not left out with a warning as X.680 31.3.2 NOTE 2
  recommends. An encoding control section of `TAG` is an error, as
  X.680 54.3 says.
- JER, in the runtimes for Rust, Python and the JVM, and so in those
  for C and WebAssembly and in `asnkitcc convert`: the decoder rejects
  what X.697 does not write of the type, which it took, and of which it
  left out or chose a part. The READMEs of the runtimes told of this
  leniency as a known limit. Each is a
  `DecodeError` (`Error::Decode`, `DecodeException`), with the location
  of what is wrong, as `E.c` or `S.zzz`, where it was decoded:
  - An object of a `CHOICE` with more than one member (X.697 31.3.1).
    `{"c":{"x":1,"y":true}}` of `E ::= SEQUENCE { c C }`, with
    `C ::= CHOICE { x INTEGER, y BOOLEAN }`, was `{"c":{"x":1}}`, and
    is an error at `E.c`.
  - A member of an object of a `SEQUENCE` or a `SET` without an
    extension marker that the type does not have (X.697 27.3.1, 29):
    `{"a":1,"zzz":2}` of `S ::= SEQUENCE { a INTEGER }` was `{"a":1}`,
    and is an error at `S.zzz`, as the JSON Schema of `asnkitcc schema`
    had it with `"additionalProperties": false`. `lenient` has the
    decoder leave out such a member, as BER leaves out what is after
    the members; JER did not look at `lenient`. A member that a type
    with an extension marker does not have is an addition of a later
    version, which a decoder does not take as an error (X.680 6, 7.1),
    and is still left out.
  - A name given more than once in an object, which no object of X.697
    has (27.3.1, 31.3.1, 24.3), lenient or not. The last of a name was
    taken: `{"a":1,"a":2}` was `{"a":2}`.
  - A member of the object of a `BIT STRING` but `value` and `length`
    (X.697 24.3).
  - A value that is not a string of an `ENUMERATED` with an extension
    marker (X.697 22.1), as `5`, which was an item of a later version.
  - `NaN`, `Infinity` and `-Infinity` outside a string, which are not
    JSON (ECMA-404 8), and which were the special values of a `REAL`.
    They are the strings `"NaN"`, `"INF"` and `"-INF"` (X.697 23.2).
    The error says `Expected a JSON value.` in each runtime.
  - A JSON integer of more than 4300 digits, which the runtimes for Rust
    and the JVM refused already, is `A JSON integer with too many
    digits.` in that for Python too, where it was `Malformed data:
    ValueError: ...`.
- JER, in the same runtimes: an `OPTIONAL` or `DEFAULT` member that is
  not there may be given as `null` (X.697 27.3.4), which was an error
  unless the type of the member was `NULL`. `{"p":1,"q":null}` of
  `Base ::= SEQUENCE { p INTEGER, q BOOLEAN OPTIONAL }` is `{"p":1}`, and
  a `DEFAULT` member given as `null` is its default. Of a member of type
  `NULL` or of an open type, `null` is still its value, and
  `{"q":null,"q":true}` is still a name given twice.
- JER and XER, in the same runtimes: an addition group is there or not
  as a whole (X.680 25.13), and a value of an addition has the additions
  before it (X.680 25.15). Of
  `MG ::= SEQUENCE { a INTEGER, ..., [[ b INTEGER, d BOOLEAN OPTIONAL ]],
  e INTEGER OPTIONAL, ..., c INTEGER }`, `{"a":1,"c":3}` and
  `<MG><a>1</a><c>3</c></MG>`, which were refused by the encoders and the
  decoders for the missing `b`, are written and read; `{"a":1,"e":5,"c":3}`
  is still an error, at `MG.b`. A `DEFAULT` addition is its default only
  when an addition after it is there: of
  `D ::= SEQUENCE { a INTEGER, ..., b INTEGER DEFAULT 7, c INTEGER
  OPTIONAL }`, `{"a":1}` was `{"a":1,"b":7}` and is `{"a":1}`, a value
  of the version before the additions, as PER decodes it; `{"a":1,"c":2}`
  is `{"a":1,"b":7,"c":2}`. `asnkitcc schema` has it so: the JSON Schema
  requires such an addition with `dependentRequired` only when it, an
  addition of its group or one after it is there, where it was required
  always, and the XML Schema and the DTD have each addition, with those
  after it, in a sequence that may be left out, as
  `(a, (b, d?, (e?)?)?, c)`. The XML Schema of a `SET` lets such an
  addition be left out, as an `xs:all` has elements only. The schemas of
  types without such an addition are as they were.
- JER, in the same runtimes: a member that is missing is an error at
  that member, as `MG.b`, where it was at the type, and an error of an
  item of a `SEQUENCE OF` or a `SET OF` tells its index in the runtime
  for Python too, as `L[1]`, as it did in the others. The messages of
  the runtime for Python are those of the others: `Expected one
  alternative of the CHOICE, not more.` (was `..., but got 2.`),
  `Expected a name of an alternative of the CHOICE.`, `Expected an
  enumeration value.` and `Expected a JSON string.` for an `ENUMERATED`
  that is not a string, `A member is not found in the object.`, and
  `Expected a date or a time.` and `Invalid DURATION.`, which were
  `Malformed data: ValueError: ...` and an `EncodeError`. The runtime
  for the JVM says `a float of 64 bits here` of a `REAL`, where it said
  `a double here`.
- JER, in the runtimes for Rust and the JVM: the members of a `SEQUENCE`
  with two extension markers are written in the order they are defined
  in, as XER writes them and the runtime for Python wrote them:
  `{"a":1,"b":2,"c":3}` of
  `M ::= SEQUENCE { a INTEGER, ..., b INTEGER OPTIONAL, ..., c INTEGER }`
  was `{"a":1,"c":3,"b":2}`. The order of the members of an object is
  not a part of its value, and the decoders read both.
- JER, `REAL`, in the same runtimes: a number is the value it denotes
  (X.697 23.3), and is never read as another value.
  - A number with a minus sign that is 0, as `-0.0` or `-0e0`, was read
    as minus zero, and written again as `"-0"`, where `-0` was read as
    0. Both are the number 0, and minus zero is only the string `"-0"`
    (X.697 23.1.1, 23.2): each is read as 0, and written again as `0.0`.
  - A number too large for a float of 64 bits, as `1e400`, was read as
    PLUS-INFINITY, or MINUS-INFINITY, and one too close to 0, as
    `1e-400`, as 0 or minus zero. They are a `DecodeError`, which says
    that a `REAL` is a float of 64 bits in the runtime. An integer of
    that size, as 10<sup>400</sup>, was an `EncodeError` of the
    decoder in the runtimes for Rust and the JVM and infinite in that
    for Python, and is a `DecodeError` too.
- JER, `REAL` given to the encoder as an integer, in the same runtimes:
  it is written as that integer if a float of 64 bits holds it, if
  only to the nearest one, as 2<sup>60</sup> + 1, written
  `1152921504606846977` and read as 2<sup>60</sup>. One that no float
  holds, as 10<sup>400</sup>, which the runtimes for Rust and the JVM
  wrote as it is, and which no decoder read, and for which that for
  Python raised an `OverflowError`, is an `EncodeError` in each: `The
  integer is too large for a REAL.` `docs/file_formats.md` tells that a
  `REAL` decoded is a float, so that `40` decoded as a `REAL` is written
  again as `40.0`.
- XER, in the runtimes for Rust, Python and the JVM, and so in those
  for C and WebAssembly and in `asnkitcc convert`: the decoder rejects
  what BASIC-XER (X.693 8) does not have of the type, which it took,
  and of which it left out or chose a part, as JER now does. The
  READMEs told of this leniency as a known limit. Each is a
  `DecodeError` (`Error::Decode`, `DecodeException`), with the location
  of what is wrong, as `E.c` or `S.zzz`:
  - An element of a `CHOICE` with more than one alternative in it
    (X.680 29.11). `<E><c><x>1</x><y><true/></y></c></E>` of
    `E ::= SEQUENCE { c C }`, with `C ::= CHOICE { x INTEGER, y
    BOOLEAN }`, was `{"c":{"x":1}}`, and is an error at `E.c`, lenient
    or not, as is `<E><c></c></E>`.
  - An element of a member that a `SEQUENCE` or a `SET` without an
    extension marker does not have: `<S><a>1</a><zzz>2</zzz></S>` of
    `S ::= SEQUENCE { a INTEGER }` was `{"a":1}`, and is an error at
    `S.zzz`, as the XML Schema of `asnkitcc schema` has it. `lenient`
    has the decoder leave it out; XER did not look at `lenient`. Of a
    type with an extension marker it is an addition of a later version
    (X.693 8.6.2) and still left out, but only where additions are: in
    a `SEQUENCE`, not among the root members before the marker.
  - A member given twice, lenient or not: `<S><a>1</a><a>2</a></S>` was
    `{"a":1}`, and is an error at `S.a`. So is `<E><c>..</c><c>..</c></E>`.
  - The members of a `SEQUENCE` in another order than they are defined
    in (X.680 25.20), which were taken in any order, lenient or not:
    `<O><c>3</c><a>1</a></O>` is an error at `O.a`. A `SET` is still in
    any order (X.680 27.9). A mandatory member that is missing is an
    error at that member, as `O.c`, where it was at the type.
  - The document element not named after the type (X.693 8.3.1), and an
    item of a `SEQUENCE OF` or a `SET OF` in an element not named as the
    items of its type are (X.680 26.3 to 26.10), as `<L><X>2</X></L>`
    of `L ::= SEQUENCE OF INTEGER`. Both were taken whatever their name.
  - An attribute, a namespace (`xmlns` or a prefix), a comment and a
    processing instruction, which BASIC-XER does not have (X.693
    8.1.2), and which were left out. `lenient` has the decoder leave
    them out still. The runtime for Python took an element of a prefix,
    as `<xml:zz/>`, and refused one of a prefix not declared even when
    lenient; it is as the others: `XER has no namespaces.`, and read by
    its local name when lenient.
  - A CDATA section, which BASIC-XER does not have (X.693 8.1.2): `XER
    has no CDATA sections.`, and its text when lenient. Text that reads
    as `<!DOCTYPE`, which the runtime for Python refused anywhere, as in
    `&lt;!DOCTYPE`, is taken.
  - Anything before the document element but the declaration
    `<?xml version="1.0" encoding="UTF-8"?>`, spelled so, and white
    space after it (X.693 8.2.1, 8.2.2): another declaration, as
    `<?xml version="1.0"?>` or one with `standalone`, a byte order mark,
    and white space with no declaration, which were taken. A decoder
    told to be lenient takes them. A declaration of another version of
    XML than 1.0 or of another encoding than UTF-8, which was taken and
    read as UTF-8, is an error even then: `The document is not of XML
    1.0.`, `The document is not in UTF-8.` A document type declaration
    is `A document type declaration is not supported.` in each runtime,
    where those for Rust and the JVM said `Bad XML.`
  - A `REAL` that is not a `realnumber` (X.680 12.9): with a 0 before
    another digit but before a point and a fraction that is not all 0,
    as `00`, `01.5`, `0.0E0` and `-0.0E5`, or a 0 before the first digit
    of its exponent, as `1E05` (X.693 9.2.4). A decoder told to be
    lenient reads them, as earlier versions wrote 0 as `0.0E0`.
  - An item of a `SEQUENCE OF` or a `SET OF` of `NULL` named as the
    items are given, as `<z />` of `SEQUENCE OF z NULL`: it is the empty
    element of the name of its type, `<NULL />`, whatever name the items
    are given (X.680 26.4, 26.9, 26.10, Table 5). A decoder told to be
    lenient reads the other name, as earlier versions wrote it.
  - Text where there are elements, as `<E><c>x<x>1</x></c></E>`, an
    element where there is text, as `<I><x/>1</I>`, a `NULL` with text,
    as `<N><n>x</n></N>`, an `ENUMERATED` with more than one item or an
    item that is not empty (X.693 8.3.7), and an item not of a type
    without an extension marker. The text was left out, and the first
    item taken. An item of a later version of an `ENUMERATED`, and an
    alternative of a later version of a `CHOICE`, with an extension
    marker, decode to nothing (X.693 8.6.3, 8.6.4), also as items of a
    `SEQUENCE OF`, where they were errors.
  - An `INTEGER` with `+`, a 0 before another digit or `-0`, as `+1`,
    `01` and `-0`, which XMLSignedNumber does not have (X.680 19.9,
    12.8).
- XER, `REAL`, in the same runtimes: a number too large for a float of
  64 bits, as `1E400`, was read as PLUS-INFINITY, or MINUS-INFINITY,
  and one too close to 0, as `1E-400`, as 0 or minus zero. They are a
  `DecodeError`, which says that a `REAL` is a float of 64 bits in the
  runtime. `-0` is still minus zero, which `-` before a number is in
  XER (X.680 21.8), unlike in JER.
- XER, in the same runtimes: the encoders write 0 as `0` and minus zero
  as `-0` (X.680 21.6, X.693 9.2.1), where they wrote `0.0E0` and
  `-0.0E0`, which are no `realnumber` (X.680 12.9) and which a decoder
  now reads only when lenient. Every other `REAL` is written as it was.
- XER, in the same runtimes: an item of a `SEQUENCE OF` or a `SET OF`
  that is a `NULL` is written as the empty element of the name of its
  type (X.680 26.4, Table 5), whatever name the items are given:
  `[null]` of `SEQUENCE OF z NULL` was `<nn><z /></nn>` and is
  `<nn><NULL /></nn>`, and so `asnkitcc schema` has it in the XML Schema
  and the DTD. Every other kind of item was written as X.680 26 has it
  already.
- XER, in the same runtimes: white space around the text of an `OBJECT
  IDENTIFIER`, a `DATE`, a `TIME-OF-DAY`, a `DATE-TIME` and a `DURATION`,
  which may be around lexical items (X.680 12.1.4), as `<oid> 1.2 </oid>`,
  was an error, and is taken. That of a `UTCTime` and a
  `GeneralizedTime` is a character of the `xmlcstring`, and still an
  error.
- XER, in the runtime for Python: the messages are those of the other
  runtimes: `Expected a name of an alternative of the CHOICE.`,
  `Expected an enumeration value.`, `Expected an integer.`, `Expected an
  OBJECT IDENTIFIER.`, and `Expected a date or a time.` and `Invalid
  DURATION.`, which were an `asnkitrt.Error` that is not a
  `DecodeError` for a `UTCTime` and a `GeneralizedTime`, `Malformed data:
  ValueError: ...` for a `DATE`, a `TIME-OF-DAY` and a `DATE-TIME`, and an
  `EncodeError` for a `DURATION`. An error of an item tells its index,
  as `L[1]`. A `REAL` given as an `int` that no float holds is an
  `EncodeError`, where it raised an `OverflowError`.
- XER, in the same runtimes, and `asnkitcc schema`: the members of a
  `SEQUENCE` with two extension markers are written in the order they
  are defined in, the additions before the root members after the
  second marker (X.680 25.20), as the decoder now wants them. The
  runtime for Python wrote them so, and those for Rust and the JVM, and
  the XML Schema and the DTD, had the root members first:
  `M ::= SEQUENCE { a INTEGER, ..., b INTEGER, ..., c INTEGER }` was
  `<M><a>1</a><c>3</c><b>2</b></M>` and is `<M><a>1</a><b>2</b><c>3</c></M>`.
  What 2.0.0-rc9 of the runtimes for Rust and the JVM, and so of those
  for C and WebAssembly and `asnkitcc convert`, wrote of such a
  `SEQUENCE` with a member after the second marker and an addition is
  no longer read: `<M><a>1</a><c>3</c><b>2</b></M>` is an error at `M.b`,
  also when lenient, as a member out of order is of the type and is not
  left out. Write it again with this version, or put its members in
  their order.
- **Breaking:** a `REAL` that permits no value, as `REAL (5..1)`,
  `REAL (0..1) (2..3)` or `REAL (-0<..<0)`, is refused, as `INTEGER
  (5..1)` is.
- **Breaking:** the default of a `REAL` is checked against the minus
  zero, the `NOT-A-NUMBER` and the `WITH COMPONENTS` of its type, as its
  numbers were: `REAL (0..10) DEFAULT -0`, `REAL (0..PLUS-INFINITY)
  DEFAULT NOT-A-NUMBER` and `REAL (WITH COMPONENTS { ..., base (2) })
  DEFAULT 0`, which X.680 21.5 NOTE 2 leaves out, are refused: a
  default is a value of its type.
- **Breaking:** `asnkitrt::Constraints`, of the runtime for Rust, has a
  field `real_values`, an `Option<RealValues>` of the `root`, whether it
  is `exact` and whether it is `extensible`, with `RealValue` and
  `RealEnd`; `node::Type` has `real_values`. `ast::Common` of
  `asnkit-compiler` has `real_values`, and the `Type` of
  `asnkitrt.syntax`, of Python, too, `None` by default.
- The warning of a range or a single value of a `REAL` says it is `not
  enforced` and that the schemas have what they can of it, as that of a
  single value of a string; it said it was not read. That of a `WITH
  COMPONENTS` in a `WITH COMPONENTS`, which OER does not look at, does
  not say that it does.
- **Breaking:** `asnkitrt::Constraints`, of the runtime for Rust, has a
  field `single_values`, an `Option<SingleValues>` of the `root` values
  and whether they are `extensible`, inherited through references as the
  others. `node::Type` and `node::Constraint` have `single_values` too.
  A struct expression of them, or a pattern without `..`, no longer
  compiles. The `Type`, `ElementConstraint` and `ComponentConstraint` of
  `asnkitrt.syntax`, of Python, have `single_values`, `None` by default.
- **Breaking:** `asnkitcc::schema::Schema` has a field `warnings`, and
  `ast::Common` and `ast::ElementConstraint` of `asnkit-compiler` have
  `single_values`.
- **Breaking:** a `WITH COMPONENTS` of which each alternative has a
  component in each value with a constraint that permits no value, as
  `SEQUENCE { s IA5String } (WITH COMPONENTS { s ("a" ^ "b") })` or
  `SEQUENCE { n INTEGER } (WITH COMPONENTS { n (1 ^ 2) })`, is refused,
  as the type permits no value; it compiled to a constraint the
  runtimes took for none. A component that may be absent, as one that
  is `OPTIONAL` in a `WITH COMPONENTS { ..., }`, leaves values, and is
  not refused.
- A constraint that no runtime checks, which rc9 told once for each
  assignment, with how many more there were in it, which were not told,
  is told once for each member it is of, with how many more such values
  and `PATTERN`s that member has, so that each member is named: of
  `Document ::= SEQUENCE { format UTF8String ("example.doc"), kind
  UTF8String ("a" | "b") }` both `Document.format` and `Document.kind`
  are told, where only the first was. The rest of `NotRead` is told
  once for each assignment, as before. A single value of a restricted
  character string type, written in quotes or by a reference to one, is
  told as `not enforced` and says that the JSON Schema and the XML
  Schema have it; it was told as not read, and not written. Its kind
  is still `NotRead`, which `--quiet` leaves out.

### Fixed

- The compiler reads a tag written with its encoding reference, as
  `[TAG: APPLICATION 3]` (X.680 31.2.2), as the same tag without it,
  and takes `TAG INSTRUCTIONS` in the header of a module, the default
  encoding reference when none is given (X.680 13.5). Each was an
  `Invalid ASN.1 syntax`.
- `asnkitrt` (Python), XER: a text of a character string with a tab, a
  line feed or a carriage return on its own between control characters,
  or as the whole text, was written as an element `<ctl-- />`, which no
  decoder read: `"\n"` was `<u><ctl-- /></u>` and is `<u>\n</u>`, and
  `"\r"` is `<u>&#13;</u>`, as the other runtimes write them.
- A `REAL` given as an integer of 2<sup>127</sup> or more, in the
  runtimes for Rust and the JVM, and so in those for C and WebAssembly:
  the float of it was not always the nearest one, as the bytes of the
  integer were added up as floats. It is the nearest, of two as near the
  one of an even significand, as Python makes it, of any size, and an
  integer that no float holds is an error. `653925317980096086571593740921824897764`
  was 6.5392531798009605e+38 and is 6.539253179800961e+38. It is so
  when JER reads such a number as a `REAL`, and when an integer is given
  as a `REAL` to the encoders of BER, DER, PER, UPER, OER, XER and GSER
  of the runtime for Rust, and of BER, DER, JER and XER of that for the
  JVM, which wrote the other float.
- Aligned PER: an index of 64 or more of an addition of a `CHOICE` or
  of an `ENUMERATED`, and the number of the additions of a
  `SEQUENCE` or a `SET` that has 65 to 127 of them, were written with
  no padding between their bit 1 and their length, in every runtime
  that has PER: those for Rust, Python, C and WebAssembly. That length
  is octet-aligned (X.691 11.6.2, 11.7.1, 11.9.3.4, 11.9.3.6), and the
  bytes of such a value change: `x64`, the addition of the index 64, of
  a `CHOICE`, was `C0 50 00 01 80` and is `C0 01 40 01 80`, and a
  `SEQUENCE` of 70 additions starts `E0 46` where it started `E8 C0`.
  What earlier versions wrote of such a value in aligned PER is no
  longer read as that value: it is a `DecodeError`, or another value.
  UPER, which does not pad, and the code that `asnkit-gen-rust-codec`
  makes, which is of UPER, are as they were.
- PER and UPER: the index of an addition of 64 or more in a length of
  no bytes, which X.691 11.6.2 does not allow, was read as the index 0,
  the first addition. It is a `DecodeError`. In the runtimes for Rust,
  C and WebAssembly, an index of 2^64 or more, or of 2^32 or more where
  a pointer is of 32 bits, as in WebAssembly, was read as the index it
  is modulo that number; it is one of an addition of a later version,
  as any index of no addition known.
- `asnkitrt` (Python), PER and UPER: a value with additions of a
  `SEQUENCE` or a `SET` of more than 127 additions, which no runtime
  writes, is an `EncodeError`, and data that tells of more than 127 a
  `DecodeError`, as in the runtime for Rust. Each was a
  `NotImplementedError`, which code that catches `asnkitrt.Error` did not
  catch. The message of the decoders of both runtimes said more than
  64, and says more than 127.

## [2.0.0-rc9] - 2026-11-29

### Added

- `org.boxtheta:asnkitrt`, the runtime for the JVM, is published to
  GitHub Packages with each release, at
  `https://maven.pkg.github.com/boxtheta/asnkit`. A build that depends
  on it needs a token of GitHub that can `read:packages`, as
  `packages/asnkitrt-jvm/README.md` tells.
- `asnkitrt-c`: `include/asnkitrt.hpp`, the runtime for C++17 and
  later. It is only a header, over `asnkitrt.h` and the same library:
  `asnkit::spec` and `asnkit::value` free what they hold, a value is
  copied deeply and moved cheaply, what an accessor gives is a view
  (`asnkit::value_view`, `std::string_view`, `asnkit::bytes_view`), and
  an error is thrown as an `asnkit::error`, of a class for each status.
  `examples/question.cpp` is `examples/question.c` in C++.
- `asnkitrt-c`: `asnkit_last_error_status()`, the status of the last
  error of the thread, which tells which error a function that returned
  a `NULL` handle had.
- The compiler reads the object fields and object-set fields of
  classes (X.681 9), as `&error ERROR` and `&Errors ERROR OPTIONAL`,
  and keeps `OPTIONAL`, `UNIQUE` and `DEFAULT` of every field in the
  syntax tree. Objects are read by the kinds of the fields of their
  class, in its syntax or with its fields: an object setting is a name
  or an object, an object-set setting an `ObjectSet`, and a type
  setting may be `Module.Type`. `.asnst` is at version 1.2.
- `asnkit-compiler`: `information_objects()`, and the types of the
  module `information`, give the classes, the objects and the object
  sets of a specification resolved: the settings of each object, types
  and objects found through imports, values by reference followed and
  converted by the types of their fields, and each set flattened, the
  sets in it opened and each object once. A default is held once, by
  its class: `setting()` gives the setting an object gives, or the
  default it takes, `settings()` all of them, and `takes_default()`
  tells which. Each object and each set is held once, in `objects` and
  `object_sets`, and named by an `ObjectId` or an `ObjectSetId` where
  it is used, in a setting, a set or a default. What could not be
  resolved is told for each object and set, with a reason and a place;
  an object or a set with one in it that is not resolved tells so in a
  line that names it. They are not yet stable, and may change in a
  minor release until the packages for RPC that use them are stable.
- Warnings of information objects that are wrong, which compiled in
  silence: `UnknownObjectClass`, an object or a set of a class that is
  not defined or imported; `ObjectNotOfSyntax`, an object that does not
  follow the syntax of its class, or gives a field twice;
  `UnknownType`, a type setting that names a type that does not exist;
  `SettingOfWrongKind`, a setting that is not of the kind of its field,
  as `TYPE 5` for a type field, or an object of another class;
  `MissingSetting`, an object with no setting of a field
  that is not `OPTIONAL` and has no `DEFAULT`; and `UnknownObject`, a
  name in an object set or an object setting that names nothing. An
  object that does not follow the syntax of its class is read again,
  to tell it from one with settings of the wrong kind and from one with
  settings the compiler does not read; only a setting in a form the
  compiler knows it does not read is skipped, and anything else that is
  not a setting of its field is an `ObjectNotOfSyntax`. What is valid
  ASN.1 that the compiler only does not read is a `NotRead` (see below):
  `EXCEPT` and `^` in object sets, `TYPE-IDENTIFIER` and `ABSTRACT-SYNTAX`, what
  is imported from a module that is not given, anything parameterized
  or given actual parameters, whose names may be dummy parameters,
  information from objects (X.681 15), `INSTANCE OF`, `EMBEDDED PDV`, a
  selection type and an integer too large for 128 bits. What has one of
  them in it is not resolved, and `information_objects()` tells so. A
  type setting with a tag, as `[1] INTEGER`, a real number for a `REAL`
  field and a string over two lines are read; an object in place with
  a tagged type in an object set and a tagged `DEFAULT` of a type field
  were syntax errors.
- `NotRead`, a warning of what is valid ASN.1 in an information object,
  an object set or a class that the compiler does not read, which is
  not a fault of the specification: it tells what is not read, where,
  in what form, and what is therefore not checked, as the `UNIQUE`
  fields of a set. It is told once for each assignment, with how many
  more there are in it, and once for each module not given that names
  are imported from; what has such an object or set in it is not told
  of again. It is told, too, of a value in a value assignment, a
  `DEFAULT` or a constraint that the compiler can not check against its
  type, as one imported from a module that is not given, which was not
  told. `asnkit_compiler::NOT_READ` is its kind.
- `asnkitcc --quiet`, with `compile`, `generate`, `schema` and
  `convert`, leaves out the warnings of `NotRead`; errors and the other
  warnings are still printed. The library gives all the warnings.
- `LimitReached`, a warning of an object or an object set that meets a
  limit of the compiler, which names the limit and what is therefore not
  checked; the view tells it is not resolved. The limits are five:
  objects in objects are followed, and types compared, 64 levels deep;
  types, values and objects are read nested 64 levels deep; the object
  sets of a specification have 1 048 576 objects in all, with those of
  the sets in them; objects of a set with the same value of a `UNIQUE`
  field are compared for 16 777 216 steps in all, a step for each pair
  of objects, each setting and each type compared and each reference
  to a type followed; and a setting in a form the compiler does not
  read, which it skips, is tried to end at 16 places in an object,
  before each word of the syntax that may come after it. Of the
  warnings of one limit, the first five are told, and then how many
  more there are. Values and types by reference are followed however
  many there are.

- `CHARACTER STRING`, the unrestricted character string type (X.680
  44). The compiler reads a value of it as one of its associated type
  (44.5, 44.7), a `SEQUENCE` of an `identification` `CHOICE` and a
  `string-value`, which has no `data-value-descriptor`, and checks it,
  in a `DEFAULT` too, as such, with the inner subtyping of its
  constraints. It writes that inner subtyping in an `.asni` file, as
  `with_components` of the `BuiltinType`, without the
  `data-value-descriptor`, which is always absent. Its `SIZE` counts
  characters of its character abstract syntax (51.5.4), which the
  compiler does not know: it is not written, and a value of a type
  with one is told as a `NotRead`, and the constraint as a
  `LimitReached`. What makes PER and OER leave out its
  `identification` (X.691 31.1 a, X.696 28.1 a) but a `fixed PRESENT`,
  as `identification (fixed : NULL)` or a single value of its
  `syntaxes`, is an error, a limit of asnkit, which an `.asni` file can
  not tell yet, and of which the parser does not read a value in
  braces; the rest, as `identification (syntax : { 1 2 3 })` or a value
  of `abstract` alone, is the general case, compiles, and is told as a
  `NotRead`.
- The runtime for Rust, and so those for C, C++ and WebAssembly,
  encode and decode a `CHARACTER STRING` with every codec, as a value of
  its associated type, a map of `identification`, a choice, and
  `string-value`, bytes: BER, DER, JER, XER and GSER as that type, with
  the tag 29 (X.690 8.24, X.697 39, X.693 8.3.1); PER, UPER and OER as
  that type with no bit-map, or only the `string-value` if its
  constraints make the `identification` `fixed` (X.691 31, X.696 28).
  Its inner subtyping is checked, but not its `SIZE`, which counts
  characters a runtime can not count. `asnkit-gen-rust` makes a struct
  of it, of its `identification`, an enum, and its `string-value`;
  `asnkit-gen-rust-codec` does not support it yet, and refuses a type
  that holds one, or leaves it out with `unsupported=skip`. `asnkitcc
  schema` writes it as its associated type.
- The runtime for Python encodes and decodes a `CHARACTER STRING` with
  every codec, as that for Rust does, as a `dict` of `identification`, a
  `tuple`, and `string-value`, `bytes`. `asnkit-gen-python` makes a data
  class of it. `tests/vectors` has its vectors.
- The runtime for the JVM encodes and decodes a `CHARACTER STRING` with
  BER, DER, JER and XER, as that for Rust does, as a `Value.Map` of
  `identification`, a `Value.Choice`, and `string-value`, `Value.Bytes`.

### Changed

- A default with a value of an open type in it, `T : v` (X.681 14.6),
  as `hashAlgorithm DEFAULT sha1`, `maskGenAlgorithm DEFAULT mgf1SHA1`
  and `pSourceAlgorithm DEFAULT pSpecifiedEmpty` of RFC 3447 and RFC
  4055 have, was compiled as a default of a value not known, told as a
  `NotRead`. The compiler writes it as the value it is: the value of the
  open type is a `NamedValue` with the type `T`, a field added to
  `NamedValue`, and the value `v` of that type, resolved as any other.
  `.asni` is at version 2.1, which a file is written with only if it has
  such a value, and is at 2.0 otherwise. The runtimes for Rust, Python
  and the JVM make the value of the open type the bytes of the encoding
  of `v` in their codec, as a value of an open type is decoded: in BER
  and DER its encoding (X.690 8.15), in PER and UPER its complete
  encoding, one byte 0 for an empty one (X.691 11.2.1, 11.1), and in OER
  its encoding (X.696 30). So DER `3000` of `RSASSA-PSS-params` decodes
  to its four defaults, as the explicit encoding of each does, and a
  value equal to a default is left out. JER, XER and GSER have no bytes
  for an open type (X.697 41, X.693 8.5), and there such a default is
  still one of a value not known. A type of a value of an open type that
  the compiler does not find, or that is parameterized, leaves the
  default one of a value not known, told as a `NotRead`. The `.asni`
  file of `tests/files/ietf/rfc3447.asn` changes.
- The runtime for Python took a member of the type of a field of a
  class, as `ALGORITHM.&id`, for one of the type of the class field's
  name in a default, and so wrote an `OBJECT IDENTIFIER` in one, as
  `{ algorithm { 1 2 } }`, as a list of its arcs: it is an object
  identifier, as in the other runtimes.

- A default that is an `UnsupportedValue`, which the compiler writes
  for one it can not resolve, as a name imported from a module that is
  not given, was taken by the runtimes for Rust, Python and the JVM as
  no default at all: the member was mandatory, so PER, UPER and OER lost
  its presence bit (X.691 19.2, X.696 16.2), and an encoding that left
  it out, as DER `3000` of `RSASSA-PSS-params` did, was refused, in
  silence but for a `NotRead`. Such a member is now a `DEFAULT` member
  of which the runtimes do not know the value: it keeps its presence bit
  in PER, UPER and OER, every codec takes an encoding that leaves it
  out, a value decoded from one does not have it, as with an absent
  `OPTIONAL` member, and a value given for it is always written, also in
  DER, as it is not known to be the default. The bytes of PER, UPER and
  OER of such a type change, and so do the decodings in every codec.
  The runtime for Python also took a default of a `BIT STRING` or an
  `OCTET STRING` written so for a malformed file, and refused to load
  it. A default of a `NULL` is `NULL` in every runtime, whatever it is
  written as, as it has no other value. The message of the `NotRead`
  says so.

- A single value of a choice in a constraint, as `(syntax : { 1 2 3 })`,
  which the parser does not read, is a `NamedValue` of the name of its
  alternative and an `UnsupportedValue` in an `.asnst` file, where it
  was an `UnsupportedValue` alone: the alternative tells whether a
  constraint of the `identification` of a `CHARACTER STRING` makes PER
  and OER leave it out. No `.asnst` file of the repository's corpus,
  nor of 119 published modules, changes.

- `asnkitrt::types::Kind` has `CharacterString`, the members of the
  associated type of a `CHARACTER STRING`, and `Types::predefined()`
  tells the `identification` its constraints fix.

- A value in braces nested more than 64 levels deep, in a value
  assignment, a `DEFAULT` or a setting, or after the names of
  alternatives of a CHOICE, is an error that says so, as a type or a
  constraint nested so deep was: one of 600 levels compiled, and one of
  20 000 overflowed the stack. A value after the name of an alternative
  is a level deeper than the name, as `a : b : 1` is three, until it
  ends: values of a CHOICE one after another, as the settings of an
  object of a defined syntax, are not in one another. Each value
  assignment is resolved after the values it names, in braces or by
  reference, and so is checked on its own however many values name one
  another; values are followed in one another 256 levels deep at most,
  and what is deeper is told as a `LimitReached`, which no way of value
  assignments meets so. The README of `asnkit-compiler` tells every
  limit of the compiler.
- A real number written in a specification is held as the double of
  IEEE 754 nearest it, ties to even, as an `.asni` file and the runtimes
  hold a REAL: X.680 12.9 puts no bound on its digits, and every one
  compiles, but one beyond 1.7976931348623157e308, as `1e309` or
  `1.0e400`, which were syntax errors, and one not zero so near zero that
  its double is zero, as `1.5e-400`, which became 0 in silence: each is a
  `ParseError` that names this limit. A number that asks for a precision
  a double does not have is told as a `LimitReached`, with the double it
  is held as and its place: one of more than 17 significant digits, as
  `3.14159265358979323846`, or a whole number written without an
  exponent, as `9007199254740993.0` or a value `9007199254740993` of a
  REAL, that is not its double. Each is told once, the first five, and
  then how many more. `0.1`, `0.10000000000000001`, `4.9E-324` and a
  number that is exactly its double however many digits it has are not
  told. `1e22`, `1e-7`, `5e-324` and `0e0`, syntax errors before, are
  read.
- `COMPONENTS OF` copies at most 1 342 177 280 bytes of members in all
  the types of a specification, however it comes to them, at the top of
  a type, in the types of its members or in a type given actual
  parameters: more is an error that names the limit, as each of twenty
  types that take in two of the one before them in their members take in
  a million, more than there is memory for. What is copied is counted
  as the blocks of the heap it takes, with what the compiler makes of a
  member, an item of a list of names and a component of `WITH
  COMPONENTS` once copied, so that the limit is met at 1.3 GB at most,
  and what is under it takes up to 1.5 GB, whatever the members are.
  `COMPONENTS OF` of a type given actual parameters is taken in 64 levels
  deep at most, and deeper is an error that names it.
- A value given for a dummy value is written in each default it is in:
  in all the types given actual parameters, 2 097 152 parts of values at
  most, an integer or a value in braces with what is in it each a part,
  are so written, and more is an error that names the limit, met as they
  are written. A type of 6000 members `DEFAULT d` given 6000 integers
  for `d` ran out of memory and aborted.
- `asnkit-compiler` works on a thread of its own, with 64 MiB of stack,
  so that a caller needs no more than a thread of 2 MiB has, but in
  WebAssembly. Ways of values or types that each name the next are
  followed however long they are, each once, where values in values
  were followed one in another.
- A compiled specification leaves out object fields and object-set
  fields, which no type can use. `.asni` files are as they were. A
  field whose type is another field, as `&value &Type`, and a value-set
  field, as `&Values INTEGER`, are refused with an error that says so,
  where they were syntax errors.
- An object or an object set that is in itself, directly or through
  others, is a `CompileError`, and so are two objects of one object set
  with the same value of a `UNIQUE` field (X.681 9.19), when the values
  are surely the same, with the names in them looked up in the modules
  they are written in, and the objects surely different. Two objects
  that are surely the same are one object of the set; what the
  compiler can not tell is not an error, as the same members of a
  `SET` or a `CHOICE` in another order, which are the same type where
  tags are not automatic. Every specification of the
  tests and the examples that compiled still does.
- `EXCEPT`, `ALL EXCEPT`, `^` and `INTERSECTION` in an object set are
  read, where `EXCEPT` was a syntax error and `^` and `INTERSECTION`
  were read as a union. The syntax tree has such a member as an
  `UnsupportedValue`, and `information_objects()` tells that the set is
  not resolved. So are a member that is objects of objects, as
  `o.&Errors`, and one given actual parameters, as `Set{o}`, which
  were syntax errors.
- `.asnst`: a value setting of an object, and the value `DEFAULT` of a
  field of a class, are read with the type of the field, as a value of
  that type is in a value assignment, once the class is known: `TRUE`
  of a `BOOLEAN` is `true` where it was the text `"TRUE"`, an `OBJECT
  IDENTIFIER` is a list of its components where it was an
  `UnsupportedValue`, a `SEQUENCE` is a `SequenceValue`. A plugin that
  reads settings must take a setting as it takes a value of a value
  assignment. A setting the parser does not read, in an object that
  otherwise follows the syntax of its class, is an `UnsupportedValue`.
  None of the `.asnst` files of the tests and the examples changes.
- A real number is never made an integer: `1.5` for an `INTEGER`, in a
  setting, a value assignment, a `DEFAULT` or a constraint, stays 1.5
  in the syntax tree, where the fraction was dropped, and is refused as
  a value that is not of its type (see below). As the bound of a
  constraint, as `INTEGER (1.5)`, `SIZE (1.5)` or `(0..x)` where
  `x INTEGER ::= 1.5`, it is an error that says so, where it was taken
  for 1; `REAL (1.5)` is compiled as 1.5. No specification of the tests
  and the examples has one.
- A value that is not of its type is an error, wherever it is written,
  where it compiled: it was truncated, passed through to the `.asni`
  file as it was, or dropped. The value, the type it is not of and its
  place are told, as `The default of 'S.a' in module 'M' is 1.5, which
  is not a value of INTEGER, at line 2, column 18.` What no longer
  compiles:
  - A `DEFAULT` of a member that is not a value of its type, through
    any references, tags and constraints: `INTEGER DEFAULT TRUE`,
    `INTEGER DEFAULT 1.5`, `INTEGER DEFAULT 2.0`, `INTEGER DEFAULT
    1.5e3`, `INTEGER DEFAULT -0.0`, `BOOLEAN DEFAULT 1`, a text for a
    `BOOLEAN`, a `REAL` or an `OCTET STRING`, a number for a `BIT
    STRING`, an `ENUMERATED`, a `NULL`, an `OBJECT IDENTIFIER`, a string
    type, a time type, a `SEQUENCE` or a `SEQUENCE OF`, `TRUE` for a
    `REAL` or a string, an item that is not one of an `ENUMERATED`, a
    named bit that is not one of a `BIT STRING`, a character that is not
    one of a `NumericString`, a `PrintableString`, an `IA5String`, a
    `VisibleString` or a `BMPString`, a member, an alternative or an
    element of a value in braces that is not of its type, a member that
    is not one of a `SEQUENCE`, a member that is needed and not given,
    and a `REAL` in braces whose components are not integers or whose
    base is neither 2 nor 10.
  - A value assignment that is not of its type, as `x INTEGER ::= 1.5`
    or `x BOOLEAN ::= 1`, as above, and a value defined by itself, as
    `x INTEGER ::= y` and `y INTEGER ::= x`.
  - A value by reference, anywhere, that is not of the type it is
    written for, judged by the type of the value it names: `DEFAULT r`
    of an `INTEGER` where `r BOOLEAN ::= TRUE` or `r REAL ::= 2`, and a
    name that names no value.
  - A value outside a constraint that is told in full, of a single
    value, a range or a `SIZE` of a root that is not extensible, on the
    type or a type it refers to, as `INTEGER (0..7) DEFAULT 9` or
    `IA5String (SIZE (1..2)) DEFAULT "abc"`. `INTEGER (0..7, ...)
    DEFAULT 9` compiles, as does a value outside a constraint the
    compiler does not tell in full.
  - The number of a named number, a named bit or an item of an
    enumeration given by reference to a value that is not an
    `INTEGER`, as `INTEGER { a(x) }` where `x INTEGER ::= 1.5` or
    `x REAL ::= 2`, or that names no value, and a named bit of a
    negative number (X.680 19.4, 20.2, 22.3).
  - Two named numbers or named bits with the same number, as
    `INTEGER { a(1), b(1) }` or `BIT STRING { a(1), b(1) }`, two items of
    an enumeration with the same number given by reference, and two
    named numbers, named bits or items with the same name (X.680 19.5,
    19.6, 20.2, 22.4, 22.5). The error tells the place of the first and
    of the second, and an error of the number of one tells its place,
    where the place of the type was told.
  - The number of a named number or of an item of an enumeration that
    is zero written with a minus, as `-0`, which a number is not
    (X.680 19.2) and which was taken for 0. It is a `ParseError`. `-00`
    is one too, as below.
  - A constraint of a form its type can not have, by Tables 11 and 12
    of X.680 51.1, which was dropped: a single value that is not of the
    type (51.2.1), as `IA5String (5)`, `BOOLEAN (1)` or `REAL (TRUE)`; a
    range of a type other than an `INTEGER`, a `REAL` or a time type
    (51.4.2), as `IA5String ("a".."z")` or `UTCTime ("0"..."1")`, where
    `DATE ("2000-01-01".."2020-12-31")` is a time point range (51.12)
    and compiles; a range in the `FROM` of a string type other than the
    seven of note a) of Table 11, as `TeletexString (FROM ("a".."z"))`;
    `SIZE` of a type that is not a bit string, an octet string, a
    character string, a `SEQUENCE OF` or a `SET OF` (51.5.2), as
    `BOOLEAN (SIZE (1))`, `INTEGER (1..5 ^ SIZE (4))`, `DATE (SIZE
    (10))`, `UTCTime (SIZE (11))` or `EXTERNAL (SIZE (1))`; `FROM` of a
    type that is not a restricted character string (51.7.2), or
    `ObjectDescriptor`; `PATTERN` of one (51.9); `WITH COMPONENT` of a
    type other than a `SEQUENCE OF` or a `SET OF`, and `WITH COMPONENTS`
    of one that has no components (51.8.4, 51.8.5); a contained subtype
    of `EXTERNAL`, `EMBEDDED PDV` or `CHARACTER STRING`; and a value in
    `FROM` that is not of the string type, as `IA5String (FROM
    (1..5))`.
  - A range in the `FROM` of an `ObjectDescriptor`, as
    `ObjectDescriptor (FROM ("a".."z"))`, which Table 11 refuses it as
    it refuses one of a `TeletexString`; a bound of a range of a time
    type or of a `REAL` that is not a value of it, as `DATE (1..2)` or
    `REAL (0..TRUE)`; and a constraint of an open type, the type of a
    type field of a class, directly or by reference, that is not a type
    alone (X.680 51.6, Table 11), as `C.&T (1..2)` or `C.&T (INCLUDES
    B)`. Each compiled. A constraint of the type of a field of values,
    as `C.&id (1..2)`, is not held to the row of Table 11 of object
    class field types, of which it is not clear whether it is meant.
  - A value of a `SEQUENCE` or a `SET` with a member of an extension
    addition group and not another of it that is neither `OPTIONAL` nor
    `DEFAULT` (X.680 25.13, 27.4), as `{ x 1, p 2 }` where the group is
    `[[ p INTEGER, q INTEGER ]]`, and a value of a `SEQUENCE` with an
    extension addition and not one before it that is neither (25.15),
    as `{ a 1, c 3 }` of `SEQUENCE { a INTEGER, ..., b INTEGER, c
    INTEGER }`. Each compiled.
  - A value outside an `EXCEPT` or an `ALL EXCEPT` of a constraint, or
    outside a contained subtype, as `INTEGER (ALL EXCEPT 5) DEFAULT 5`,
    `INTEGER (0..7 EXCEPT 5) DEFAULT 5` or `INTEGER (A) DEFAULT 9` where
    `A ::= INTEGER (0..5)` (X.680 51.3, 51.10); a value of a type with
    `WITH COMPONENT` or `WITH COMPONENTS` that does not satisfy it, by
    the constraint of an element or a component, or by the presence of a
    component, with that implied by a full specification (51.8.7 to
    51.8.10); a string with a character outside the `FROM` of its type
    (51.7); a value of a `BIT STRING` with named bits with a bit that is
    one beyond its `SIZE`, as `BIT STRING { x(9) } (SIZE (4)) DEFAULT { x
    }` (22.6); a value of `UTCTime`, `GeneralizedTime`, `DATE`,
    `TIME-OF-DAY`, `DATE-TIME` or `DURATION` that is not of its form, as
    `DATE DEFAULT "13-13-13"` (38.4, 46.3, 47.3); a value of an
    `ENUMERATED` used for another one that has other items or numbers
    (C.4.1); a value in braces of a restricted character string type, of
    quadruples, tuples and strings, of a character the type does not
    have or outside its constraints, as `BMPString DEFAULT { 0, 1, 0, 0
    }` (41.8 to 41.14); and a value of a `SEQUENCE OF` or a `SET OF` of a
    named type with an element of another name, or without a name, as
    `SEQUENCE OF x INTEGER DEFAULT { y 1 }`, and one of a type without a
    name with named elements (26.11, 26.12, 28.4, 28.5). Each compiled.
    A value of a type with `PATTERN`, or with inner subtyping in a union
    of constraints, which is not checked against them, is told as a
    `NotRead`, and so is a value of `ANY`, of which the runtimes may not
    take one written so. `tests/valid` had one value of a `SEQUENCE OF x
    INTEGER` without names, which is given them.
  - An actual parameter given for a dummy value that is not a value of
    its governor, or of the type given for it if it is a dummy, as `Q
    {9}` where `Q {INTEGER (0..5):d} ::= ...` (X.683 9.2, 9.3), which
    compiled, and was checked, as a default, only as a value of the type
    of the member it went to.
  - A setting of an information object, or a `DEFAULT` of a field of a
    class, that is not a value of the type of its field, as above, which
    was the warning `ValueNotOfType`: the kind is no more. What is in
    braces is checked as a `DEFAULT` is, where only its form was. A
    value the compiler can not judge, as of a type given actual
    parameters, is not resolved and told as a `NotRead`.
  - A value of a type given actual parameters, checked as the type is
    with them, and told with the place of the instantiation, as
    `P {T} ::= SEQUENCE { a T DEFAULT 5 }` and `X ::= P {BOOLEAN}`, or
    `x Q {7} ::= 99` where `Q {INTEGER:max} ::= INTEGER (0..max)`. Such a
    value was not checked.
  - What the parser does not read, and passes on as an
    `UnsupportedValue`, where what is written tells it is not of its
    type: `INTEGER DEFAULT NULL`, and an `OBJECT IDENTIFIER` with a
    component that is not a number of an arc, as `{ 1 -2 }` or
    `{ 1 2.5 }`, or with none, as `{ }` (X.680 32.3).
  - An `OBJECT IDENTIFIER` with a name in it that names no value of
    the module or its imports and is not a name of an arc of X.660, as
    `{ 1 2 nothing }` or `{ nowhere 2 }`, or that names a value that is
    not an `INTEGER` or an `OBJECT IDENTIFIER` where it may be one, or a
    negative number (X.680 32.3 to 32.7). Such a value was taken for
    one not resolved, and compiled. A name alone is a name that X.660
    lets name an arc alone, beneath the arcs before it (X.680 32.7, X.660
    A.2 to A.5), or a value: `{ iso foo 3 }`, `{ joint-iso-itu-t ds 5 }`,
    `{ standard 5 }`, `{ iso recommendation 5 }` and `{ itu-t data 9 }`
    are refused, and `{ joint-iso-itu-t ds(5) 5 }` and `{ itu-t
    recommendation x 680 }` compile. A name of X.660 is the arc before a
    value of the module of that name (32.8). Where the arcs are known,
    with those of a value that comes first, an `OBJECT IDENTIFIER` has
    two arcs at least (X.680 32.11), the first 0 to 2 and the second,
    under 0 and 1, 0 to 39 (X.660 7.6): `{ 1 }`, `{ iso }`, `{ 3 1 }` and
    `{ 1 40 }` are refused. A text as a component, as `{ 1 2 "three" }`,
    which was told as not read, is refused.
  - A value of an `OBJECT IDENTIFIER` in itself through its first
    component, as `a OBJECT IDENTIFIER ::= { a 1 }`, or `{ b 1 }` where
    `b OBJECT IDENTIFIER ::= { a 1 }`, which is defined by itself as one
    by reference is. Values that each come first in the next are
    followed once, from the last, however many.
  - A value in braces of a restricted character string type, a list of
    strings, quadruples, tuples and values of the type, which was not
    looked into: an element that is none of them, a quadruple with a
    group of 128 or more or a plane, a row or a cell of 256 or more, a
    tuple of a column greater than 7 or a row greater than 15, and a
    tuple of a type other than `IA5String` (X.680 41.8, 41.11 to 41.14).
  - A `REAL` in braces with a component by a name that names no value,
    and a `REAL` outside a range of numbers that is told in full, as
    `REAL (0..1) DEFAULT 5` or `REAL (0<..1) DEFAULT 0`.
  - A bound of a range of an `INTEGER`, or of a `SIZE`, by reference to
    a value that is not an `INTEGER`, as `INTEGER (0..r)` or `SIZE (r)`
    where `r REAL ::= 2`, which was taken for the integer 2.
  - A value of a `SEQUENCE` or a `SET` that gives a member twice, as
    `{ x 1, x 2 }`, which was taken as `{ x 2 }`, and a value of a
    `SEQUENCE` that gives its members in an order other than that of the
    type (X.680 25.20, 27.9). The syntax tree keeps every element of a
    `SEQUENCE OF` in braces given by name, of which it kept the last of
    each name: `tests/files/x680.asn` has two, whose `.asnst` changes.
  - The number of a named bit beyond 2^64 - 1 and that of an item of an
    enumeration outside -2^63 to 2^63 - 1, which the runtimes do not
    hold: the runtime for Rust dropped such a named bit and refused such
    an item. The error names the limit.

  Every specification of the tests and the examples that compiled still
  does, with the same `.asni` file, but for `tests/files/all_types.asn`,
  of which `Integer4` had `SIZE (4)` in a constraint of an `INTEGER`,
  which is now `(1..5)`, and compiles to the same types. The syntax tree has `TRUE` and
  `FALSE` written for an `INTEGER` as the booleans they are, where it
  had the texts `"TRUE"` and `"FALSE"`.
- A number with a zero before its other digits, as `007`, anywhere,
  in a tag, a named number, an object identifier, a value or a
  constraint, and the integer part of a real number with one, as
  `01.5`, are a `ParseError` that says so (X.680 12.8, 12.9), where they
  were taken as `int()` of Python takes them: `[00] INTEGER` was
  `[0] INTEGER`. A fraction and an exponent may have them, as `0.05`,
  `1.5e05` and `1.e+05`. No specification of the tests and the examples
  has one. A zero written as a real number with an integer part `0`,
  as `0.0`, `-0.0`, `0.00e1` or `0e0`, which 12.9 refuses, as its
  leading digit is zero and neither alone nor followed by a fraction
  with a digit that is not zero, is taken, on purpose, as it was: the
  README of `asnkit-compiler` tells this deviation.
- Two members of a `SEQUENCE` or a `SET` with one name, with those of
  `COMPONENTS OF`, of groups and after the extension marker, and two
  alternatives of a `CHOICE` with one name, in a type assignment, a type
  in it or the type of a field of a class, are an error that tells the
  place of the first and of the second (X.680 25.14, 27.4, 29.10), as `SEQUENCE { a INTEGER, a BOOLEAN
  }`, which compiled. No specification of the tests and the examples
  has them.
- `asnkit-compiler`: `Input`, `ast::Value` and `ast::Type` are
  `#[non_exhaustive]`: a match of `Input` or of an `ast::Value` outside
  the crate needs a `_`, and a `Type` is made with `Type::new()`.
  `LIMIT_REACHED` is exported beside `NOT_READ`, and
  `Warning::kind_of()` gives the kind of a warning as a `WarningKind`,
  to match without comparing its text, which `Warning::kind` still is.
  `Warning`, `Error` and `Compiled` are as they were, as the tests, an
  example and the crate for WebAssembly make or take them whole.
- `asnkit-compiler`: the types of `information` are `#[non_exhaustive]`,
  so that a field or a variant may be added in a minor release, and
  code of another crate can not make them with a struct expression or
  match them without a `_`: `Name::new()`, `Place::new()` and
  `Unresolved::new()` make the three that are made outside the
  compiler. An `Unresolved` has a `kind`, an `UnresolvedKind`: `NotRead`,
  valid ASN.1 the compiler does not read; `LimitReached`; `Invalid`, a
  fault of the specification, told as a warning of its own; and
  `Inside`, an object, a set or a default in it that is not resolved.
  `comparison_steps()` is no longer public: the steps of the check of
  `UNIQUE` values are counted by the tests, and a set that meets their
  limit has an `Unresolved` of the kind `LimitReached`.
- `asnkit-compiler`: the syntax tree of the crate (`ast`) changes in
  ways that break code that makes its nodes:
  - `ObjectClassField` has `class_name`, `optional`, `unique` and
    `default`, and `kind()` tells what it is, a `FieldKind`.
  - `ObjectClassField`, `ObjectClassAssignment`, `ObjectAssignment`,
    `ObjectSetAssignment`, `RawValue` and `ValueAssignment` have
    `source`, a `Source`: where the parser found the node, which it
    reads again once all modules are parsed, and, of a value
    assignment, its type as written, which the tree has the name of
    only. It is not part of the tree, and two nodes that differ only in
    it are equal. A node made other
    than by the parser has `Source::default()`.
  - `ObjectClassAssignment`, `ObjectAssignment`, `ObjectSetAssignment`
    and `RawValue` have `parameters`, their dummy parameters, and the
    last three `actual_parameters`, those their class is given.
  - `ObjectField::new()` makes an `ObjectField`, which is as it was.
  - `NamedNumber` has where its name is written, which is not part of
    the tree, and `NamedNumber::new()` makes one, of no place, which a
    struct expression outside the crate no longer can.
  - `MemberItem::ComponentsOf` has the type `COMPONENTS OF` names, with
    the actual parameters it is given, where it had its name only. The
    syntax tree has its name, as it had.
- `.asnst`: `ObjectClassAssignment`, `ObjectAssignment` and
  `ObjectSetAssignment` have `parameters = null` last in their fields,
  the dummy parameters of a parameterized class, object or set, as a
  list of `Parameter` nodes, as a type has them; `ObjectAssignment` and
  `ObjectSetAssignment` have `actual_parameters = null` after it, the
  actual parameters their class is given, as a `ReferencedType` has
  them. `po{C:x} C ::= { ID 1 O x }` was in the tree as if it were
  `po`, its `x` a name. A compiled class never has `parameters`, so
  `.asni` files are as they were. An object set of a class given with
  actual parameters, as `Ps PC{INTEGER} ::= { p }`, is read, where it
  was a syntax error.
- `.asnst`: a type written in an object given in the syntax of its
  class, as `{ ARGUMENT SEQUENCE { name UTF8String } }`, has its members
  with their `location`, as in a type assignment: the object is read
  where it is written, where it was read from a copy of its text.

### Fixed

- `asnkitrt-c`: `asnkit_map_set()` and `asnkit_value_new_choice()` kept
  the pointer to the name they were given, of the member or of the
  alternative, rather than a copy of it. A program that gave a name in
  a buffer it then freed or used again had a value with a name that
  was freed or changed, and reading or encoding it read freed memory.
  Names that are string literals were not affected. It was so from
  2.0.0-rc1 on; the names are now copied.
- Defaults that are valid ASN.1 were written in a form no runtime used,
  or one that the runtimes did not read as the value it is, in silence:
  - A `REAL` in braces, `{ mantissa 3, base 2, exponent -1 }`, was a
    `SequenceValue`, which Rust took for no default, so that PER, UPER
    and OER had no presence bit for it, and Python decoded as a dict. It
    is the double nearest M x B^E (X.680 21.3), 1.5; one beyond what a
    double holds is a `LimitReached`, and one held with fewer digits than
    it is written with is told as one too. So is one by reference, which
    was written as it was.
  - `DEFAULT {}` of a `SEQUENCE` or a `SET` was an empty list, which Rust
    took for no default and Python decoded as `[]`. It is the value of
    which every member is its default (X.680 25.19, 25.12).
  - `REAL DEFAULT -0` was plus zero; it is minus zero (X.680 21.6 NOTE,
    21.8). `NOT-A-NUMBER` was no default in the runtimes for Rust and the
    JVM, and `PLUS-INFINITY`, `MINUS-INFINITY` and `NOT-A-NUMBER` were the
    text of their names in the runtime for Python, and an integer an
    integer: each is the float it is decoded as.
  - A default of a `UTCTime`, a `GeneralizedTime`, a `DATE`, a
    `TIME-OF-DAY` or a `DATE-TIME` was its text in every runtime, where
    such a value is decoded as a date or a time, so that a value equal to
    it was always written and one left out did not decode to what it
    does when it is written. It is the value its text tells.
  - The runtime for Python kept the object identifier of an `EXTERNAL` in
    a default, as `direct-reference { 1 2 }`, as a list of its arcs.
  - `CONTAINING v` as a default of an `OCTET STRING` or a `BIT STRING`
    was the text `CONTAINING`, and a default of an `ANY` was its value,
    as `5`, where the runtimes hold one as the bytes of an encoding. Each
    is a default of a value the runtimes do not know, told as a
    `NotRead`.

- A default of a `SEQUENCE` or a `SET` that leaves out members with
  defaults, as `in In DEFAULT { x 1 }` with `In ::= SEQUENCE { x INTEGER
  DEFAULT 1, y BOOLEAN DEFAULT TRUE }`, was compared with a value as it
  was written, and the runtimes did not agree: Rust wrote `in` in DER for
  `{ x 1 }`, `{ x 1, y TRUE }` and `{}`, which are all the default
  (X.680 25.12, X.690 11.5), Python left out only `{ x 1 }`, and Rust
  decoded `in` left out as `{ x 1 }`, where the encoding of it decodes as
  `{ x 1, y TRUE }`. The compiler writes such a default with the
  defaults of its members filled in, at any depth, and the runtimes for
  Rust, Python and the JVM compare a value with a default as the same
  abstract value: a member left out of one is its default, the order of
  the members and of the items of a `SET OF` does not count, a `BIT
  STRING` of named bits is compared without its trailing zeros at any
  depth, `NOT-A-NUMBER` is the same as itself and `-0` is not `0` (X.680
  21.3). So the three leave out the same values in DER, PER, UPER and
  OER, and decode a member left out to the same complete value. The
  runtime for Python wrote a `BIT STRING` of named bits equal to its
  default in OER, as `{ a, c }` given as `'1010'B`, which it left out
  in DER and Rust left out in both; it leaves it out. A default of a
  type that has a value of the type itself as a default, as `S ::=
  SEQUENCE { a INTEGER DEFAULT 0, s S DEFAULT { a 1 } }`, is not filled
  in again where it is met in itself, and stays of the size it is
  written. The `.asni` file of a specification with such a default
  changes.

- A default of a `BIT STRING` written as a bstring or an hstring was
  compiled to other bits, in silence, which every runtime then used:
  `'1100'B` was `0011`, shifted by its trailing zeros, `'C'H` the two
  bits `11`, `'A'H` the three bits `101` and `'00'H` no bits, against a
  `SIZE (8)`. A default by reference, `DEFAULT v1` with `v1 BIT STRING
  ::= '1100'B`, was made `0011` too. Each is the bits as written, and
  four for each digit of an hstring (X.680 22.16, 22.17); of a type with
  named bits the trailing zeros are no part of the value (22.18, 22.7),
  so that `'1100'B` of one is `11`, where it was `0011`, and `'110'B`
  `11`, where it was `011`. The runtime for Python read a default of a
  specification dictionary, not of an `.asni` file, in the same wrong
  way, and reads it so too. The `.asni` file of a specification with
  such a default changes, as that of `tests/files/all_types.asn` does,
  and so do the encodings and the decodings of such a member in every
  codec.

- A value given for a dummy value was held in six copies at once as the
  type was given its actual parameters and its defaults were written, so
  that one value of 4 194 303 integers, under the limit of what is put in
  defaults then, took 1.8 GB. The avoidable copies are not made, and the
  limit is 2 097 152 parts of values. And a value in braces of values in
  braces given so, as `{ { a 0, b 0 }, ... }`, took 1.2 KB a part, as the
  readable form of the compiled specification, a map for each value in
  braces, was held whole before it was made compact, and the value was
  copied once more for the defaults of the type, so that one of 690 000
  such values, under the limit, ran out of memory and aborted. Values are
  written in the compact form at once, and the value is not copied for
  the defaults: one of 699 000 such values, at the limit, compiles in 856
  MB, 410 bytes a part, and one of 2 097 000 integers in 531 MB, where it
  took 659 MB. The `.asni` file does not change.

- A name in a type given actual parameters was looked up in the module
  of the parameterized type, and not where it is written, in silence:
  a type given for a dummy parameter in another module, passed on by a
  parameterized type to another, as `PT{T} ::= Q{T}` given `A`, as a
  member or what `COMPONENTS OF` takes in, was the `A` of the module of
  `Q` (base the same for a member); and a member given actual
  parameters taken in by `COMPONENTS OF` from another module, as `p
  P{L}`, was the `P` and the `L` of the module that takes it in, or an
  error that it is not found there. Each is looked up where it is
  written: a type given actual parameters with them in its own module,
  and a type given for a dummy parameter in the module it is given in.
  The `.asni` file of such a specification changes.

- The errors of `COMPONENTS OF` a dummy parameter named what it was given
  as if it were the name of a type, as `COMPONENTS OF 'CHOICE'` of a
  type written in place, or `COMPONENTS OF 'W'` where the text says
  `COMPONENTS OF T`, and an error met as a type is given its actual
  parameters, as these and `Type 'P' not found`, told no place. They name
  the dummy as written and what it is given, as `COMPONENTS OF 'T' in
  module 'M' (given a CHOICE)`, and, as other errors, the type assignment
  and its place, `in type 'E', at line 3, column 1`. The messages of
  three golden cases change so.

- Types given actual parameters in one another, each given the one
  before twice, as `P2{T} ::= SEQUENCE { a P1{T}, b P1{T} }`, make copies
  that double with each, and met no limit: 18 such types, and 200 types
  of `COMPONENTS OF` a type of a hundred members each a type of a hundred
  members given actual parameters, ran out of memory and aborted
  (2.0.0-rc8 the same, at 18 and 100). Each type given actual parameters
  is counted, by what it weighs, with what `COMPONENTS OF` copies, and
  more than the limit, 1 342 177 280 bytes, is an error that names it.
  And the compiled specification of one large type assignment, as such a
  type is, was made in the readable form, a map for each node, held whole
  before it was made compact, which took twice what the compact form
  does: every node is written in the compact form at once. 18 such types
  compile in 1006 MB, where 17 took 1131 MB and now take 506 MB, and 19
  meet the limit at 607 MB. The `.asni` file does not change.

- A value given for a dummy value that is put in constraints was copied
  into each constraint it is in, and a value by reference that a
  constraint names was copied into it too, as the constraint was resolved
  and again as its effective constraints were worked out, though no
  runtime uses a single value of a `SEQUENCE OF`: one value of 100 000
  integers in the constraints of 150 members, which 2.0.0-rc8 compiled in
  1845 MB, ran out of memory and aborted, and so did one written in braces
  in 100 members, which 2.0.0-rc8 compiled in 228 MB. A value in braces
  given so is held once, in a value assignment that the constraints name,
  of a name no ASN.1 can write, and the values of a constraint by
  reference are resolved for what is wrong in them and not kept, but
  those of a `REAL`, which keeps them: each compiles in 40 MB, with 1000
  members too. A value given for a dummy that no constraint names is not
  held so, nor copied for the constraints: one of 2 097 000 integers in a
  default takes 544 MB. The `.asni` file does not change.

- A type written as the setting of a type field of an object, or as the
  `DEFAULT` of a type field of a class, was not checked (2.0.0-rc8 the
  same): `&T SEQUENCE { b INTEGER DEFAULT TRUE }`, `&T INTEGER
  (0..TRUE)` and `&T SEQUENCE { a INTEGER, a BOOLEAN }` compiled in
  silence, where the type of a type assignment is an error, and so did a
  name of a type in it that is not defined, as `&T SEQUENCE { b Q }`. It
  is checked as the type of a type assignment is: a value in it that is
  not of its type, a constraint of a value of another type and two
  members of one name are errors, and a name of a type in it that is not
  defined or imported is an `UnknownType`, as that of the setting itself
  is. It is resolved so when every name in it is found and none is given
  actual parameters, which is otherwise told as before.

- A tagged type as an actual parameter, as `P{[2] INTEGER}`, which is a
  type (X.683 9.1, X.680 31.1), was a syntax error (2.0.0-rc8 the same).
  It is read, and its tag is implicit or explicit as the module it is
  written in has it (31.2.7). Given for a dummy parameter that has a tag
  where it is used, written or given by automatic tagging, as `m [1] T`,
  it makes a type of two tags, which asnkit does not read, as it does
  not read `[1] [2] INTEGER`: that is an error that says so, and to give
  the tagged type a type assignment of its own, by which it is read.

- `EXTENSIBILITY IMPLIED` was applied to a module as it was worked on, so
  that the types of a module of it taken in by `COMPONENTS OF` into a
  module that came before it in the files were not made extensible, and
  were in the other order; and it was not applied to an `ENUMERATED`, nor
  to the element of a `SEQUENCE OF` or a `SET OF`, nor to a type given in
  place as an actual parameter or that of a field of a class (2.0.0-rc8
  the same). X.680 13.4: it "is equivalent to the textual insertion of an
  extension marker ("...") in the definition of each type in the module
  for which it is permitted", and an `ENUMERATED` permits one (20.1). The
  markers are put in every module of it before anything is taken in, in
  each of those types. The PER, UPER and OER encodings of such a type
  change, and so does its `.asni` file, as those of
  `tests/files/sketch.asn` (the `CHOICE` of `runs`, in a `SEQUENCE OF`) and of
  `tests/files/zforce.asn` (an `ENUMERATED`) do, with two files of
  `tests/fixtures`.

- A type written in place as an actual parameter, as `P{SEQUENCE { e
  INTEGER }}`, `P{SEQUENCE OF SEQUENCE { e INTEGER }}` or `P{CHOICE { e
  INTEGER, f NULL }}`, in a module of `AUTOMATIC TAGS`, was not tagged
  automatically, and a tag in it was not given the mode of its module
  (2.0.0-rc8 the same). Its lists are tagged as those of the module it is
  written in are: "When the ComponentTypeLists production occurs within
  the definition of a module for which automatic tagging is selected"
  (X.680 25.3), whatever the module of the parameterized type. The BER
  and DER encodings of such a type change, and so does its `.asni` file;
  none of the corpus, nor of 265 sets of published modules, does.

- BER and DER wrote and read the root members of a `SEQUENCE` after the
  second extension marker before the additions, in the runtimes for
  Rust, Python, the JVM, C and WebAssembly and in the codecs that
  `asnkit-gen-rust-codec` writes: of `SEQUENCE { a BOOLEAN, ..., b
  BOOLEAN, ..., c BOOLEAN }`, `c` came before `b`. X.690 8.9.2 has the
  members "in the order of their appearance in the definition", and so
  `b` is before `c`, and a reader of a version that does not know the
  addition skips it up to the root member after it, of which the tag is
  distinct from its own (X.680 25.7), where it took it for a member
  missing. The BER and DER encodings of such a type change, and so do
  the vectors of `F` and `G` of the tests of BER.

- Automatic tagging numbered the members of a `SEQUENCE` or a `SET` in the
  order they are written, so that a root member after the second
  extension marker was numbered after the additions: in `SEQUENCE { a
  INTEGER, ..., b BOOLEAN, ..., c NULL }`, `b` was `[1]` and `c` `[2]`
  (2.0.0-rc8 the same). The root members are numbered first, those after
  the second marker too, and then the additions: "tag value zero for the
  first ComponentType in the RootComponentTypeList, one for the second,
  and so on", and the first addition "one greater than the largest
  ClassNumber in the RootComponentTypeList" (X.680 25.10 c, d), so that
  `c` is `[1]` and `b` `[2]`. The BER and DER encodings of such a type
  change, and so does its `.asni` file, as those of
  `tests/files/x691_a4.asn` (the example of X.691 A.4) and
  `tests/files/x680.asn` (`A-G-1-4-4` of X.680 G.1.4.4) do, four files of
  `tests/fixtures`, and the vectors of `F` and `G` of the tests of BER.

- A type given actual parameters in the type of a member taken in by
  `COMPONENTS OF` from another module, deeper than the type of the member
  itself, as `l SEQUENCE OF P{BOOLEAN}` or `m SEQUENCE { n P{INTEGER} }`,
  was looked up in the module that takes the member in: it was the `P` of
  that module, in silence, or an error that there is none (2.0.0-rc8 the
  same). And a value in the constraints of a type given as an actual
  parameter, as `v` of `P{INTEGER (0..v)}` or `P{SEQUENCE { a INTEGER
  (0..v) }}`, was the `v` of the module of `P`, or an error that there is
  none there. Each name is looked up in the module it is written in, at
  every depth (X.680 25.5, 13). The `.asni` file of such a specification
  changes; none of the corpus, nor of 265 sets of published modules,
  does.

- `COMPONENTS OF` a dummy parameter given a type written in place, as
  `P{SEQUENCE { a INTEGER }}`, was a false error, `Type 'SEQUENCE' not
  found`, and given a type of another kind, as `P{INTEGER}`, `Type
  'INTEGER' not found`. The first takes in the members of that type, and
  the second is the error of what `COMPONENTS OF` may take in (X.680
  25.5, 27.2). The error of `COMPONENTS OF SEQUENCE { ... }` written in
  place, a limit of asnkit, says plainly that asnkit does not read the
  form and what to write instead.

- The members `COMPONENTS OF` takes in were tagged as the module that
  takes them in tags, and as the module they are written in had tagged
  them already or not, so that the encoding of such a type changed with
  the order of the files given: a member `a [5] BOOLEAN` of a module of
  `IMPLICIT TAGS`, taken into one of `EXPLICIT TAGS`, was tagged
  explicitly; and of a module of `AUTOMATIC TAGS` taking in the members
  of a type of another, those members, given automatic tags in their own
  type if that module came first, were taken for members written with
  tags, so that the list was given none. And the automatic tags of the
  members of a type of a module of `AUTOMATIC TAGS` were lost where a
  list that is not tagged automatically took them in, in a module of
  `EXPLICIT` or `IMPLICIT TAGS`, or in one of `AUTOMATIC TAGS` with a tag
  written in the list, as `W ::= SEQUENCE { x [5] NULL, COMPONENTS OF T
  }`: the members were untagged, in one order of the files or in both,
  so that `T ::= SEQUENCE { a INTEGER OPTIONAL, b INTEGER }` taken in so
  had two members of one tag, and an encoding that left out `a` did not
  decode. A member taken in has the tags it has in the type it is taken
  from, those automatic tagging gave it there too, as "Once 25.8 is
  satisfied, the tags of the components are completely determined"
  (X.680 25.10 NOTE 2) and they "need not be the same" only "if W has
  been defined in an automatic tagging environment", W being the type
  that takes them in (25.10 NOTE 3); its tag is explicit or implicit as
  the module it is written in has it (31.2.7); only a tag written in the
  list keeps automatic tagging from it (25.3, 25.4 NOTE), which replaces
  the tags of what is taken in (25.8); and a tag automatic tagging gives
  is implicit but of a choice type, an open type or a dummy type (25.10
  NOTE 1), whatever the order of the files. And so `COMPONENTS OF` a
  dummy parameter in a module of `AUTOMATIC TAGS`, which was an error in
  every case, compiles, and is tagged as if what it takes in were
  written out. The BER and DER encodings of such a type change, and so
  does its `.asni` file; none of the repository's corpus, nor of 265
  sets of published modules, changes.

- `COMPONENTS OF` took in what X.680 does not let it: an `INTEGER`, a
  `CHOICE` or a `SET` into a `SEQUENCE`, a `SEQUENCE` into a `SET`, also
  as the type given for a dummy parameter, in silence. It takes in a
  sequence type into a `SEQUENCE` (25.5) and a set type into a `SET`
  (27.2), and anything else is an error that says what it takes in. And
  the members of its root written after a second extension marker, as
  `c` of `SEQUENCE { a NULL, ..., b NULL, ..., c NULL }`, were not taken
  in: the root is all of them ("Only the RootComponentTypeList of the
  Type ... is included", 25.5), and they are.

- The limit of what `COMPONENTS OF` takes in counted again from zero for
  each type given actual parameters, so that `COMPONENTS OF` a dummy
  parameter in the type of a member, as `P{T} ::= SEQUENCE { m SEQUENCE {
  COMPONENTS OF T }, x NULL }` given to 1500 types each of the one
  before, ran out of memory; and at the top of a type it counted the
  members in the types of what it took in, once for each type that took
  them in, so that 700 types each of `COMPONENTS OF W` and a member, of a
  `W` of a hundred members each of a type of two, which 2.0.0-rc8
  compiled, were refused. What is copied is now counted in all the
  specification, whatever way it is taken in by, as is what is taken in
  of each type, which is held once; and once a name is met twice in the
  members of a type, which is an error, nothing more is taken in there,
  so that types that each take in two of the one before them are refused
  at once. It was counted in parts of members, a member, each constraint
  of its type and its default, each priced at 1.5 KB, what the costliest
  takes, up to 1 048 576 of them, so that 3500 types of `COMPONENTS OF` a
  type of a hundred members `INTEGER (0..255) DEFAULT 0`, which 2.0.0-rc8
  compiled in 1725 MB, and 1000 of a type of a hundred members of ten
  constraints each, were refused; and a default given a value for a dummy
  value was one part whatever its size, so that 200 types of `COMPONENTS
  OF W`, of `W ::= P{{0, 1, ..., 99999}}` and `P{L:v} ::= SEQUENCE { a L
  DEFAULT v }`, aborted out of memory. It is counted in the bytes of the
  heap each copy takes, defaults with all that is in them, and what the
  compiler makes of each member once copied, which comes within a tenth
  (0.89 to 1.11 MiB for each million bytes) of the memory a specification of members of every kind measured takes
  of them (see the README of `asnkit-compiler`). Every specification of
  `COMPONENTS OF` of the review of this, and of every shape measured,
  that 2.0.0-rc8 compiled in 2 GiB compiles, the most of it 4100 types of
  `COMPONENTS OF` a type of a hundred members of ten constraints, in 1.1
  GB, of which 2.0.0-rc8 took 2024 MB; and the 200 types of the default
  above, which 2.0.0-rc8 compiled only as it did not put the value in the
  default, compile in 1.27 GB, and 2000 of them meet the limit. More is
  an error that names the limit.

- The compiler held each type twice as the constraints of all the types
  were worked out, all the copies at once, and, of a specification with
  a type given actual parameters, all its modules twice from the time
  those types were what they are with them to the end, for the check of
  the values in them. Members taken in by `COMPONENTS OF`, which may be
  most of what a specification holds, took so twice the memory, or four
  times: 3000 types of `COMPONENTS OF` a type of a hundred members of ten
  constraints each took 1454 MB, and 200 types of it with one type given
  actual parameters 2930 bytes a member. Each type is written in its
  place once its constraints are worked out, of the constraints as they
  are written, which that does not change, and the values of the types
  given actual parameters are checked in the modules themselves, before
  they are resolved, and told after the errors of the resolver as
  before: 900 MB at most and 1386 bytes a member. No `.asni` file, warning or
  error of the corpus, of `tests/valid` or of 265 sets of published
  modules changes.

- The compiler held more than at 2.0.0-rc8 at its most, a fourth more of a
  wide specification, so that one of 3400 types of a hundred members no
  longer compiled in 2 GiB: the copy of the syntax tree that the checks
  of values and of objects read, and what those checks kept, were still
  held while the compiled specification was written, and that was held in
  three forms at once, the tree of its nodes, a copy of its types, and its
  compact form. The copy and the checks are let go of before, and each
  type assignment is written in the compact form and let go of in turn:
  2000 such types take 916 MB at most, where they took 1295 MB at
  2.0.0-rc8 and 1613 MB before, and 3400 compile in 1590 MB.

- A real number of very many digits took the compiler a time that grew
  as the square of its length, 15 seconds for four million digits: its
  digits were multiplied out to tell whether it is exactly its double. One
  of more significant digits than any double has, 767, is not, which is
  told without arithmetic, and the warning or the error tells its first
  and last characters and how many it has, not the whole of it. And the
  exponent is taken exactly, whatever its size: `0.` with a million zeros
  and `1e1000001`, which is 1, was refused as a number whose double is
  zero, as the reader of floats of Rust stops an exponent at 65536. Every
  real number written is now read in a time linear in its length, as the
  double nearest it.

- A value assignment of a named number of its own type, as `v T ::=
  six` with `T ::= INTEGER { six(6) }`, was taken for a reference to the
  value `six` where a module has one, as `six INTEGER ::= 99`, in a
  constraint, `INTEGER (v)` permitting 99, and in a default, `DEFAULT v`
  being 99, in silence. It is the number it names (X.680 19.6), and an
  item of an enumeration is the item (20.4).

- A default that names a value, or has names in it, was written in the
  `.asni` file as it was written, and no runtime could use it, in
  silence: `DEFAULT v`, `DEFAULT { x v }`, `syntax : o` in a `CHARACTER
  STRING`, a default of an `ENUMERATED`, a `SEQUENCE` or an `OBJECT
  IDENTIFIER` by reference, decoded as the text of the name, and an
  object identifier with names, as `{ iso standard 8571 }`, as a list of
  names, which the runtime for Rust refused a member left out for. The
  compiler writes each default as the value it is, in the form the same
  value written in place has: references followed to their end, through
  imports and at every depth in braces, an object identifier as the
  numbers of its arcs, with the names X.660 gives arcs, the numbers of
  `name(number)` and the arcs of a value of an OBJECT IDENTIFIER first
  (X.680 32.3, 32.7, 32.8), named bits and named numbers as what they
  name, and a character string in braces as its text (X.680 41.8). One
  it can not resolve, as a name imported from a module that is not
  given, a value of an open type or a form the parser does not read, as
  `{ oid x(arc) }`, which was left out in silence, is written as a
  default of a value the runtimes do not know (see Changed) and told as
  a `NotRead`. The `.asni`
  file of a specification with such a default changes, and so do the
  encodings and decodings of such a member in every codec and runtime:
  it is left out where it is equal to its default, and decoded as it
  where it is not there.

- `NULL DEFAULT NULL` had no default in any runtime, which took the
  `Null` of the default for none, and a member left out was a decode
  error, and one given was written: it is the value of the NULL, as the
  table of defaults of `docs/file_formats.md` now says, and the member is
  left out where a default is left out (X.690 11.5, X.691 19.5, X.696
  16.3), and decoded as `NULL` where it is not there.

- The compiler took in silence a constraint that no runtime checks, as
  it is not visible to PER (X.691 10.3.8, 10.3.14, 10.3.17, 10.3.18)
  and is not written in a compiled specification: a single value or a
  range of a type that is not an `INTEGER`, written in place or by
  reference, as `OCTET STRING (v)`, `CHARACTER STRING (v)`,
  `BOOLEAN (TRUE)` or `REAL (0..1)`, and a `PATTERN`; and, in a `WITH
  COMPONENT` or a `WITH COMPONENTS`, a value in braces, which the
  parser does not read, as `syntax ({ 1 2 3 })` in the `identification`
  of a `CHARACTER STRING`. Each is told as a `NotRead`, once for each
  assignment. A single value of an `INTEGER`, by reference too, is
  enforced as before.

- The compiler took the `SIZE` of a `CHARACTER STRING`, as
  `CHARACTER STRING (SIZE (1..10))`, in silence, which no runtime
  enforces: it counts the characters of the character abstract syntax
  of the string (X.680 51.5.4), which asnkit does not know. It is told
  as a `LimitReached`, which `--quiet` does not hide, once for each
  assignment; that of its `string-value`, in octets, is enforced as
  before.

- XER named an element of no name of a `SEQUENCE OF` or a `SET OF` of
  `EXTERNAL` `<EXTERNAL>`, in the runtimes for Rust, Python and the JVM,
  where X.680 Table 4 has `SEQUENCE` for an `ExternalType` (12.36). It
  is `<SEQUENCE>`. (`asnkitcc schema` writes no schema of an `EXTERNAL`,
  of which a member is an open type.)

- The decoders of JER and XER of the runtimes for Rust, Python and the
  JVM took a `data-value-descriptor` in a value of a `CHARACTER STRING`,
  which it never has (X.680 44.5), and left it out, where BER and DER
  refuse it. They refuse it. Their leniency with other members they do
  not know is told in the READMEs of the runtimes.

- The runtime for Rust wrote a member equal to its default in DER, PER,
  UPER and OER where its value, a `SEQUENCE` or a `SET`, had its members
  in another order than the default, as it compared them in order (X.690
  11.5). They are compared whatever their order, at any depth, as in the
  runtimes for Python and the JVM.

- A `CHARACTER STRING` of which the `identification` is fixed, constrained
  again with an extension marker, as `T ::= Fixed (WITH COMPONENTS { ...,
  string-value (SIZE (0..3)) }, ...)`, was written by PER, UPER and OER
  with its `identification`, as if no constraint fixed it, and a value of
  another `identification` passed the constraints checker. The values of
  such a type are of the root of its parent (X.680 50.11, 52.5, I.4.2.3),
  and an extensible inner type constraint is not visible to PER and OER
  (X.691 10.3.20, 10.3.15; X.696 8.2.2 g): the compiler keeps the inner
  type constraint of the parent, and only the `string-value` is written
  (X.691 31.2, X.696 28.2).

- `COMPONENTS OF T`, where `T` is a dummy parameter, as in `P {T} ::=
  SEQUENCE { m SEQUENCE { COMPONENTS OF T, z BOOLEAN } }`, was a false
  error, `Type 'T' not found`, as at base. It takes in the members of the
  type given for `T`, looked up where it is given, once the type is
  given its actual parameters, in a module of `AUTOMATIC TAGS` too.

- `COMPONENTS OF A`, where `A` is a sequence type by reference, as `A ::=
  B`, with a tag or a constraint of its own, which are ignored, or given
  actual parameters, as `A ::= P {INTEGER}`, took in nothing, in silence,
  at the top of a type and in a type in a type. It takes in the members
  of that sequence type (X.680 25.5), and a value of the type that takes
  them in is checked as one of them. `COMPONENTS OF` of a type written in
  place, as `COMPONENTS OF SEQUENCE { e INTEGER }`, which a syntax tree
  can not tell as it names the type, was an extension marker, in
  silence: it is an error that says so, a limit of asnkit.

- A name in a member taken in by `COMPONENTS OF` from another module was
  looked up in the module that takes it in: its default, as `DEFAULT v`,
  a tag by reference, as `[v]`, and a named number its default names,
  where the type and a bound were looked up in its own module, so that
  `a INTEGER DEFAULT v` of a module with `v INTEGER ::= 5` taken in by
  one with `v INTEGER ::= 111` had the default 111, in silence, as at
  base (X.680 25.5). Each is looked up where it is written, and the
  `.asni` file of such a specification changes. A type given as an
  actual parameter of a type of another module taken in, as `COMPONENTS
  OF P {L}`, is looked up where it is given, where `L` was that of the
  module of `P`.

- The runtime for Rust took a default of an `OBJECT IDENTIFIER` in
  braces, as `DEFAULT { 1 2 3 }`, and a default with a `NULL` in it, as
  `DEFAULT fixed : NULL` of a `CHOICE`, as no default, and the member
  had to be there. Each is the value it is. So the bytes of such a
  member change in DER, PER, UPER and OER: one equal to its default,
  which was written as if the member were mandatory, is left out (X.690
  11.5, X.691 19.5, X.696 16.3), PER, UPER and OER write a presence bit
  for it, which they did not, and a member left out is decoded as its
  default, where it was an error.
- The runtime for Python took a default of an `OBJECT IDENTIFIER` in
  braces, as `DEFAULT { 1 2 3 }`, as the list `[1, 2, 3]`, which it
  decoded too, and not as `"1.2.3"`.
- The runtime for the JVM took a default of an `OBJECT IDENTIFIER` in
  braces, and one with a `NULL` in it, as no default, as that for Rust
  did, and its bytes of such a member in DER change as those of the
  runtime for Rust do.

- A REAL of a mantissa, a base and an exponent, as `{ mantissa 1, base
  10, exponent 400 }`, was compared with the bounds of a constraint as a
  double, and one beyond what a double holds was taken for no number:
  `REAL (0..1) DEFAULT { mantissa 1, base 2, exponent 2000 }` compiled.
  It is compared exactly, with the bounds as they are written, and is
  refused where it is outside them.

- A tag number by reference to a value that names another, as `[v1]`
  where `v1 INTEGER ::= v2` and `v2 INTEGER ::= 3`, was refused as `Tag
  number 'v1' in module 'M' is not an integer`, and so was a bound or a
  size by reference through more than 64 values that each name the
  next, as `A value is defined by itself, or is too deep`; a default
  through two such values was compiled as the name of the first. A
  value that names another is followed to its end, each value once in
  all, with the names in each looked up in its own module, where they
  were looked up in the module of the first: named numbers, items of
  an enumeration, bounds and sizes by reference through 8000 values,
  in 800 types, took 53 seconds, and take less than one.

- `COMPONENTS OF` in a type in a type, as `A ::= SEQUENCE { m SEQUENCE {
  COMPONENTS OF B, x INTEGER } }`, was left as it was written in what
  was compiled, where `.asni` files never have it, and neither the
  runtime for Rust nor that for Python loaded the file. It is taken in
  at any depth, in the types of members, of the elements of a `SEQUENCE
  OF` or a `SET OF` and of the fields of classes, and what each type
  takes in is taken in once. What it takes in from another module has
  its names looked up there: in `D ::= SEQUENCE { COMPONENTS OF A }`,
  where `A` of another module has members of its types, or such a
  `COMPONENTS OF B` in a member, they were looked up in the module of
  `D`, which took in another `B`, or was refused, as `Type 'C' not found`
  or with two members of one name that it did not have. A member taken
  in so has the module it is written in where something in it is
  found by name. `COMPONENTS OF` a type given actual parameters, as
  `COMPONENTS OF P {INTEGER}`, takes in the members of the type with
  them, where it took those of `P` with the dummy parameters looked up
  as types of the module; a value of it is checked once it is given
  them. A type that takes `COMPONENTS OF` itself in a type in it, as
  `A ::= SEQUENCE { x SEQUENCE { COMPONENTS OF A } }`, is an error that
  says so, where the compiler ran out of memory. Types that take in one
  another in their members, as `A2 ::= SEQUENCE { x SEQUENCE {
  COMPONENTS OF A1 }, y SEQUENCE { COMPONENTS OF A1 } }`, were checked
  in time that doubled with each of them: what they take in is taken
  in once, and has a limit (see below). No `.asni` file of the tests,
  the examples or the published modules of the review changes.

- A dummy value in a `DEFAULT` of a parameterized type, as
  `R {INTEGER:dflt} ::= SEQUENCE { a INTEGER DEFAULT dflt }`, was not
  given its actual value: `R {5}` was compiled with the name `dflt` as
  the default, which the runtime for Rust refused the file for. It is
  the value given, as a default by reference is: `TRUE` given, which is
  read as a type, is a boolean, and a value by reference the number it
  names. So are the members of an extension addition group, of which
  neither the types nor the defaults were given the actual parameters.
  The `.asni` files of such types change, and no other. A dummy
  parameter of the name of a type or a value of the module, as `v` in
  `P {INTEGER: v} ::= SEQUENCE { a INTEGER DEFAULT v }` with
  `v BOOLEAN ::= TRUE`, was taken for that value in a default, which
  `P {5}` was compiled with as TRUE: it is the parameter. A value in
  braces given for a dummy value, as `{ 1 2 }` in `Q {OBJECT
  IDENTIFIER, { 1 2 }}` where `Q {T, T:d} ::= SEQUENCE { a T DEFAULT d
  }`, is read by its governor, the type given for it if that is a
  dummy (X.683 8.3, 9.2), as a default written so is, and is checked
  as one: it was the text of an object, of which a warning told that
  the compiler did not read it with its class. So one that is not a
  value of its governor is an error: `{ 15, 10, -1 }` given for a dummy
  value of a `REAL`, which compiled, is refused, as a value of a REAL
  in braces names its components (X.680 21.5, 21.6). A value of a
  `CHOICE`, as `a : 1`, which was not read, and a special value of a
  `REAL`, as `PLUS-INFINITY`, which was read as a type, each told as
  information from objects or a name given actual parameters, which
  neither is, are read so too, and what the parser still does not read
  of an actual parameter is told as written in a form the compiler does
  not read as one. A value of a `BIT STRING`
  by its named bits, as `{ x }`, and a binary string for an `OCTET
  STRING`, given so, are what they are written as a default, where they
  were left as written, and the runtime for Rust took them for no
  default. A default that is no value the runtimes read, as an object,
  is never written into an `.asni` file: it is an `UnsupportedValue`,
  which they take for no default, and is told as a `NotRead`. So is
  what is not read only once a type is given its actual parameters,
  which was not told.
- An error found as the tags of a type or its effective constraints
  are worked out, as `The bound 1.5 of a constraint is not an integer`
  or `Tag number 'r' in module 'M' is not an integer`, told no place.
  It tells the type and its place, as `, in type 'T', at line 3,
  column 1`.
- An item of an `ENUMERATED` as a single value of a constraint, as
  `E5 ::= E (a | b)` where `E ::= ENUMERATED { a, b, c }`, was looked up
  as a value of the module, and the specification was refused, as
  `Value 'a' not found in module 'M'`. It is the item, before a value of
  the module of the same name (X.680 20.10, 20.11), and a name that is
  neither is an error that says so. `tests/files/x680.asn`, the examples
  of X.680, is read and checked, which it was not, and compiled.
- Two quotes in a string, as `"with ""quotes"""`, are one quote of it
  (X.680 12.14.1). The string ended at the first of them, and the
  specification was refused.
- A real number with an exponent and no decimal point, as `1e5` or
  `2E-3`, which X.680 12.9 permits, was a syntax error wherever it was
  written. It is read as the real number it is, as `1.0e5` was, and so
  is not a value of an `INTEGER`.
- A single value of a CHOICE in a constraint, as `C (a : 1)`, was a
  syntax error. It is read, and not looked into further.
- The items of an `ENUMERATED` without a number are numbered as X.680
  20.3 and 20.6 say, with the numbers given by reference counted, in
  the syntax tree and in what is compiled: the parser numbered them
  without those, which it did not know, so `ENUMERATED { a(zero), b }`
  with `zero INTEGER ::= 0` had two items of 0, and `b` is now 1. The
  value named is followed through other modules and values that name
  others. An item after the extension marker takes the smallest number
  that no item of the root has and that is greater than those before
  it there, where it was given the next number after the root, and the
  specification was refused if an item of the root had it, as
  `ENUMERATED { a, b(2), ..., c, d }`, of which `d` is 3. The encodings
  of such types change. Two items with the same number, written or by
  reference, are an error, and so is an item after the extension marker
  with a number not greater than one before it there (X.680 20.2, 20.4,
  20.5), as `ENUMERATED { a, ..., c(5), d(3) }`, which compiled. No
  specification of the tests and the examples has an enumeration whose
  numbers change.
- A number of an item, a named number or a named bit given by reference
  to a value that names another, as `b(r)` where `r INTEGER ::= s`, was
  compiled as the name `s`, and the runtimes could not load the file.
  It is the number the way ends at.
- A value of a type behind many references, in an information object,
  had the references followed again for each value read, each compared
  with those before it, in time that grew with the number of values and
  the square of the number of references: 200 fields of a type behind
  8000 references took 34 seconds. Each type on the way is followed
  once, and they take less than a second.
- A string over lines (X.680 12.14), as `"ab` and `cd"` on the next
  line, is read in a value assignment and a `DEFAULT` of a member, as in
  an information object, where it was a syntax error, and without the
  line breaks and the spaces and tabs around them in a value in braces,
  in an object too, where they were kept.
- An object given as an actual parameter of a parameterized type, alone
  or in a set, that the compiler does not read with its class, as one
  with a setting of `INSTANCE OF`, was left as its text, and nothing was
  told. It is a `NotRead`, once for each type assignment.
- Two objects of a set with a `UNIQUE` field of an `OBJECT IDENTIFIER`
  with an arc beyond 2^64 - 1, as an arc of a UUID (X.667) under
  `{ 2 25 }`, were never taken for the same value, and the set compiled
  with two objects of one value. Arcs are compared whole.
- `asnkitcc convert`, and `asnkitcc schema` without `--any-defined-by`,
  compiled ASN.1 files and left out the warnings of the compiler. They
  print them as `compile` does.
- `1.5` and the like, for an `INTEGER` in a value assignment or a
  `DEFAULT`, went into the `.asni` file as it was written, once it was
  no longer truncated, and the runtimes for Python and Rust could not
  load or use the file: `x INTEGER ::= 1.5`, and `x` as the number of
  an item of an `ENUMERATED`, of a named bit or of a named number. It
  is an error, as any value that is not of its type is.
- A setting of an information object by reference to a value of a type
  with named numbers, given by one of them, as `&n vsix` where
  `vsix T ::= six` and `T ::= INTEGER { six(6) }`, was told as no value
  of the type of its field. A value by reference is judged by the type
  of the value it names, and is 6.
- A module with many assignments took time that grew with the square of
  their number to parse, as each name was compared with those before
  it to tell one assigned twice. A module of 100 000 objects is parsed
  and compiled in less than a second, where it took 15.
- The place of something in a long line, as in a class of thousands of
  fields written in one line, is told without counting the characters
  before it in the line, where each place took time that grew with the
  length of the line.

## [2.0.0-rc8] - 2026-11-14

### Added

- Pragmas: comments `--@ key = value`, or `--@ key`, on the lines
  before a module, an assignment, a member or a field of an object
  class, to tell plugins what the ASN.1 has no way to, as what a type
  is to an RPC framework. The syntax tree has them as `pragmas`, a list
  of pairs of a key and a value, and `asnkitrt.syntax` as the field
  `pragmas` of `Module`, `TypeAssignment`, `ValueAssignment`,
  `ObjectAssignment`, `ObjectClassAssignment`, `ObjectClassField`,
  `ObjectSetAssignment` and `Member`. A pragma that is of nothing, a
  key that is not one and a key given twice are parse errors. A
  compiled specification has none, so `.asni` files are as they were.
  See [Pragmas](docs/file_formats.md#pragmas).

- `asnkitcc schema`: the pragma `schema_comment` of a module, as
  `--@ schema_comment = Greeter v1`, is the comment of the schemas of
  its types, a line for each module with one. `schema()` of
  `asnkit-compiler` on npm takes it from the option `specification`,
  the ASN.1 text of the `.asni` file, which the playground gives it.

### Changed

- The comment a schema begins with, the `$comment` of a JSON Schema and
  the first comment of an XML Schema and a DTD, is `schema generated by
  asnkit from foo.asn`, with the names of the ASN.1 files, or `schema
  generated by asnkit` when they are not known. It no longer tells the
  codec and the version of what made it.
- `asnkitcc` as a library: `schema::Request` has `comments`, of
  `schema::comments_of()`, rather than `generator`.
- `.asnst` files are of version 1.1, for `pragmas`. A reader of 1.0
  reads them, and ignores the pragmas.
- DER: a `SEQUENCE` or a `SET` with data after its members is a
  `DecodeError`, in every runtime. Without an extension marker nothing
  follows the members, and with one only the additions of a later
  version do, each all of a tag, a definite length in as few bytes as
  possible and its contents. What followed was left out, whatever it
  was, so that many byte strings were one value, as `30 06 80 01 FF 02
  01 00` and `30 03 80 01 FF` of `SEQUENCE { a BOOLEAN }`. The code
  `asnkit-gen-rust-codec` makes already refused it, but took additions
  with a length that is not one of DER, which it now refuses too.
- BER: the same holds, in every runtime, with the additions each all of
  a tag, a length of any form of BER and its contents. What an explicit
  tag is around is all of the contents of the tag, in BER and in DER.
- `lenient` is looked at by the BER codec too. A lenient decoder of BER
  or of DER leaves out whatever follows the members of a `SEQUENCE` or
  a `SET`, and what an explicit tag is around, as both did before. It
  is `lenient=True` in Python, `lenient` in the options of the other
  runtimes and `--lenient` of `asnkitcc convert`.
- BER and DER: a value that ends after the contents it is in is a
  `DecodeError`, lenient or not: a member after the end of its
  `SEQUENCE`, an element after the end of its `SEQUENCE OF`, or a part
  of a string after the end of the string. `30 02 80 01 FF` was decoded
  as `30 03 80 01 FF`.
- BER and DER: a tag number that is not in as few bytes as possible is
  a `DecodeError`, in every runtime: one below 31 in the long form, as
  `1F 02` for `02`, or with a group of zeros before it, as `9F 80 01`
  (X.690 8.1.2). The runtimes for Rust and for the JVM read them as the
  tag they are the number of, so that `1F 02 01 05` was the INTEGER 5,
  also in DER.
- OER: a tag number that is not in as few bytes as possible (X.696
  8.7.2), a length or an ENUMERATED in the long form of no bytes, an
  INTEGER of no bytes, and a BIT STRING or the presence bits of the
  additions with more than 7 unused bits, or with unused bits and no
  byte, are a `DecodeError`. The runtime for Rust read them, the last as
  a BIT STRING of more bytes than its bits, and the runtime for Python
  failed with another exception on some.
- PER and UPER: an INTEGER with no bounds of no bytes is a
  `DecodeError`, in the runtime for Rust and in the code
  `asnkit-gen-rust-codec` makes, which read it as 0.
- OER, PER and UPER: a `DATE`, a `TIME-OF-DAY` or a `DATE-TIME` that is
  not one is a `DecodeError` in the runtime for Rust, as it is in the
  one for Python and with every other codec: a month 13 or 0, a day the
  month has not, an hour 24, a minute or a second 60, and a year that
  is not 1 to 9999. They were decoded as they were, and a year beyond
  32 bits as another.
- An OBJECT IDENTIFIER given as text with a first arc above 2, or a
  second arc above 39 under the first arcs 0 and 1, is an `EncodeError`,
  and a `DecodeError` of JER and XER, in every runtime. `3.7` was
  encoded as `2.47` is and `1.50` as `2.10`, which they were decoded as.
  The runtime for Rust also took a `+` before an arc.
- XER: an element with a name that is not one of XML, as `<A(/>` or
  `< />`, is a `DecodeError` in the runtime for Rust, which read it.
- `asnkitrt` (Python): `decode()` raises a `DecodeError` for data that
  is not what the codec writes, whatever is wrong with it, and
  `load()`, `load_asni()` and `load_asni_file()` a `CompileError` for a
  file that is not a compiled specification, with a CRC-32 that
  matches. Some were a `ValueError`, a `KeyError`, an `IndexError`, a
  `TypeError`, an `AttributeError`, a `UnicodeDecodeError`, a
  `json.JSONDecodeError` or an `xml.etree.ElementTree.ParseError`, which
  code that catches `asnkitrt.Error` did not catch. The cause is the
  `__cause__` of the error. What a codec does not support is still a
  `NotImplementedError`.
- `asnkitrt` (Python), JER: a value that is not of the kind of JSON of
  its type is a `DecodeError`, as in the runtime for Rust: a number
  that is not an integer, a string or a boolean for an INTEGER, anything
  but an array for a `SEQUENCE OF`, and so on. They were decoded as the
  value of JSON they were, so that an INTEGER could be decoded to a
  `str`. A REAL may be a number with no fraction, as `1`, which was an
  error. Hexadecimal digits are only those, and a BIT STRING has as many
  bytes as its length takes.
- `asnkitrt` (Python), JER and XER: a `SEQUENCE` or a `SET` without a
  member that is not `OPTIONAL` and has no `DEFAULT` is a `DecodeError`.
  It was decoded without the member.
- `asnkitrt` (Python), XER: an INTEGER is digits after a sign or not,
  and not all that `int()` takes, as `1_000`. A document with a document
  type declaration is a `DecodeError`, as in the runtime for Rust.
- `asnkitrt` (Python), OER and PER: a BIT STRING with more than 7
  unused bits in OER, a tag number of OER that is not in as few bytes
  as possible, and half of a surrogate pair in a `UniversalString` of
  PER are a `DecodeError`. The first was decoded as a BIT STRING of a
  negative number of bits.

### Fixed

- BER: a `SEQUENCE` or a `SET` of indefinite length with an extension
  marker was not decoded if it had additions that are not known, in
  every runtime, and neither was one with no additions at all in Rust
  and on the JVM, or with only its root members where additions are
  known. The end-of-contents octets were read again after they were
  found, and unknown additions were not skipped.
- `asnkitrt` (Python), DER: a `SEQUENCE OF` or a `SET OF` with an
  element of another tag than that of its elements, as the five bytes
  `30 03 02 01 00` of a `SEQUENCE OF BOOLEAN`, was decoded without an
  end, adding to a list until the memory was used up. It is a
  `DecodeError`.
- `asnkitrt` (Python), OER and PER: a `SEQUENCE OF` or a `SET OF` of
  elements of no bits, as `NULL`, and a string of an alphabet of one
  character, were decoded as long as their length said, which a few
  bytes say is thousands of millions. A decoder now has a budget of
  items of 8 for each byte of the data and 1024 more, as the runtime
  for Rust has, and more is a `DecodeError`.
- `asnkitrt` (Python), OER: encoding and decoding took time with the
  square of the size of the data, as all of it was kept as one number:
  seven seconds to decode 320 kB, and half a minute to encode twice
  that. They take time with the size, under a tenth of a second for
  that decoding.
- `asnkitrt` (Python): the first two arcs of an OBJECT IDENTIFIER of
  which the first subidentifier is 120 or more were decoded as other
  arcs, with every codec but JER and XER: `2.47` as `3.7` and `2.999`
  as `26.39`. One with no contents or cut short in a subidentifier is
  a `DecodeError`.
- `asnkitrt` (Python), BER and DER: a BIT STRING with more than 7
  unused bits, or with unused bits and no byte, was decoded as one of a
  negative number of bits, and an element whose tag number was in more
  bytes than it needs was left out of a `SEQUENCE` as an addition.

## [2.0.0-rc7] - 2026-11-08

### Added

- `asnkit-compiler` on npm: `schema(asni, options)`, which makes a JSON
  Schema of JER, or an XML Schema or a DTD of XER, of the types of an
  `.asni` file, as `asnkitcc schema` does, with the options `format`,
  `types` and `skipUnsupported`. It gives the text, how many types it
  is of and those it leaves out, with why, and throws an `Error` named
  `SchemaError` for what it can not tell. The WebAssembly is larger by
  about 90 KB gzipped, as it reads the types with the runtime.
- The playground makes the schema of the selected type, or of every
  type, as each of the three, to read and to download.
- `asnkitcc` has a library, of the schemas, which the compiler as
  WebAssembly shares with the command. It is for the crates of the
  repository, and may change in any release.

### Changed

- `asnkitcc schema`: a type given with `-t` that refers to one that
  `--skip-unsupported` leaves out tells what it refers to, down to the
  type that can not be told, and why, rather than only the first.

### Fixed

- `asnkitcc schema --format xsd`: an item of a `SEQUENCE OF` or a `SET
  OF` that is a `CHOICE`, a `BOOLEAN` or an `ENUMERATED` of a type with
  a name, which has no element of its own in XER, is the model group of
  that name (`xs:group`) rather than what is in it. A `CHOICE` that is an
  item of itself, as a tree, failed as nested too deeply.

## [2.0.0-rc6] - 2026-11-07

### Added

- `org.boxtheta:asnkitrt`: a runtime for the JVM, in Kotlin, in
  `packages/asnkitrt-jvm`. It loads `.asni` files, encodes and decodes
  with BER, DER, JER and XER, and checks constraints, with the same
  results as the runtime for Rust for all the vectors of those codecs.
  It needs Java 17 or later, reads CBOR and JSON with Jackson, and XML
  with Woodstox. It is not published to Maven Central yet.
- `asnkit-compiler`: warnings, of what is valid ASN.1 but likely to
  cause trouble. The first is `RecursiveType`, of types that refer to
  themselves, whose values nest as deep as the data has them, which the
  decoders limit to 128 levels. `compile_to_asni_with_warnings()` gives
  them, with the `.asni` file and the summary of the modules, as a
  `Compiled`.
- `asnkitcc`: `compile` and `generate` print the warnings on standard
  error, as `warning: ...`, and still write what they make.
- `asnkitcc schema`, which writes a JSON Schema (draft 2020-12) of the
  JER of the types of a specification, with `--format json-schema`, or
  an XML Schema (XSD 1.0) or a DTD of their BASIC-XER, with `--format
  xsd` or `--format dtd`, of all of them or of those given with `-t`.
  What a schema can not tell is an error: an `ANY` or an open type, an
  `ANY DEFINED BY` without the types of `--any-defined-by`, which it then
  takes, in an XML Schema root types of one name in two modules, and, in
  a DTD, elements of one name with other contents. `--skip-unsupported` leaves out such
  types, with a warning. `tests/test_schema.py` holds the schemas to the
  vectors of JER and XER, with `jsonschema` and `lxml`, of the new
  dependency group `schema`.
- `asnkit-compiler` (WebAssembly): `compileWithSummary()` returns the
  warnings too, as `warnings`, each with its `kind` and `message`. The
  playground shows them.
- `asnkit-compiler`: fuzzing, in `packages/asnkit-compiler/fuzz`, of
  specifications that are anything, which are parsed, compiled and
  loaded by the Rust runtime. With `ASNKIT_FUZZ_STRICT=1`, what the
  compiler takes and the runtime refuses fails too. What it found is
  tested in `tests/fuzzed.rs`.

### Changed

- `asnkit-compiler`: a type defined by itself alone, through
  references, as `A ::= B` and `B ::= [0] A`, or through `COMPONENTS
  OF`, is a `CompileError`. The runtimes already refused such a
  specification when loading it.
- `asnkit-compiler`: a type of which every value would hold another,
  as `Never ::= SEQUENCE { next Never }`, is a `CompileError`, as none
  of its values could be encoded or decoded.
- `asnkit-compiler`: constraints that permit no value, as
  `INTEGER (5..1)`, or `(10..20)` on a type that is `(0..5)`, are a
  `CompileError`. They were written as an empty constraint, which the
  runtimes took for no constraint, and so accepted any value, even one
  that the type referred to does not permit. The type of a field of an
  object class, as `&id INTEGER (5..1)`, is one too, as the types that
  use the field take it. A root that permits no value but is
  extensible, as `(5..1, ...)`, is still accepted.
- `asnkit-compiler`: types, constraints and values nested more than 64
  levels deep in one another are a `ParseError`. The parser followed
  them on the stack, which ran out at a few hundred levels and aborted
  the program.
- `asnkit-compiler`: `SET` with no braces, as `P ::= SET`, is a
  `ParseError`, as `SEQUENCE` with none is. It was a reference to a
  type named `SET`, which every runtime refused the file for.
- `asnkit-compiler`: a field of an object class that is not found, as
  `C.&field` where `C` or its `&field` is not defined, is a
  `CompileError`. Every runtime refused the file for it, with every
  codec.
- `asnkit-compiler`: a REAL too large for a double, as `1.0e309`, is a
  `ParseError`, as the runtimes decode REAL to a double.
- `asnkit-compiler`: the number of a tag that is not from 0 to
  2^64 - 1, as `[111111111111111111111]`, or `[n]` where `n` is
  negative, is a `CompileError`. The runtimes for Rust, C and
  WebAssembly read it in 64 bits and refused the file.

### Fixed

- `asnkit-compiler`: a reference defined by itself, with a constraint
  or as the type of a member with a `DEFAULT`, was followed without
  end, and `COMPONENTS OF` itself used up the stack, which aborted the
  program.
- `asnkit-compiler`: a number with zeros before it, as `[00]` or
  `{ 1 04 }`, of a tag, an object identifier, a named number or bit or
  an enumeration, panicked. It is the number, as `007` of a value
  always was.
- `asnkit-compiler`: a named number of `-0` panicked. It is 0.
- `asnkit-compiler`: a REAL too large for a double, as in
  `REAL (0..1.e320)`, panicked.
- `asnkit-compiler`: a module that imports a name from itself, or from
  a module that imports it from the first, where it is not defined,
  used up the stack, which aborted the program. It is a `CompileError`.
- `asnkit-compiler`: a type in a constraint was parsed again for each
  way the constraint could be read, as were those in it, so that
  `E ::= A(A(A(...` took as long as three to the power of its depth:
  more than ten seconds at 12 levels. It is parsed once.
- `asnkit-compiler`: a reference that starts with a keyword and a
  hyphen, as `SEQUENCE-Foo`, `CHOICE-Foo` or `INTEGER-Foo`, was a
  `ParseError` where it was used, as the keyword was read from its
  start. Only `SET-` worked.
- `asnkitrt`: a type with a `size` or a `restricted_to` of no element,
  which an earlier compiler wrote for a constraint that permits no
  value, as `INTEGER (5..1)`, was taken for no constraint, and so any
  value was encoded and decoded. For a reference, it took the place of
  the constraint of the type it refers to, as `K ::= J (10..20)` with
  `J ::= INTEGER (0..5)` encoded 99. The runtimes for Rust, C,
  WebAssembly, Python and the JVM refuse such a file when loading it,
  as the compiler does such a type.
- `asnkitrt`: PER and UPER encoded a value of an extensible constraint
  whose root has no value, as `INTEGER (5..1, ...)` or
  `IA5String (SIZE (3..1, ...))`, as if it was in the root, with the
  extension bit 0, where every value is outside it (X.691 13.1, 16.6,
  17.3, 20.4, 30.4). The bit is 1, so 5 of that INTEGER is `808280` in
  UPER and not `008280`, and data with the bit 0 is rejected when
  decoding, as no value can be in that root. The same for the code
  `asnkit-gen-rust-codec` makes, and in the runtimes for Rust, C,
  WebAssembly and Python.

## [2.0.0-rc5] - 2026-11-02

Release candidates of a new major version make no promise of
compatibility with each other. The `.asni` files of 2.0.0-rc4 are not
read by this release: compile them again.

### Changed

- `.asni` format 2.0: the two bytes of flags at offset 6 are now the
  CRC-32 of the rest of the file (that of zlib, gzip and PNG), in four
  bytes, most significant first, so the header is 10 bytes and the
  metadata begins at offset 10. Every runtime checks it before it
  parses any CBOR, and rejects a file that is corrupt, cut short or
  added to. The magic and the version are not covered. It detects
  corruption, not tampering.
- `asnkit-compiler`: `compile_to_asni` and `compile_to_asni_with_summary`
  take `(input)`, and the options variants `(input, &CompileOptions)`.
- `asnkitrt` (Rust): `Checks` holds only `max_depth`, and has no
  lifetime. `container::HEADER_SIZE` is 10, and `container::crc32()`
  computes the CRC-32. `Error::BadChecksum` is what a corrupt file
  gives, and `container::read_header()` checks the CRC-32 too.
- `asnkitrt` (Python): `syntax.from_asni()` and `syntax.from_asni_file()`
  take only the file, and `load()`, `load_asni()` and `load_asni_file()`
  no longer take `bound_to` or `accept_any_binding`. A corrupt file
  raises `ConvertError`.
- `asnkit-gen-python`: `use_asni()` of a module made with `embed=false`
  takes only the file.
- `examples/corpus` has `plain.asni` and `corrupt.asni`, one bit of it
  flipped, in place of `bound.asni`.
- The specifications of `tests/vectors` have the new header, and so new
  names; the vectors are the same.

### Removed

- Binding of `.asni` files: `asnkitcc compile --bound-to`, the
  `boundTo` option of the WebAssembly compiler, the `boundTo` and
  `acceptAnyBinding` options of the WebAssembly runtime,
  `asnkit_load_options_set_bound_to()` and
  `asnkit_load_options_set_accept_any_binding()` of the C API,
  `container::Binding`, `Metadata::bound_to`, `Error::BadBinding` and
  `Error::UnsupportedFlags` in Rust, and `Metadata.bound_to` in Python.
  The command line and the WebAssembly packages fail on the old options
  instead of ignoring them. A `bound_to` in the metadata of a file is a
  key that is not known, and is ignored.

## [2.0.0-rc4] - 2026-11-02

### Changed

- `.asni` is now format 2.0, with an 8-byte header followed directly by
  metadata and nodes. Binding is flag bit 0; all other bits are rejected.
  Version 1 files must be recompiled from ASN.1 source. `.asnst` remains
  format 1.0.
- `asnkit-compiler`: `compile_to_asni` and its summary variant take
  `(input, bound_to)`; the options variants take an additional
  `&CompileOptions`. `Protection` and `derive_key_id` are removed.
- `asnkitrt` (Rust): `Checks` holds only `bound_to` and `max_depth`.
  Metadata is always at `Asni.header.metadata`; `Asni.metadata` is removed.
  Container parsing reads the input in place instead of copying it.
- `asnkitrt` (Python): load options after `numeric_enums` are keyword-only;
  syntax loading options after the data are keyword-only. Generated
  `use_asni` accepts only `bound_to` and `accept_any_binding` options.

- `asnkitrt`: a loaded specification keeps about a fifth of the heap it
  did, and loading takes about a third at its peak: RFC 5280 keeps
  132.5 KiB where it kept 615.4 KiB, and takes 337.3 KiB at its peak
  where it took 936.9 KiB, as `examples/load_memory.rs` measures.
  `Specification::from_asni` lets go of the file as CBOR before it
  lowers the types, and the types are counted before they are lowered,
  so that their vector is made once. The constraints of
  the types are kept once in `Types`, and a `TypeNode` holds no more of
  them: `Types::constraints(id)` gives the `Constraints` of a type,
  which are its `size`, `range`, `big_range`, `alphabet`, `size_parts`
  and `range_parts`, in place of the `effective_*` fields of its node.
  The fields of the constraints of the type itself, `size`, `range`,
  `big_range`, `alphabet`, `size_parts` and `range_parts`, are no more,
  as nothing but loading looks at them. `TypeNode::inner` is a
  `Box<Inner>`, the `Members` of `Kind::Sequence`, `Kind::Set`,
  `Kind::Choice` and `Kind::External` are a `Box<Members>`, and
  `MemberInfo::default` is a `Box<Value>`. `MemberInfo::size` is no
  more, as the type of the member has it.

### Removed

- Signing, encryption and nonces in `.asni` files, their dependencies,
  Rust features and Python extras. Cryptographic protection moves to the
  firmware update and patching project. Binding remains a label check,
  not authentication.
- Nonce, key and signature options in the CLI and WASM packages. Old
  options fail explicitly instead of being ignored. The C API removes
  the corresponding setters and `ASNKIT_KEY_*` constants; Rust removes
  the corresponding check types and error variants.

### Fixed

- `asnkitrt`: a specification in which fields of object classes hold
  each other, as `&x` holding `C.&y` and `&y` holding `C.&x`, or a field
  that is itself, used up the stack while it was loaded, which aborted
  the program. Types are now lowered at most 128 deep, and loading such
  a specification is an error.

## [2.0.0-rc3] - 2026-10-26

### Added

- `asnkit-gen-rust` and `asnkit-gen-rust-codec`: the named numbers of an
  `INTEGER` are constants, of the struct or the enum it is a member of
  (`OneAsymmetricKey::VERSION_V1`) or in the module of a type of its own
  (`version::V1`), and the same in both plugins (#4).
- `asnkitrt`: `serde_value::BitString` has `bit()`, `set_bit()`,
  `trimmed_len()`, `trim()` and `has_bits_other_than()`, and
  `wire::BitString` has `named()` and `has_bits_other_than()`, with
  `wire::named_bits()`, which makes the bytes of some bits in a
  constant.

### Changed

- `asnkit-gen-rust` and `asnkit-gen-rust-codec`: a `BIT STRING` with
  named bits is a newtype of `BitString` (or of `wire::BitString<'a>`)
  with a constant for each bit, `NAMED`, `get()`, `has_unknown_bits()`
  and a method that reads each bit, where it was a `BitString` that
  knew no names. `asnkit-gen-rust` adds `empty()`, `set()` and a setter
  for each bit, and `asnkit-gen-rust-codec` `bytes()` and
  `from_bytes()`, which make a value without allocating. Code that used
  the `BitString` uses `.0` of the newtype (#4).

## [2.0.0-rc2] - 2026-10-26

### Fixed

- `GeneralizedTime`, in every runtime: a time read from the form DER,
  CER, PER and UPER have is in UTC, with an offset of zero, where it was
  read as a local time, with none. Its `Z` is so kept when it is written
  in GSER, JER or XER, and a time in UTC that is encoded and decoded is
  equal to what it was. A lenient DER reader gives an offset of zero too
  to a time in another form, which it reads as the same time in UTC (#2).
- `asnkitcc`: `-h`, `--help` and `help`, also after a command, write the
  usage to standard output and succeed, where they were an unknown
  command or option. `-V`, `--version` and `version` tell the version
  of `asnkitcc` and those of the plugins found where programs are. The
  usage tells `convert` apart from `compile` and `parse` (#3).

## [2.0.0-rc1] - 2026-10-24

### Added

- Explicit `ANY DEFINED BY` type mappings in the compiler, with repeatable
  `--any-defined-by` TOML files for `asnkitcc compile` and `generate`,
  and `CompileOptions` entry points in the Rust compiler library. The
  existing `.asni` choice nodes carry the mappings to the runtimes;
  fallback types and load-time overrides are not yet supported.

- GSER in the Rust runtime, with the feature `gser`, and so in the
  runtime for WebAssembly, the C API and `asnkitcc convert --to gser`.
  It is encoded only, for debug output, and written as the runtime for
  Python writes it, except that a `"` in a string is written twice and
  a REAL with an exponent is written as `1E20` (RFC 3641).

- `asnkitrt::value::ObjectIdentifier`, the value of an OBJECT
  IDENTIFIER in the Rust runtime: its contents octets of X.690 8.19,
  with `Display` and `FromStr` for its text (`1.2.840.113549`),
  `arcs()` and `as_bytes()`. With serde it is its text.
- `Specification::decode_owned()` and `Value::into_owned()`, which give
  a value that borrows nothing, and `Value::reborrow()`.
- `asnkit-gen-rust-codec`, a plugin that makes Rust code that encodes
  and decodes the types of a specification with BER, DER and UPER
  without loading it, for embedded targets: a
  value is encoded into a buffer that is given, and a value that is
  decoded borrows the data. These operations avoid heap allocation
  except for boxed recursive values; `to_*` convenience methods allocate.
  Select one codec with `--plugin-opt codec=ber|der|uper` (default
  `ber`); only that codec's methods and helpers are generated.
  The earlier output with all three codecs for RFC 5280 used 50.8 KiB
  of flash on a Cortex-M4 and no heap, where the runtime with
  `rfc5280.asni` is 210.7 KiB and keeps 398.5 KiB of heap. It does not
  support REAL, EXTERNAL, DATE, TIME-OF-DAY, DATE-TIME, DURATION or the
  table of an `ANY DEFINED BY` yet.
- `asnkitrt::wire`, what that code is built on: the views `Octets`,
  `BitString`, `Text`, `Oid`, `Integer` and `SequenceOf`, which borrow
  what is decoded, the readers and writers of BER and UPER of
  `wire::ber` and `wire::per`, which do not allocate, and the trait
  `Asn1`. The interpreter of PER and UPER uses the same numbers, sizes
  and strings, and `asnkitrt::per::BitSink` is what both write with.
- `Error::BufferTooSmall` in the Rust runtime, with the size an
  encoding needs, and `time::write_utc_time()` and
  `time::write_generalized_time()`, which write to a `fmt::Write`.
- `ASNKIT_OBJECT_IDENTIFIER` in the C API, with
  `asnkit_value_new_object_identifier()`,
  `asnkit_value_object_identifier()` and
  `asnkit_value_object_identifier_bytes()`.

### Changed

- `Value` of the Rust runtime is `Value<'a>`, and borrows what it can:
  the names of the members of a `Map` and of the alternative of a
  `Choice` are `Cow<'a, str>`, `Value::Text` is a `Cow<'a, str>`, and
  `Value::Bytes` and `Value::Bits` a `Cow<'a, [u8]>`.
  `Specification::decode(&'a self, name, data: &'a [u8])` gives a
  `Value<'a>`, which borrows the names from the specification, and the
  texts, bytes and object identifiers from the data where their
  encoding is the value (a primitive string of BER and DER, all of OER,
  and what is on a byte in PER and UPER). Build a value with
  `("id".into(), …)` and `Value::Text("…".into())`. `from_value` can
  give a type that borrows from the value, as a `&'a str`.
- An OBJECT IDENTIFIER is a `Value::ObjectIdentifier` in the Rust
  runtime, and no longer a `Value::Text`, which encoding it no longer
  takes. JER, XER and GSER reject the text of one that is not valid,
  and every codec an arc of 2^127 or more. `asnkit-gen-rust` gives it
  the type `asnkitrt::value::ObjectIdentifier<'static>`, and an `ANY`
  the type `asnkitrt::value::Value<'static>`. The C API has it as
  `ASNKIT_OBJECT_IDENTIFIER`; the runtime for WebAssembly and the
  runtime for Python still have it as a string.

- An error of the Rust runtime with a value tells where in it it is,
  from the type in, as the runtime for Python does:
  `Certificate.tbsCertificate.extensions[1].critical: Expected data of
  type bool.` `Error::Encode`, `Error::Decode` and `Error::Constraints`
  have a `Location` as their last field, `Error::location()` gives it,
  and `Error::encode()`, `Error::decode()` and `Error::constraints()`
  make one without. So does `Error::Unsupported`, made with
  `Error::unsupported()`, which has a location when it is found in a
  value, as an `ANY` in JER, and none when it is of the codec, as a
  codec that is not compiled in. `Error` is no longer `Copy`. The
  messages of the C API and `asnkitcc convert` start with the location,
  and the errors of the runtime for WebAssembly have it as `path`, as
  `['Certificate', 'tbsCertificate', 'extensions', 1, 'critical']`.
- The Rust runtime, and so the runtime for WebAssembly, the C API and
  `asnkitcc`, is faster, with the same bytes encoded and decoded.
  Compared with 1.2.0, an X.509 certificate of 893 bytes is decoded
  3.1 to 3.7 times as fast in BER, DER, OER, PER and UPER (DER from
  5.5 µs to 1.7 µs), with 42 allocations instead of 155, and encoded
  2.6 to 7.8 times as fast (DER from 12.7 µs to 1.6 µs). A small
  SEQUENCE is decoded 1.5 to 2.5 times as fast. It no longer copies the
  encoding of each value of BER and DER into the one around it, reads
  and writes the bits of PER and UPER a byte at a time and not a bit at
  a time, converts the time of a UTCTime or a GeneralizedTime to UTC
  without counting the years from year 1, borrows the names, texts,
  bytes and object identifiers of a decoded value, and looks a member
  up in the order of the type when encoding.
- PER and UPER in the Rust runtime encode a small SEQUENCE a third
  faster, and an X.509 certificate 8 to 13% faster, as they write the
  bits of an OCTET STRING, a BIT STRING and a string at once, with the
  same bytes.
- GSER writes a REAL given as an integer as the float it is, `8.0E0`
  and not `8E0`, in the runtime for Python too, so that the runtime for
  WebAssembly, where every number is a float, writes the same.

### Removed

- The dictionaries of specifications in the runtime for Python,
  deprecated in 1.2.0: `asnkitrt.runtime.load_dict()` and
  `asnkitrt.syntax.from_dict()`, `to_dict()`, `compiled_from_dict()`
  and `compiled_to_dict()`. Load an `.asni` file or a compiled
  specification with `asnkitrt.load()`, and read the nodes of a syntax
  tree or a compiled specification instead.

## [1.2.0] - 2026-10-18

### Deprecated

- The dictionaries of specifications in the runtime for Python:
  `asnkitrt.runtime.load_dict()` and `asnkitrt.syntax.from_dict()`,
  `to_dict()`, `compiled_from_dict()` and `compiled_to_dict()`. They
  warn with a `DeprecationWarning`, and are removed in 2.0. Load an
  `.asni` file or a compiled specification with `asnkitrt.load()`, and
  read the nodes of a syntax tree or a compiled specification instead.

## [1.1.0] - 2026-10-17

### Added

- `asnkitcc convert`, which decodes a value with one codec and encodes
  it with another, as JER to DER, with an `.asni` file or ASN.1 files
  it compiles first. `asnkitcc` now depends on the runtime `asnkitrt`.
- The compiler for browsers and Node.js, as WebAssembly, in
  `packages/asnkit-compiler-wasm`: it compiles and parses the text of a
  specification, and signs, encrypts, binds and gives a nonce as
  `asnkitcc` does. It is on npm as `asnkit-compiler`.
- The runtime for C, in `packages/asnkitrt-c`: the Rust runtime as a
  shared and a static library, with the header `asnkitrt.h`. It is
  built from source.

### Changed

- `asnkit-compiler` builds for `wasm32-unknown-unknown`, where it has no
  module `plugin`, as WebAssembly runs no programs. `aes-gcm` is used
  without its default features, which the compiler did not use.

- The option `embed` of the plugins `asnkit-gen-python` and
  `asnkit-gen-rust`: with `embed=false`, the module made does not have
  the compiled specification in it, and is given one that is loaded
  from a file, as one that is signed, encrypted, bound or has a nonce.
  The module of Python then has `use_asni()`.

### Fixed

- XER, in every runtime: a BOOLEAN is read only as `<true/>` or
  `<false/>`, and anything else is an error, where it was read as false.
  An OCTET STRING with an odd number of hexadecimal digits is ended by a
  zero (X.680 22.3), so `<A>123</A>` is `12 30`, where it was `01 23`.
  A BIT STRING and an OCTET STRING may have space in them (X.680 12.10,
  12.12), and the runtime for Python no longer takes `0b`, `_` or `+` in
  a BIT STRING. A carriage return in a string is written `&#13;`, as one
  written as it is is read as a line feed.
- The playground no longer tells a byte offset for an error in JER or
  XER, which the runtimes do not give.

## [1.0.1] - 2026-10-15

What the runtimes write and read now follows the standards where it
did not. Values that were encoded otherwise before are listed below.
The WebAssembly runtime 1.0.0 on npm was made after these changes, and
already has them.

### Fixed

- `GeneralizedTime`: a time with a fraction of a second and a second of
  0 is written with its seconds, as a fraction after the minute is one
  of a minute (X.680 46.3). A decoder reads a fraction of a minute or of
  an hour, a time with no minute, an offset of hours only and a
  fraction of any number of digits, rounded down to the microsecond.
- JER: minus zero is the string `"-0"`, and is read as minus zero
  (X.697 23.2). An `ENUMERATED` is always written as its name, also
  when the runtime gives numbers (X.697 22). A `BIT STRING` is written
  with the bytes of its bits only, the bits past them 0, and with named
  bits made the size of a fixed size (X.697 24.2).
- XER: a control character in a string is an empty element, as
  `<bel/>`, and is read back (X.680 12.15.5).
- `TIME-OF-DAY` and `DATE-TIME`: a value with a fraction of a second or
  an offset is rejected when encoding, as these types have neither
  (X.680 38.4). The WebAssembly runtime takes a `Date` for them as its
  time in UTC with no offset.
- A default of a `SEQUENCE`, a `SET`, a `CHOICE`, a `SEQUENCE OF` or a
  `SET OF` has the values of its members and items as their own types.
  The Rust runtime left out a member of an `OCTET STRING` or a `BIT
  STRING` in one.

### Changed

- The WebAssembly runtime gives values to and takes them from the
  WebAssembly in one buffer, which encodes and decodes about twice as
  fast. An object is read by its own enumerable properties.
- The specification of the formats tells more of what a runtime needs:
  the values of the fields of the nodes, the limits of the CBOR, how a
  signature is verified, and what BER, JER and XER write where the
  standards let them choose.

## [1.0.0] - 2026-10-15

The first release of asnkit, of the crates on crates.io and the
WebAssembly runtime on npm.

### Added

- The compiler `asnkitcc` (crate `asnkit-compiler` as a library), in
  Rust: ASN.1 to compiled specifications (`.asni`, version 1.0 of the
  format) and syntax trees (`.asnst`), with signing, encryption, a
  nonce and binding of `.asni` files.
- Runtimes that load `.asni` files, for Python (`asnkitrt` on PyPI),
  Rust (`asnkitrt` on crates.io, also `no_std` with `alloc`) and
  browsers and Node.js (`asnkitrt` on npm, the Rust runtime as
  WebAssembly). The Rust runtime is the one of reference.
- Codecs: BER, DER, OER, PER, UPER, JER and XER in every runtime, and
  GSER in Python. Constraint checks in every runtime.
- Plugins that generate code from a compiled specification:
  `asnkit-gen-python` (data classes) and `asnkit-gen-rust` (structs and
  enums with `serde`).
- The specification of the file formats, with the media types
  `application/vnd.asnkit.asni` and
  `application/vnd.asnkit.asnst+cbor`, guidelines for third-party
  runtimes, a corpus of `.asni` files and more than 5,300 test vectors.

[2.0.0]: https://github.com/boxtheta/asnkit/releases/tag/v2.0.0
[2.0.0-rc91]: https://github.com/boxtheta/asnkit/releases/tag/v2.0.0-rc91
[2.0.0-rc9]: https://github.com/boxtheta/asnkit/releases/tag/v2.0.0-rc9
[2.0.0-rc8]: https://github.com/boxtheta/asnkit/releases/tag/v2.0.0-rc8
[2.0.0-rc7]: https://github.com/boxtheta/asnkit/releases/tag/v2.0.0-rc7
[2.0.0-rc6]: https://github.com/boxtheta/asnkit/releases/tag/v2.0.0-rc6
[2.0.0-rc5]: https://github.com/boxtheta/asnkit/releases/tag/v2.0.0-rc5
[2.0.0-rc4]: https://github.com/boxtheta/asnkit/releases/tag/v2.0.0-rc4
[2.0.0-rc3]: https://github.com/boxtheta/asnkit/releases/tag/v2.0.0-rc3
[2.0.0-rc2]: https://github.com/boxtheta/asnkit/releases/tag/v2.0.0-rc2
[2.0.0-rc1]: https://github.com/boxtheta/asnkit/releases/tag/v2.0.0-rc1
[1.2.0]: https://github.com/boxtheta/asnkit/releases/tag/v1.2.0
[1.1.0]: https://github.com/boxtheta/asnkit/releases/tag/v1.1.0
[1.0.1]: https://github.com/boxtheta/asnkit/releases/tag/v1.0.1
[1.0.0]: https://crates.io/crates/asnkitrt/1.0.0
