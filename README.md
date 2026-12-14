# asnkit

[![Rust](https://github.com/boxtheta/asnkit/actions/workflows/rust.yml/badge.svg)](https://github.com/boxtheta/asnkit/actions/workflows/rust.yml)
[![Python package](https://github.com/boxtheta/asnkit/actions/workflows/python-package.yml/badge.svg)](https://github.com/boxtheta/asnkit/actions/workflows/python-package.yml)
[![PyPI](https://img.shields.io/pypi/v/asnkitrt)](https://pypi.org/project/asnkitrt/)
[![crates.io](https://img.shields.io/crates/v/asnkitrt)](https://crates.io/crates/asnkitrt)
[![npm](https://img.shields.io/npm/v/asnkitrt)](https://www.npmjs.com/package/asnkitrt)

> [!NOTE]
> 2.0.0 is a major release. 1.2.0 cannot read the version 2 `.asni`
> files that the 2.0 compiler writes, and the APIs and the command line
> have changed. Upgrade the compiler, the plugins and the runtimes
> together, and compile your `.asni` files again, those made by a
> release candidate too. See [CHANGELOG.md](CHANGELOG.md).

An [ASN.1](https://en.wikipedia.org/wiki/Abstract_Syntax_Notation_One)
toolkit that parses a specification once, so that encoding and decoding
can happen anywhere. A compiler turns ASN.1 into a compiled
specification IR, an `.asni` file. A runtime loads that file to encode and
decode. It never parses ASN.1 itself, which keeps it small enough for
embedded devices and makes it behave the same in every language. Plugins
generate code, such as data classes or Rust codecs, from the same file.

```text
foo.asn --> compiler --> foo.asni --> runtime: encode, decode
                            |
                            +-------> plugin: Python or Rust code
```

Try it in the browser in the [playground](https://asnkit.boxtheta.org/playground/),
which runs the compiler and the runtime as WebAssembly; the
[documentation](https://asnkit.boxtheta.org/) is on the same site.

asnkit supports a large subset of ASN.1; what it does not support yet is
listed under [Known limitations](#known-limitations), and is rejected
with an error rather than encoded wrongly.

## What is in this repository

| Package | What it does | Location | Registry | License |
|---|---|---|---|---|
| **Runtimes** | Encode and decode with an `.asni` file. | | | |
| `asnkitrt` | Runtime for Python. | [`packages/asnkitrt`](packages/asnkitrt) | [PyPI](https://pypi.org/project/asnkitrt/) | MIT |
| `asnkitrt` | Runtime for Rust. Needs `alloc` but not `std`, so it builds for embedded targets. | [`packages/asnkitrt-rs`](packages/asnkitrt-rs) | [crates.io](https://crates.io/crates/asnkitrt) | MIT |
| `asnkitrt` | Runtime for browsers and Node.js: the Rust runtime as WebAssembly. | [`packages/asnkitrt-wasm`](packages/asnkitrt-wasm) | [npm](https://www.npmjs.com/package/asnkitrt) | MIT |
| `asnkitrt-c` | Runtime for C and C++: the Rust runtime as a shared and a static library, with a header for each. | [`packages/asnkitrt-c`](packages/asnkitrt-c) | build from source | MIT |
| `org.boxtheta:asnkitrt` | Runtime for the JVM, in Kotlin, for Kotlin, Java and the other languages of the JVM. | [`packages/asnkitrt-jvm`](packages/asnkitrt-jvm) | [Maven Central](https://central.sonatype.com/artifact/org.boxtheta/asnkitrt) | MIT |
| **Compiler** | Parses ASN.1 and writes `.asni` files. | | | |
| `asnkit-compiler` | The compiler as a Rust library, which also runs the plugins, for an application to compile ASN.1 itself. | [`packages/asnkit-compiler`](packages/asnkit-compiler) | [crates.io](https://crates.io/crates/asnkit-compiler) | Apache-2.0 |
| `asnkitcc` | The command, made with the library. | [`packages/asnkitcc`](packages/asnkitcc) | [crates.io](https://crates.io/crates/asnkitcc) | Apache-2.0 |
| `asnkit-compiler` | The compiler for browsers and Node.js, as WebAssembly. | [`packages/asnkit-compiler-wasm`](packages/asnkit-compiler-wasm) | [npm](https://www.npmjs.com/package/asnkit-compiler) | Apache-2.0 |
| **Plugins** | Generate code from a compiled specification. | | | |
| `asnkit-gen-python` | Python data classes. | [`packages/asnkit-gen-python`](packages/asnkit-gen-python) | [PyPI](https://pypi.org/project/asnkit-gen-python/) | Apache-2.0 |
| `asnkit-gen-rust` | Rust structs and enums with `serde`. | [`packages/asnkit-gen-rust`](packages/asnkit-gen-rust) | [crates.io](https://crates.io/crates/asnkit-gen-rust) | Apache-2.0 |
| `asnkit-gen-rust-codec` | Rust codecs for one selected encoding: BER, DER or UPER, with borrowed values and caller-provided buffers. | [`packages/asnkit-gen-rust-codec`](packages/asnkit-gen-rust-codec) | [crates.io](https://crates.io/crates/asnkit-gen-rust-codec) | Apache-2.0 |

All the packages are released together, with one version; see
[CHANGELOG.md](CHANGELOG.md). Within a major version, the `.asni` and
`.asnst` formats, the runtime APIs and the command line keep working.

Also in the repository:

- [`docs/file_formats.md`](docs/file_formats.md): the `.asni` and
  `.asnst` file formats.
- [`docs/third_party_runtimes.md`](docs/third_party_runtimes.md):
  guidelines for writing a runtime in another language.
- [`docs/plugins.md`](docs/plugins.md): how plugins are run, and how to
  write one.
- [`docs/any_defined_by.md`](docs/any_defined_by.md): how to configure
  the types an `ANY DEFINED BY` can hold.
- [`docs/versioning.md`](docs/versioning.md): what each kind of release
  may change.
- [`skills/asnkit`](skills/asnkit): an agent skill for using the
  runtimes and the compiler.
- `tests/vectors`: encodings and decodings recorded from the Rust
  runtime, the one of reference, for testing a runtime in any language.
- `examples/corpus`: `.asni` files for testing a reader of the format.

## Codecs

| Codec | Python | Rust | WebAssembly and C | JVM |
|---|---|---|---|---|
| Basic Encoding Rules (BER) | yes | yes | yes | yes |
| Distinguished Encoding Rules (DER) | yes | yes | yes | yes |
| Octet Encoding Rules (OER) | yes | yes | yes | not yet |
| Aligned Packed Encoding Rules (PER) | yes | yes | yes | not yet |
| Unaligned Packed Encoding Rules (UPER) | yes | yes | yes | not yet |
| JSON Encoding Rules (JER) | yes | yes, feature `jer` | yes | yes |
| XML Encoding Rules (XER) | yes | yes, feature `xer` | yes | yes |
| Generic String Encoding Rules (GSER) | encoding only | yes, feature `gser` | yes | not yet |

The Rust runtime is the one of reference: the more than 5,700 vectors
in `tests/vectors` are what it does, including constraint checks, and
the Python runtime gives the same results for all of them. The
WebAssembly and C runtimes are the Rust one; the WebAssembly runtime is
tested on the vectors through its JavaScript API. The JVM runtime is
held to all the vectors of the codecs it has. In Rust, the text
codecs are crate features that are enabled by default. GSER decoding
takes the generic forms of RFC 3641, as bare values or as the value
assignments the encoder writes; the Python runtime only encodes GSER.
`xer` uses [quick-xml](https://crates.io/crates/quick-xml) and `bigint`
uses [num-bigint](https://crates.io/crates/num-bigint), and both need
`std`, so embedded builds use `default-features = false`. On the JVM,
XER reads XML with [Woodstox](https://github.com/FasterXML/woodstox).

The DER decoder rejects anything X.690 does not allow, such as a
`BOOLEAN` other than 0x00 or 0xff, an `INTEGER` that is not minimally
encoded, an unsorted `SET OF`, a `REAL` not in its canonical form, a
`UTCTime` or `GeneralizedTime` other than the one form DER has, or data
after the members of a `SEQUENCE` or a `SET` that are not additions
after its extension marker. Pass `lenient=True` to `asnkitrt.load()`,
set `lenient` in the options of the other runtimes, or give `--lenient`
to `asnkitcc convert`, to accept anything BER allows.

The BER decoder does not take data after the members of a `SEQUENCE` or
a `SET` either, other than additions after an extension marker, nor
after the value inside an explicit tag. `lenient` has both decoders
leave out whatever is there. Neither takes a tag number in more bytes
than it needs, or a value that ends after the contents it is in,
lenient or not.

The JER decoder does not take a member of an object that a `SEQUENCE`
or a `SET` does not have, unless the type has an extension marker, when
it is an addition of a later version and is left out (X.680 6).
`lenient` has it leave out such a member of any `SEQUENCE` or `SET`. A
`CHOICE` with more or fewer than one member, a name given twice in an
object, and a `REAL` that a float does not hold, as `1e400`, are
errors, lenient or not.

The XER decoder does not take an element that a `SEQUENCE` or a `SET`
does not have either, on the same terms, nor an attribute, a namespace,
a comment, a processing instruction, a CDATA section or an XML
declaration but `<?xml version="1.0" encoding="UTF-8"?>`, which
BASIC-XER does not have (X.693 8.1.2, 8.2.1); `lenient` has it leave
them out, read any declaration of XML 1.0 in UTF-8, and read what XER
was written as before: a `REAL` as `0.0E0` and an item that is a `NULL`
named as the items are. The members of a
`SEQUENCE` are in the order they are defined in (X.680 25.20). A
`CHOICE` of more or fewer than one element, a member given twice, text
where there are elements and an element where there is text, a `NULL`
that is not empty, and a `REAL` that a float does not hold are errors,
lenient or not.

Every decoder refuses data that its codec does not write, with a
decoding error and nothing else, in time and memory proportional to the
data. [What the nodes mean](docs/file_formats.md#what-the-nodes-mean)
tells what each codec reads.

## Known limitations

- `EMBEDDED PDV` is not supported yet.

- Encoding instructions (X.680 31.3, 13.5 and 54) are supported for
  JER only: the six of X.697, `UNWRAPPED`, `OBJECT`, `ARRAY`, `NAME`,
  `TEXT` and `BASE64`, in prefixes, as `[JER:UNWRAPPED]`, in an
  `ENCODING-CONTROL JER` section and in a module of `JER INSTRUCTIONS`,
  which the JER of every runtime applies and the JSON Schema of
  `asnkitcc schema` describes, as
  [JER encoding instructions](docs/file_formats.md#jer-encoding-instructions)
  tells. A new name or text is a string in quotes or a keyword, as
  `UPPERCAMELCASED`; one given as a value reference is an error. A
  `REAL` is written as a string for minus zero, the infinities and NaN,
  so it may be an alternative of an `UNWRAPPED` `CHOICE` with one
  written as a string only if its JER-visible constraints leave them
  out, as those of `REAL (0 | WITH COMPONENTS {..., base (10)})` do; a
  value range of a `REAL` is not JER-visible (X.697 7.2). Those
  of any other encoding reference, as the XER instructions of X.693, are
  not supported: the compiler refuses them with an error that names the
  encoding reference, in a prefix, as `[XER:ATTRIBUTE]`, a default, as
  `XER INSTRUCTIONS`, and an encoding control section, as
  `ENCODING-CONTROL XER`. A tag written with its encoding reference, as
  `[TAG: APPLICATION 3]`, is a tag.

- `ANY` and `ANY DEFINED BY` are raw encoded bytes, which BER and DER
  write as they are and PER, UPER and OER as an open type. The bytes are
  in the codec's own encoding, so a value decoded with BER can't be
  encoded again with PER as is. JER and XER need the actual type, and
  so reject them. Use `asnkitcc compile --any-defined-by choices.toml` (also supported by
  `generate`) to select types from defining member values; see
  [`docs/any_defined_by.md`](docs/any_defined_by.md). Explicit mappings
  let the codecs encode and decode the selected values. Fallback types
  and runtime load-time overrides are not implemented.

- The `SIZE` of a `CHARACTER STRING` counts the characters of its
  character abstract syntax (X.680 51.5.4), which no runtime knows: it
  is not checked, which is told as a `LimitReached`, and a value of a
  type with one, as a `DEFAULT`, as a `NotRead`. A value of its
  `identification` of `fixed` or `syntaxes`, as `(fixed : NULL)`, and a
  single value of its `syntaxes` are an error of the compiler, as PER
  and OER then leave the `identification` out (X.691 31.1 a), which an
  `.asni` file can not tell yet; `WITH COMPONENTS { fixed PRESENT }` is
  the way to fix it. Any other value in its `identification`, as
  `(syntax : { 1 2 3 })`, leaves PER and OER writing it, and is not
  checked, which is told as a `NotRead`.

- A `DEFAULT` that the compiler can not resolve to a value, as one
  imported from a module that is not given, is compiled as a default of
  a value the runtimes do not know, and told as a `NotRead`. The member
  keeps the wire form of a `DEFAULT` member, with its presence bit in
  PER, UPER and OER, and may be left out; a value decoded without it
  does not have it, as with an absent `OPTIONAL` member, and a value
  given for it is always written, also in DER. A default with a value of
  an open type in it, as `sha1` of RFC 3447, is the bytes of that value
  encoded in the codec, in BER, DER, PER, UPER and OER, and is so a
  default of a value not known in JER, XER and GSER, which have no bytes
  for an open type.

- The Rust runtime needs its feature `bigint` for bounds of
  constraints of more than 128 bits, which is on by default and needs
  `std`. Anything unsupported returns an error;
  it never produces a wrong value.

- A union inside one constraint that mixes kinds, such as
  `WITH COMPONENT (SIZE (1) | FROM ("a"))`, is checked as no
  constraint: the sizes and the alphabets are combined separately, as
  PER does. This accepts more values than the standard allows, but never
  rejects a valid one.

- The Python runtime does not check a `WITH COMPONENTS` on a type that
  refers to itself. The Rust runtime does.

- Of the fields of information object classes (X.681 9), a value-set
  field, as `&Values INTEGER`, and a field whose type is another field,
  as `&value &Type`, are refused with an error. Parameterized classes,
  objects and object sets, objects of a class given with actual
  parameters, and what has one of them in it, the classes of X.681
  Annex A, as `TYPE-IDENTIFIER`, and `EXCEPT`, `ALL EXCEPT`, `^` and
  `INTERSECTION` in object sets are read but not resolved:
  `information_objects()` of `asnkit-compiler` tells that they are not,
  and the compiler warns of each as a `NotRead`, which `--quiet` leaves
  out.

## Installation

The Python packages need Python 3.13 or later, the crates Rust 1.88 or
later, and the WebAssembly runtime Node.js 18 or later (or a browser
with WebAssembly).

```text
pip install asnkitrt                 # Encode and decode.
pip install asnkit-gen-python        # Generate Python code from ASN.1 with asnkitcc.
```

The compiler, the Rust runtime and the plugins for Rust are on
crates.io, and the WebAssembly runtime and compiler are on npm. The
runtime for C and C++ is built from source; see
[`packages/asnkitrt-c`](packages/asnkitrt-c/README.md). The JVM runtime
needs Java 17 or later; see
[`packages/asnkitrt-jvm`](packages/asnkitrt-jvm/README.md).

```text
cargo install asnkitcc               # The compiler.
cargo install asnkit-gen-rust        # Generate Rust code from ASN.1 with asnkitcc.
cargo install asnkit-gen-rust-codec  # Generate Rust codecs from ASN.1 with asnkitcc.
cargo add asnkitrt                   # Encode and decode in Rust.
npm install asnkitrt                 # Encode and decode in browsers and Node.js.
npm install asnkit-compiler          # Compile ASN.1 in browsers and Node.js.
```

The compiler and the plugins for Rust are also built for Linux (x86-64
and ARM64, linked statically), macOS (Apple silicon and Intel) and
Windows (x86-64), and can be downloaded without an account from
[BoxTheta Warehouse](https://warehouse.boxtheta.com/products/asnkit).
The archive of each platform holds `asnkitcc`, `asnkit-gen-rust` and
`asnkit-gen-rust-codec`: put them in a folder of the `PATH`, where
`asnkitcc` looks for its plugins. `SHA256SUMS` lists the checksum of
each archive.

## Example

This ASN.1 specification defines the messages of a fictitious Foo
protocol (based on the FooProtocol example on Wikipedia):

```text
Foo DEFINITIONS ::= BEGIN

    Question ::= SEQUENCE {
        id        INTEGER,
        question  IA5String
    }

    Answer ::= SEQUENCE {
        id        INTEGER,
        answer    BOOLEAN
    }

END
```

Compile it to `foo.asni` in the current directory (the file is
`tests/files/foo.asn` in this repository):

```text
$ asnkitcc compile tests/files/foo.asn
```

### Python

Load the file and encode and decode with it. Only `asnkitrt` is needed:

```python
>>> import asnkitrt
>>> foo = asnkitrt.load_asni_file('foo.asni')
>>> encoded = foo.encode('Question', {'id': 1, 'question': 'Is 1+1=3?'})
>>> encoded
b'0\x0e\x02\x01\x01\x16\tIs 1+1=3?'
>>> foo.decode('Question', encoded)
{'id': 1, 'question': 'Is 1+1=3?'}
```

BER is the default codec. The same with PER:

```python
>>> foo = asnkitrt.load_asni_file('foo.asni', 'per')
>>> foo.encode('Question', {'id': 1, 'question': 'Is 1+1=3?'})
b'\x01\x01\tIs 1+1=3?'
```

### Rust

The Rust runtime loads the same file. Values are `Value`s, with a `Map`
for a `SEQUENCE` and so on, just like the dictionaries in Python:

```rust
use asnkitrt::container::Checks;
use asnkitrt::runtime::{Options, Specification};
use asnkitrt::types::Codec;
use asnkitrt::value::Value;

let data = std::fs::read("foo.asni")?;
let foo = Specification::from_asni(&data, &Checks::default(), Options::new(Codec::Uper))?;

let question = Value::Map(vec![
    ("id".into(), Value::Integer(1)),
    ("question".into(), Value::text("Is 1+1=3?")),
]);
let encoded = foo.encode("Question", &question)?;

assert_eq!(foo.decode("Question", &encoded)?, question);
```

### JavaScript

The WebAssembly runtime loads the same file, in a browser or in
Node.js, with the same values as in Python, in JavaScript types:

```js
import { loadFile } from 'asnkitrt';

const foo = await loadFile('foo.asni', 'uper');
const encoded = foo.encode('Question', { id: 1, question: 'Is 1+1=3?' });

foo.decode('Question', encoded); // { id: 1, question: 'Is 1+1=3?' }
```

### Generated code

A plugin generates native types for a language from the same
specification. `asnkitcc generate` compiles the specification and runs
the plugin on it:

```text
$ asnkitcc generate --plugin python -o out tests/files/foo.asn   # Writes out/foo.py.
$ asnkitcc generate --plugin rust -o src tests/files/foo.asn     # Writes src/foo.rs.
```

```python
>>> from foo import Question
>>> encoded = Question(id=1, question='Is 1+1=3?').encode('uper')
>>> Question.decode(encoded, 'uper')
Question(id=1, question='Is 1+1=3?')
```

```rust
mod foo;

use asnkitrt::types::Codec;
use foo::{Asn1Type, Question};

let specification = foo::load(Codec::Uper)?;
let encoded = Question { id: 1, question: "Is 1+1=3?".into() }.encode(&specification)?;

assert_eq!(Question::decode(&specification, &encoded)?.id, 1);
```

See the `examples` folder for more, [`docs/plugins.md`](docs/plugins.md)
for how plugins work and how to write one, and
[`docs/file_formats.md`](docs/file_formats.md) for what an `.asni` file
contains.

### Generated Rust codecs

[`asnkit-gen-rust-codec`](packages/asnkit-gen-rust-codec) generates Rust
types with encoding and decoding methods for one selected codec: BER
(the default), DER or UPER. The generated code needs no `.asni` file at
runtime. It borrows decoded data from the input and encodes into a
caller-provided buffer, avoiding heap allocations except for boxed
recursive values. Allocating `to_ber()`, `to_der()` or `to_uper()` helpers
are also available.

The plugin is published on [crates.io](https://crates.io/crates/asnkit-gen-rust-codec).
Install it and the matching compiler, replacing `<version>` with the same
published release for both (including the `-rcN` suffix for a release
candidate), then generate UPER code for the example above:

```sh
cargo install asnkitcc --version "<version>" --locked
cargo install asnkit-gen-rust-codec --version "<version>" --locked
asnkitcc generate --plugin rust-codec --plugin-opt codec=uper -o src tests/files/foo.asn
```

```rust
mod foo;

use foo::Question;

let question = Question { id: 1, question: "Is 1+1=3?".into() };
let mut buffer = [0u8; 64];
let length = question.encode_uper(&mut buffer)?;
let decoded = Question::decode_uper(&buffer[..length])?;

assert_eq!(decoded.question, "Is 1+1=3?");
```

Only the selected codec's methods are emitted. The consuming crate needs
`asnkitrt` of the same version as the plugin, as `asnkitrt::wire` may
change between minor versions; `default-features = false` supports
builds without `std`. Use the plugin option `no_std=true` when
generating for those builds.

Across 37 X.509 certificates on an Apple M5, generated BER/DER decoding
took about 0.74 µs per certificate and buffer encoding about 1.52 µs;
UPER took about 0.76 µs and 3.64 µs respectively. All three used zero
heap allocations for decoding, length calculation and buffer encoding.
The decoded value occupied 768 bytes on this 64-bit target, borrowing
its input; this is not peak stack usage. See the
[benchmark results and reproduction command](packages/asnkit-gen-rust-codec/README.md#generated-code-benchmarks)
for buffer sizes and measurement details, and the
[plugin documentation](packages/asnkit-gen-rust-codec/README.md)
for options and supported types. Generated codecs support fewer types
and constraint checks than the interpreter; their
[limitations](packages/asnkit-gen-rust-codec/README.md#not-supported-yet)
are listed separately.

## Command line

```text
asnkitcc compile foo.asn    # Writes foo.asni, for a runtime to load.
asnkitcc parse foo.asn      # Writes foo.asnst, a syntax tree for plugins.
asnkitcc generate --plugin NAME [--plugin-opt KEY=VALUE ...] foo.asn
asnkitcc convert -t Question -i q.json -o q.der foo.asni   # JER to DER.
asnkitcc schema -o foo.schema.json foo.asn   # A JSON Schema of JER, or foo.xsd or foo.dtd for XER.
asnkitcc --help             # Every option.

python -m asnkitrt.syntax foo.asni    # Prints a file as JSON.
```

`convert` decodes a value with one codec and encodes it with another,
with an `.asni` file or ASN.1 files it compiles first. `schema` writes a
JSON Schema of JER, or an XML Schema or a DTD of XER, of the types, and
refuses what a schema can not tell, as an `ANY`; see
[`packages/asnkitcc`](packages/asnkitcc/README.md). `asnkitcc` prints
nothing on success but warnings. Its output is checked against the
cases in `packages/asnkit-compiler/tests/golden`, recorded from the
Python compiler it replaced.

A value that is not of its type is an error, wherever it is written: a
`DEFAULT` of a member, a value assignment, the number of a named number,
a named bit or an item of an enumeration given by reference, a single
value of a constraint, and a setting of an information object or a
`DEFAULT` of a field of a class, also in a type written as the setting
of a type field or its `DEFAULT`, which is checked as the type of a
type assignment is, with the names of its members. It is never
truncated or converted:
`1.5`, `2.0` and `TRUE` are not values of an `INTEGER`, and a value by
reference is one of the type of the value it names, as `r REAL ::= 2`
is not an `INTEGER`. A value outside a constraint is an error where
the constraint is told in full: single values, ranges and `SIZE`, of
a root that is not extensible, of the type and of the types it refers
to; `INTEGER (0..7, ...) DEFAULT 9` compiles. So is a constraint of a
form its type can not have, as `IA5String (5)`, `BOOLEAN (SIZE (1))` or
a range of an `IA5String`, and two named numbers or named bits with the
same number, or two named numbers, named bits or items with the same
name. What the compiler can not follow is not judged: a dummy
parameter, a type given actual parameters, a value it does not read.

The compiler warns, on standard error, of what is likely to cause
trouble, and still writes the file:

- `RecursiveType`: types that refer to themselves, as
  `List ::= SEQUENCE { tail List OPTIONAL }`, which is valid ASN.1.
  Their values nest as deep as the data has them; the encoders and
  decoders stop at 128 levels, and other tools may not support them.

And of information objects that are wrong, which no type uses as the
runtimes do not check table constraints:

- `UnknownObjectClass`: an object or an object set of a class that is
  not defined or imported.
- `ObjectNotOfSyntax`: an object that does not follow the syntax of its
  class, or gives a field its class does not have, or a field twice.
- `UnknownType`: a type setting that names a type that does not exist.
- `SettingOfWrongKind`: a setting that is not of the kind of its field,
  as `TYPE 5` where `TYPE &Type` is in the syntax of the class, or an
  object of another class than that of the field or the set.
- `MissingSetting`: an object with no setting of a field that is not
  `OPTIONAL` and has no `DEFAULT`.
- `UnknownObject`: a member of an object set, or an object setting,
  that names nothing.

And of what is valid ASN.1 that the compiler does not read, which is not
a fault of the specification, and which `--quiet` leaves out:

- `NotRead`: what in an information object, an object set or a class
  the compiler does not read, or an object given as an actual parameter
  of a type, as `EXCEPT` and `^` in object sets,
  `TYPE-IDENTIFIER` and `ABSTRACT-SYNTAX`, what is imported from a
  module that is not given, anything parameterized or given actual
  parameters, information from objects (`e1.&code`), `INSTANCE OF`,
  `EMBEDDED PDV`, a selection type and an integer too large for 128
  bits. It says what is therefore not checked, as the `UNIQUE` fields
  of a set. Outside objects, it is a value, in a value assignment, a
  `DEFAULT` or a constraint, that the compiler can not check against its
  type: one imported from a module that is not given, one of a type of
  information from objects or of a parameterized class, and a single
  value in braces in a constraint, also in its `WITH COMPONENT` and
  `WITH COMPONENTS`. It is also a constraint that no runtime checks, as
  it is not visible to PER (X.691 10.3): a single value or a range of a
  type that is not an `INTEGER`, as `OCTET STRING (v)`, `BOOLEAN (TRUE)`
  or `REAL (0..1)`, and a `PATTERN`; the constraint it is in, as a union
  with a `SIZE`, is not checked either. The single values of a
  restricted character string type, as `UTF8String ("a" | "b")`, are
  written in a compiled specification, and the JSON Schema and the XML
  Schema of `asnkitcc schema` have them, which the warning says, and so
  are the values of a `REAL`, which the JSON Schema has, as `REAL
  (0..1)`; the others are not written. A `WITH COMPONENTS` of a `REAL`
  is told too: no runtime checks it, and OER looks at it only to choose
  whether to write a binary32 or a binary64. That is told once for each
  member, with how
  many more of it it has, and the rest once for each assignment, and
  once for each module not given.

And of what meets a limit of the compiler, which a specification made
to be slow meets, and is therefore not checked:

- `LimitReached`: an object, an object set or a value that meets a
  limit, as objects in objects more than 64 levels deep, more objects
  in all the object sets than 1 048 576, or values in values more than
  256 levels deep. The README of
  [`asnkit-compiler`](packages/asnkit-compiler/README.md) lists the
  limits. Of each limit, the first five are told, and then how many
  more there are. It is also a constraint that no runtime enforces, a
  limit of asnkit: the `SIZE` of a `CHARACTER STRING`, which counts the
  characters of its character abstract syntax (X.680 51.5.4), which
  asnkit does not know. It is told once for each assignment, and
  `--quiet` does not hide it.

What is valid ASN.1 that the compiler only does not read is a
`NotRead`, as above, and is not resolved: `information_objects()` tells
why. Anything else that is not a setting of its field, as
`{ &id 1 junk }`, is an `ObjectNotOfSyntax`. A tagged type, a real
number for a `REAL` field and a string over two lines are read. It
refuses, as errors, what no runtime could use:

- A type defined by itself alone, through references, as `A ::= B` and
  `B ::= [0] A`, or through `COMPONENTS OF`, which no runtime loads.
- A type of which every value would hold another, as
  `Never ::= SEQUENCE { next Never }`, so none can be encoded or
  decoded.
- Constraints that permit no value, as `INTEGER (5..1)`, or `(10..20)`
  on a type that is `(0..5)`, which the runtimes would take for no
  constraint.

And information objects that are surely wrong:

- An object or an object set that is in itself, directly or through
  others, as `Ops OP ::= { op1 | Ops }`.
- Two objects of one object set with the same value of a `UNIQUE`
  field (X.681 9.19), when the values are surely the same and the
  objects surely different. Two objects that are surely the same, as
  one written twice, are one object of the set. What the compiler can
  not tell, as two types of different names, is not an error.
- An object field or an object-set field whose class does not exist.

`.asni` uses format 2.0, with a 10-byte header that ends with the
CRC-32 of the rest of the file. Every runtime checks it before it
parses anything, so a corrupt file is rejected and never read.
Recompile version 1 files, and those of 2.0.0-rc4, from their ASN.1
sources. `.asnst` is at 1.2, which a reader of 1.0 reads. Signing, encryption, nonces and
binding have been removed, along with their options and dependencies;
the CRC-32 detects corruption, not tampering. Provide those protections
in the firmware update or patching system, or another layer that
distributes the files. See [File formats](docs/file_formats.md) for the
layout.

## Contributing

Contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for
how to build and test a change, and for the sign-off (DCO) that each
commit needs. Everyone who takes part follows the
[Code of Conduct](CODE_OF_CONDUCT.md). To report a vulnerability, see
[SECURITY.md](SECURITY.md).

## Standards

The ASN.1 standards published by the ITU-T and the IETF.

### Notation

- [X.680: Specification of basic notation](https://www.itu.int/rec/T-REC-X.680)
- [X.681: Information object specification](https://www.itu.int/rec/T-REC-X.681)
- [X.682: Constraint specification](https://www.itu.int/rec/T-REC-X.682)
- [X.683: Parameterization of ASN.1 specifications](https://www.itu.int/rec/T-REC-X.683)

### Encoding rules

- [X.690: Basic (BER), Canonical (CER) and Distinguished (DER) Encoding Rules](https://www.itu.int/rec/T-REC-X.690)
- [X.691: Packed Encoding Rules (PER)](https://www.itu.int/rec/T-REC-X.691)
- [X.693: XML Encoding Rules (XER)](https://www.itu.int/rec/T-REC-X.693)
- [X.696: Octet Encoding Rules (OER)](https://www.itu.int/rec/T-REC-X.696)
- [X.697: JSON Encoding Rules (JER)](https://www.itu.int/rec/T-REC-X.697)
- [RFC 3641: Generic String Encoding Rules (GSER)](https://www.rfc-editor.org/rfc/rfc3641)

## Acknowledgements

asnkit began as a fork of [asn1tools](https://github.com/eerimoq/asn1tools)
by Erik Moqvist, and has since become a different project, with its own
compiler, file formats and runtimes. What is left of asn1tools is in
the codecs of the Python runtime, which keep its copyright and its MIT
license (see `packages/asnkitrt/NOTICE`).

## License

The runtimes, such as `asnkitrt`, are licensed under the MIT License
(`LICENSE-RUNTIMES`). The compiler, the plugins, the documentation and
everything else are licensed under the Apache License 2.0
(`LICENSE-COMPILER`). The test vectors are made from ASN.1 modules
written by others, and keep their authors' licenses. We make no
licensing claims on what the compiler and the first-party plugins
produce: you may use their output under your own terms.

THIS PROJECT IS PROVIDED AS IS WITH NO WARRANTY AS PER THE LICENSE.
