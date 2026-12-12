# Compiler and generated code

## Command line

Use the project's compiler. An installed command is `asnkitcc`; in an
asnkit checkout use `cargo run -p asnkitcc --` followed by the same arguments.
Install with `cargo install asnkitcc` when an installation is needed.
Python runtimes require Python 3.13+, and this checkout's Rust crates
require Rust 1.88+; consult package manifests for the target release.

For a reproducible example, save this as `foo.asn`:

```asn1
Foo DEFINITIONS ::= BEGIN
    Question ::= SEQUENCE { id INTEGER, question IA5String }
END
```

```sh
asnkitcc compile -o foo.asni foo.asn
asnkitcc compile -o protocol.asni common.asn protocol.asn
asnkitcc parse -o foo.asnst foo.asn
```

Supply the files defining imported modules in the same invocation. Use
`-o` explicitly in automation. `parse` produces a syntax tree, whereas
`compile` produces the file runtimes load. `-e ENCODING` selects source
text encoding; `-v` prints additional compiler information.

Convert a message with a known type and codec:

```sh
asnkitcc convert -t Foo.Question --from jer --to der -i q.json -o q.der foo.asni
asnkitcc convert -t Foo.Question --from der --to jer --indent 2 -i q.der -o decoded.json foo.asni
```

`q.json` for this example is `{"id":1,"question":"Is 1+1=3?"}`.
The expected DER is `300e0201011609497320312b313d333f`.
`convert` also accepts ASN.1 source files and compiles them first.
Without `-i`/`-o`, it uses standard input/output. Use `--input-hex` or
`--output-hex` for hex text; do not send raw binary through text decoding.
Codecs can be inferred from extensions (`.json` → JER, `.xml` → XER),
but explicit `--from` and `--to` are clearer in pipelines. Use
`Module.Type` when names are ambiguous.

Write a JSON Schema of the JER of a type, or an XML Schema or a DTD of its XER:

```sh
asnkitcc schema --format json-schema -t Foo.Question -o question.schema.json foo.asn
asnkitcc schema --format xsd -o foo.xsd foo.asn
asnkitcc schema --format dtd -o foo.dtd foo.asn
```

Without `-t` it describes every type. An `ANY`, an open type, an `ANY
DEFINED BY` without `--any-defined-by` mappings, in an XML Schema, root
types of one name in two modules, and, in a DTD, two elements of one
name with different contents are errors that name the
place; `--skip-unsupported` leaves those types out with a warning
instead, but never a type given with `-t`.

Single values of a restricted character string type, as `UTF8String
("a" | "b")`, are in the schemas (`const` or `enum` in the JSON Schema,
`xs:enumeration` in the XML Schema), though no runtime checks them; an
extensible constraint, as `("a" | "b", ...)`, leaves the string
unconstrained. A string that may have control characters (`UTF8String`,
`IA5String`, ...) is mixed content in the XML Schema if a value has one
or it has no single values, and then its `SIZE`, `FROM` and values are
not in it. The schema warns of what the XML Schema or the DTD leaves
out; the wasm `schema()` result has these in `warnings`.

The values of a `REAL` are in the JSON Schema too (`minimum`,
`exclusiveMinimum`, an `anyOf` for a union, and the strings `"-0"`,
`"INF"`, `"-INF"`, `"NaN"` if permitted), in the order of X.680 51.4.2:
minus zero is below plus zero and `NaN` above `PLUS-INFINITY`, so `MAX`
is `NaN`. Write "positive and finite" as `REAL (0<..<PLUS-INFINITY)`,
not `REAL (0<..MAX)`, which permits `"INF"` and `"NaN"`. The JSON
Schema never refuses a value the `REAL` has; where it may permit more,
as for a `WITH COMPONENTS` (all numbers but zero) or `EXCEPT 5` (5 of
base 2 stays in), the schema says so. The XML Schema has only the
special values, and the DTD no constraint. The default of a member is
`"default"` in the JSON Schema, as its JER; it is an annotation only,
and the runtimes still leave out a member equal to its default. The
XML Schema has no `default=`.

JER encoding instructions change the JSON Schema with the JSON: an
`anyOf` of the alternatives of an `UNWRAPPED` `CHOICE`, an object with
`propertyNames`/`additionalProperties` for `OBJECT`, `prefixItems` for
`ARRAY`, renamed properties for `NAME`, the texts of `TEXT`, and a base64
pattern with `contentEncoding` for `BASE64`. The XML Schema and the DTD
are of XER and do not change. The compiler refuses instructions X.697
does not allow (as two `UNWRAPPED` alternatives that are both strings,
or `OBJECT` on a `SEQUENCE OF`), naming the type, instruction and
clause.

Conversion does not validate constraints; use the runtime API for
explicit constraint validation. The old `--bound-to`, `--nonce`,
`--signing-key-*` and `--encryption-key-*` options are no longer
supported; there is no bound, signed or encrypted output mode. Every
`.asni` file carries a CRC-32 that runtimes check.

## Compiler inside a Rust application

Cargo package `asnkit-compiler` is imported as `asnkit_compiler`.
Use it only if the application needs to compile source itself; otherwise
ship a precompiled schema and depend only on `asnkitrt`.

```rust
use asnkit_compiler::{Input, compile_to_asni};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = std::fs::read_to_string("foo.asn")?;
    let asni = compile_to_asni(&Input::String(source))?;
    std::fs::write("foo.asni", asni)?;
    Ok(())
}
```

For multiple files use `Input::Files { paths, encoding: "utf-8".into() }`.
The result is container bytes, with the CRC-32 in the header;
`compile()` instead returns the compiled node structure.
`compile_to_asni_with_options` takes `(input, &options)`; the summary
variants use the same arguments as their counterparts and also return
module summaries. There is no binding argument, and `Protection` and
`derive_key_id` no longer exist. See `packages/asnkit-compiler/src/lib.rs`
and `docs/file_formats.md` for the current API and format.

## Information objects

`asnkit_compiler::information_objects(&input)` compiles the input and
returns its classes, objects and object sets (X.681) resolved: each
object's settings with class defaults applied (`from_default`), type
settings as `TypeSetting::Reference(Name { module, name })` for a plain
reference past imports, `ReferenceWith` for `P{T}`, a constrained or a
tagged reference, `Other` for anything else; value settings converted
by the field's type (`SettingValue::Integer`, `Boolean`, `Enumerated`,
`String`, `Null`, else `Other`), value references followed; object
sets flattened, nested sets opened, each object once, with
`extensible`. Objects and sets are held once in `objects` and
`object_sets` and named by `ObjectId` / `ObjectSetId` in settings and
sets (`objects[id]`, `objects.objects_of(set)`). Check `is_resolved()`
on each object and set: what the
compiler does not support (parameterized classes, `TYPE-IDENTIFIER`,
`EXCEPT`) is listed in `unresolved` with a reason, and a `kind` that
tells it from a fault of the specification or a limit met
(`UnresolvedKind`). Not yet stable; it
may change in a minor release.

The compiler refuses objects or sets that are in themselves, two
objects of a set, surely different, with surely the same `UNIQUE`
value, and a value that is surely not of its type, in a setting, a
`DEFAULT`, a value assignment, a named number or a constraint, as `1.5`
or `TRUE` for an `INTEGER`. It warns
(`compile_to_asni_with_warnings`, or on stderr from `asnkitcc`) with
the kinds `UnknownObjectClass`, `ObjectNotOfSyntax`, `UnknownType`,
`SettingOfWrongKind`, `MissingSetting` and `UnknownObject`, besides
`RecursiveType`.

## Pragmas

A comment `--@ key = value` (or `--@ key`, value `""`) on its own line
before a module, an assignment, a member or an object class field is a
pragma. The `.asnst` syntax tree has it on that node as `pragmas`, a list
of `[key, value]` pairs in source order; `asnkitrt.syntax` gives a tuple
of pairs or `None`. `.asni` files never have pragmas. A pragma before
anything else, a bad key or a repeated key is a parse error. Plugins read
them from the `--asnst` file; see `docs/file_formats.md#pragmas`.

## Generated models

The compiler locates executable `asnkit-gen-NAME` on `PATH`. Generators
are separate installs; installing the compiler does not install them.

```sh
pip install asnkit-gen-python
asnkitcc generate --plugin python -o out foo.asn

cargo install asnkit-gen-rust
asnkitcc generate --plugin rust -o src foo.asn
```

Generation takes ASN.1 source files, compiles them and runs the plugin.
Models embed the schema by default. Inspect the generated API before
using transformed names or anonymous types.

Python, with `out` on the import path:

```python
from foo import Question

encoded = Question(id=1, question="Is 1+1=3?").encode("uper")
assert Question.decode(encoded, "uper").id == 1
```

Rust consumers need `asnkitrt` with `serde` support and `serde` with
`derive`. The generated module exposes the `Asn1Type` trait:

```rust
mod foo;
use asnkitrt::types::Codec;
use foo::{Asn1Type, Question};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let spec = foo::load(Codec::Uper)?;
    let value = Question { id: 1, question: "Is 1+1=3?".into() };
    let encoded = value.encode(&spec)?;
    assert_eq!(Question::decode(&spec, &encoded)?.id, 1);
    Ok(())
}
```

Useful `--plugin-opt KEY=VALUE` options:

- Both: `name=...`, `embed=false`.
- Python: `codec=uper` changes the default codec.
- Rust: `integer=i128` or `integer=big` changes unbounded INTEGER from
  the default `i64`; `no_std=true` generates code requiring only `alloc`.

With `embed=false`, compile the same schema separately. Python requires
`use_asni(data)` before model use. Rust omits `load()`; pass a
`Specification::from_asni(...)` result to the models.

For embedded Rust, install the published plugin from crates.io with
`cargo install asnkit-gen-rust-codec --version "<version>" --locked`,
replacing `<version>` with the same published release as the compiler
and runtime, including its `-rcN` suffix for a release candidate;
use `asnkitcc generate --plugin rust-codec --plugin-opt codec=der` to
generate DER codecs that do not load the schema. The `codec` option
selects only `ber` (default), `der` or `uper`; other codecs are not emitted.
Buffer-based methods avoid allocations
except for boxed recursive values; decoded values
borrow the input, and `encode_der(&mut buffer)` writes into a given
buffer. Only the matching `asnkitrt` is needed, with
`default-features = false`; use the matching published runtime version
from crates.io.

For generator options and value mappings consult
`packages/asnkit-gen-python/README.rst`, `packages/asnkit-gen-rust/README.md`,
`packages/asnkit-gen-rust-codec/README.md`;
for custom plugin implementation consult `docs/plugins.md`.

## ANY DEFINED BY mappings

Read [ANY DEFINED BY configuration](any-defined-by.md) when a schema's
payload type is selected by another member. It covers the TOML format,
name resolution, nested paths, and the repository's runnable examples.
Pass mappings to `compile` or `generate`; convert using the resulting
`.asni` so that the mappings are retained.
