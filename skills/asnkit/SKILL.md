---
name: asnkit
description: Use asnkitcc and the asnkit compiler and runtime libraries to compile ASN.1 schemas, generate Python or Rust types, encode and decode messages, convert codecs, and check constraints. Use for applications integrating asnkit or diagnosing its schema/value/API errors.
---

# Use asnkit

asnkit separates compilation from message processing:

`ASN.1 source → asnkitcc / asnkit-compiler → .asni → asnkitrt → encoded messages`

The runtime does not parse ASN.1 source. An `.asni` file is a compiled
schema, not an encoded message. An `.asnst` file is a syntax tree for
tooling and plugins, not a runtime schema. Generated Python and Rust
models still depend on their runtime.

## Choose the workflow

Identify the schema (including imported modules), top-level type, wire
codec, and application language from the request and project. Preserve
the protocol's codec; PER and UPER are not interchangeable. If decoding
unknown bytes, obtain the missing schema/type/codec rather than guessing
from a hex dump.

Read only the reference needed for the task:

- [Compiler and code generation](references/compiler.md): command-line
  compilation and conversion, embedded Rust compiler, generated models.
- [ANY DEFINED BY configuration](references/any-defined-by.md): write TOML
  mappings, resolve names and member paths, and run the included examples.
- [Python and Rust runtimes](references/python-rust.md): loading schemas,
  value representations, validation, module disambiguation, embedded builds.
- [JavaScript, C and C++ runtimes](references/javascript-c.md):
  WebAssembly, browser compilation, C and C++ ownership and linking.

These examples describe this repository's implementation. For an installed
package, check the project lockfile/version and its actual API before using
new features. Prefer matching compiler, runtime and generator releases.
`pip install`, `cargo install`, `cargo add` and `npm install` pick the
latest stable release, so a project on a release candidate must ask for
it explicitly (`pip install --pre`, `--version X.Y.Z-rcN`, `crate@X.Y.Z-rcN`,
`npm install pkg@next`). A 1.x runtime cannot load the version 2 `.asni`
files a 2.x compiler writes.
Within a checkout, resolve source paths from the repository root, not the
skill directory; in other projects use the installed package documentation.
Do not treat proposal documents as implemented APIs.

## Integrate and verify

1. Compile all required ASN.1 modules together, or reuse the application's
   existing `.asni` file. Load once per codec and reuse the specification.
2. Use the runtime's ASN.1 value representation. In particular, bytes,
   bit strings, choices and large integers are not ordinary JSON values.
3. Check constraints explicitly when the task requires schema validation.
   Successful encoding or decoding alone is not a full constraint check.
4. Verify a representative message with encode/decode, plus a known wire
   fixture when interoperability matters. Account for inserted defaults
   and representation normalization when comparing values. For binary
   text representations, explicitly convert hex to bytes before decoding.
5. Report the commands/API used and the validation result. Preserve schema,
   type, codec, error path and offset in diagnostics; PER/UPER offsets are
   bits, while the other codecs use bytes.

## Important boundaries

- The Rust runtime and its WASM/C wrappers support GSER decoding in this
  checkout; the Python runtime supports GSER encoding only. Older releases
  may differ. Rust GSER accepts bare values and encoder assignments, but
  rejects unknown SEQUENCE/SET members and does not support LDAP variant
  encodings or symbolic OID descriptors.
- Raw `ANY` and unresolved open-type values contain bytes in their source
  codec. Do not blindly transcode them to a different encoding. JER/XER
  require a resolved type. Use `--any-defined-by` on `compile` or
  `generate` for explicit mappings; fallback types and runtime load-time overrides remain unsupported.
- DER decoding is strict by default. Use lenient mode only when accepting
  BER-compatible input is an intentional requirement.
- BER and DER reject data after the known members of a `SEQUENCE`/`SET`
  unless it is additions after an extension marker; lenient mode skips it.
- JER encoding instructions (X.697) are supported: `UNWRAPPED`, `OBJECT`,
  `ARRAY`, `NAME AS "x"`/keyword, `TEXT` and `BASE64`, in `[JER:...]`
  prefixes, `ENCODING-CONTROL JER` and `JER INSTRUCTIONS` modules. Every
  runtime's JER applies them and the JSON Schema follows them; XSD/DTD
  and the other codecs ignore them. Instructions of any other encoding
  reference (XER, ...) are refused. Any JSON value is
  `[JER:UNWRAPPED] CHOICE { null NULL, boolean BOOLEAN, number REAL
  (0 | WITH COMPONENTS {..., base (10)}), string UTF8String, array
  SEQUENCE OF JsonValue, object [JER:OBJECT] SET OF SEQUENCE { key
  UTF8String, value JsonValue } }`. A REAL beside a string alternative
  of an UNWRAPPED CHOICE must leave out -0, INF, -INF and NaN with
  JER-visible constraints, as `REAL (0 | WITH COMPONENTS {..., base
  (10)})`: a value range such as `(0<..<PLUS-INFINITY)` is not
  JER-visible (X.697 7.2) and is refused.
- `.asni` is version 2.x, or 3.0 when a type has JER encoding
  instructions; this release reads both. It has a 10-byte header (`ASNI`, major/minor version,
  then the big-endian CRC-32 of the rest of the file, as `zlib.crc32`),
  followed by metadata and nodes. Every runtime rejects a file whose
  CRC-32 does not match before parsing it. Version 1 files, and those
  written by 2.0.0-rc4 (which had two bytes of flags there), must be
  recompiled from source; release candidates of a major make no
  compatibility promise to each other. `.asnst` is version 1.2, or 1.3
  with encoding instructions, which 1.0 to 1.2 readers still read.
- Signing, encryption, nonces and binding are removed, with their
  options (`--bound-to`, `bound_to`, `boundTo`, `accept_any_binding`, the
  C binding setters). The CRC-32 detects corruption, not tampering:
  handle authenticity and confidentiality outside asnkit, in the firmware
  update/patching layer where applicable. A CRC failure means the file
  is damaged or not from this compiler release; recompile or fetch it
  again rather than working around the check.
- Type support varies by runtime and features. Check the relevant package
  README and API before promising support for unusual ASN.1 constructs.
