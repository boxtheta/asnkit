# asnkit-compiler (Rust)

The asnkit compiler as a library, for an application to compile ASN.1
itself. It parses ASN.1 and writes `.asni` files, which a runtime loads
to encode and decode without parsing anything itself, and `.asnst`
files, the syntax tree that plugins generate code from, and it runs
plugins. Its output is checked against the cases in `tests/golden`
of the [repository](https://github.com/boxtheta/asnkit).

```rust
use asnkit_compiler::{Input, compile_to_asni};

let input = Input::String(std::fs::read_to_string("foo.asn")?);
let asni = compile_to_asni(&input)?;

std::fs::write("foo.asni", asni)?;
```

`compile_to_asni_with_warnings()` also tells what is valid ASN.1 but
likely to cause trouble, as types that refer to themselves:

```rust
use asnkit_compiler::{CompileOptions, Input, compile_to_asni_with_warnings};

let compiled = compile_to_asni_with_warnings(&input, &CompileOptions::default())?;

for warning in &compiled.warnings {
    eprintln!("warning: {}", warning.message);
}

std::fs::write("foo.asni", compiled.asni)?;
```

A type defined by itself alone, as `A ::= B` and `B ::= A`, is a
`CompileError`, as the runtimes refuse it, and so are a type of which
every value would hold another and a constraint that permits no value,
as `INTEGER (5..1)`. So are an object or an object set that is in
itself, and two objects of a set with the same value of a `UNIQUE`
field. The warnings also tell of information objects that are wrong,
as an object that does not follow the syntax of its class; the
[README](https://github.com/boxtheta/asnkit#command-line) of the
repository lists them.

## Information objects

`information_objects()` compiles an input and gives its information
object classes, objects and object sets (X.681) with the work of
reading them done: the settings of each object, types and objects
found through imports, values by reference followed and converted by
the types of their fields, and each set flattened, the sets in it
opened and each object once. A default is held once, by its class, and
`setting()` gives the setting an object gives of a field or else the
default it takes. Each object and each set is held once, in `objects`
and `object_sets`,
and named by an `ObjectId` or an `ObjectSetId` wherever it is used, in
a setting, a set or a default: `objects[id]` is the object. What could
not be resolved, as an object of a parameterized class, is told in
`unresolved` of each object and set, with its kind, a reason and a
place: valid ASN.1 the compiler does not read, a limit met, a fault of
the specification, or something in it that is not resolved.

The compiler has limits, which no specification of the tests comes
near, so that one made to be slow, or deep, is neither slow nor a
crash:

- Types, constraints and values written in one another are read 64
  levels deep: a type in a type, a constraint in a constraint, and a
  value in braces in a value, or after the name of an alternative of a
  CHOICE, in a value assignment, a `DEFAULT` or a setting alike. What
  is deeper is an error, `Types, constraints and values are nested more
  than 64 levels deep`, with its place. An object with what is deeper
  in it is not read, and is told as a `LimitReached`, as below.
- Values in values, in braces and by reference, as `a S ::= { b }` and
  `b S ::= { c }`, are followed in one another 256 levels deep at most.
  Each value assignment is resolved after those it names, each once, so
  that a way of them, however long, is followed one at a time and each
  is checked on its own: the limit is a guard of the stack, which no
  value of the tests or of hostile inputs meets. A value deeper than it
  would not be checked, which is told as a `LimitReached`.
- A real number written is held as the double of IEEE 754 (binary64)
  nearest it, ties to even, as `.asni` files and the runtimes hold a
  REAL. One beyond 1.7976931348623157e308, or not zero and so near zero
  that its double is zero, is an error, `The real number '1e309' has no
  finite double of IEEE 754, as which asnkit holds a REAL, a limit of
  asnkit`, with its place. One that asks for a precision a double does
  not have, of more than 17 significant digits or a whole number written
  without an exponent, and is not its double, is held as its double and
  told as a `LimitReached` with that double. Each is read in a time
  linear in its length, with its exponent exactly, whatever its size,
  and a message tells one of more than 60 characters by its first 40
  and last 8 and how many it has. A REAL of a mantissa, a base and an
  exponent is held as written, and is compared with the bounds of a
  constraint exactly, worked out to 2^20 bits at most where it is too
  near a bound to tell otherwise, beyond which it is not checked, which
  is told as a `LimitReached`.
- `COMPONENTS OF` copies 1 342 177 280 bytes of members at most, in all
  the types of a specification, however it comes to them: at the top of
  a type, in the types of its members, and in a type given actual
  parameters; and the types given actual parameters, each a copy of its
  parameterized type, are counted with them, as types given them in one
  another, each given the one before twice, as `P2{T} ::= SEQUENCE { a
  P1{T}, b P1{T} }`, copy more with each than there is memory for. More
  is an error, `The types of the specification given actual parameters,
  ... copy more than 1342177280 bytes of types`, with the type given
  them. What a member copied weighs is the blocks of the heap it
  takes, with those of its type, its constraints and its default, and
  what the compiler makes of it, of each item of a list of names in it
  and of each component of `WITH COMPONENTS` in it once it is copied,
  which were measured. It is counted in each type it is copied into, and
  once more as what is taken in of each type is held once. So the memory
  the compiler takes of what is copied is within a tenth of what it
  weighs, of members of every kind measured: constraints, defaults small
  and large, enumerations, named numbers, strings, `WITH COMPONENTS`,
  `SEQUENCE OF` and types in types. The limit is met at about 1.1 GB, and
  a specification under it takes 1.5 GB at most. The most that 2.0.0-rc9
  compiled in 2 GiB, 4100 types of `COMPONENTS OF` a type of a hundred
  members of ten constraints each, weighs 1 237 000 000 bytes and
  compiles in 1.2 GB. Types that each take in two of the one before them,
  or the one before them with a member more, take in a number that grows
  with each type faster than there is memory for. More is an error, `The
  types of the specification take in by COMPONENTS OF more than
  1342177280 bytes of members`, with the place of the `COMPONENTS OF`.
  Once a name is met twice in the members of a type, an error (X.680
  25.14), nothing more is taken in there.
- A value given for a dummy value is written in each default it is in,
  as a compiled specification has it: in all the types given actual
  parameters, 2 097 152 parts of values at most, an integer, a string
  or a value in braces with what is in it each a part, are so written,
  which take about 620 bytes a part at most, 1.3 GB in all, as values in
  braces of two integers each do (250 bytes a part of integers). More is an
  error, `The types given actual parameters put more than 2097152 parts
  of values ... in the place of dummy values in defaults`, with the
  place of the type, as 6000 members `DEFAULT d` given 6000 integers for
  `d` would need more memory than there is. The defaults written as
  their values are so of 2 097 152 parts in all at most, past which each
  is written as a default of a value the runtimes do not know, which may
  be left out and is then not in the value decoded, and told as a
  `LimitReached`.
- A value given for a dummy value that is put in constraints is held
  once, however many constraints it is in: a value in braces is held in
  a value assignment of its own, of a name no ASN.1 can write, which the
  constraints name, and a value by reference is not copied into them.
  It meets no limit, and takes no more memory than it does written once.
- `COMPONENTS OF` a type given actual parameters, in the members of one
  given actual parameters, and so on, is taken in 64 levels deep at
  most. Deeper is an error, `Type 'T' in module 'M' is taken in by
  COMPONENTS OF with actual parameters more than 64 levels deep`.
- Objects in objects are followed 64 levels deep, and two types are
  compared 64 levels deep.
- The object sets of a specification have 1 048 576 objects in all at
  most, with those of the sets in them.
- Objects of a set with the same value of a `UNIQUE` field are compared
  for 16 777 216 steps in all: a step for each pair of objects, each
  setting and each type compared, and each reference to a type
  followed.
- A setting in a form the compiler does not read, which it skips, is
  tried to end at 16 places in an object, before each word of the
  syntax that may come after it.

- The runtimes hold the number of a named bit from 0 to 2^64 - 1, and
  that of an item of an `ENUMERATED` from -2^63 to 2^63 - 1. A number
  beyond is an error that names the limit, as `The number of item 'a'
  of 'T' in module 'M' is 9223372036854775808, beyond what asnkit holds
  the numbers of items in, from -2^63 to 2^63 - 1`.

The compiler departs from X.680 (02/2021) on purpose in one place. A
real number whose leading digit is zero is, by 12.9, that zero alone,
or followed by a decimal point and a fraction with a digit that is not
zero. A zero written otherwise with an integer part `0`, as `0.0`,
`-0.0`, `0.00`, `0.00e1` or `0e0`, is taken as the zero it is, as it
was before zeros before other digits were refused: it is no other
number. An integer part with a zero
before its other digits, as `01.5` or `00.0`, is refused as 12.9 says,
and so is a number with one, as `007`, as 12.8 says.

It does not read `COMPONENTS OF` of a type written in place, as
`COMPONENTS OF SEQUENCE { e INTEGER }`, which is valid (X.680 25.5):
a syntax tree names the type of `COMPONENTS OF`, and so the compiler
refuses it with an error that says so. Name the type in a type
assignment of its own. Nor does it read `COMPONENTS OF` a dummy
parameter in a module of `AUTOMATIC TAGS`, of which the automatic tags
are given after what it takes in once the type is given its actual
parameters (X.680 25.4): that is an error that says so too.

What meets a limit is not resolved, with a reason that says so, and the
compiler warns of it with a `LimitReached`, which tells what is
therefore not checked. Of the warnings of one limit, the first five are
told, and then how many more there are.

A way of references, of values that each name the next or of types
that each refer to the next, is followed however long it is, each
value and each type once, and not one in another. So that a caller
need give it no more stack than a thread of 2 MiB has, the compiler
works on a thread of its own, with 64 MiB of stack, but in
WebAssembly, which has no threads: there it works on the stack it is
given, of which it needs about 1 MiB. A review measured types and
constraints nested 60 levels deep, near the limit of 64, compiled in
1 MiB and overflowing 512 KiB.

The kind of a warning is a text, `Warning::kind`, and
`Warning::kind_of()` gives it as a `WarningKind` to match: of those of
what is not read, `NOT_READ`, and of a limit met, `LIMIT_REACHED`.

```rust
use asnkit_compiler::information::{Setting, TypeSetting};
use asnkit_compiler::{Input, information_objects};

let objects = information_objects(&input)?;

let operations = objects.object_set("Greeter", "Operations").unwrap();

for operation in objects.objects_of(operations) {
    if let Some(Setting::Type(TypeSetting::Reference(argument))) =
        objects.setting(operation, "&Argument")
    {
        println!("{}.{}", argument.module, argument.name);
    }
}
```

It and the types of `asnkit_compiler::information` are not yet stable:
they may change in a minor release, until the packages for RPC that
use them are stable.

The command [`asnkitcc`](https://crates.io/crates/asnkitcc) is made
with it.

Licensed under the Apache License 2.0 (`LICENSE-COMPILER`). What it
produces is yours to use under terms of your choice.

## ANY DEFINED BY choices

`CompileOptions::from_toml()` reads explicit selector-to-type mappings.
Pass the options to `compile_with_options()`,
`compile_to_asni_with_options()` or
`compile_to_asni_with_summary_and_options()`. The original functions
continue to compile without mappings. Options can also be constructed
with `AnyDefinedBy` entries directly. See
[ANY DEFINED BY](../../docs/any_defined_by.md) for the configuration and
runtime behavior.
