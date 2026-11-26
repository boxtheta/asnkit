# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: Apache-2.0

"""Make the corpus the fuzz targets start from, from the specifications
of the repository and the types of the tests of the compiler.

    python3 packages/asnkit-compiler/fuzz/seed.py

corpus/compile/ has the specifications as they are, and
corpus/compile_types/ the assignments of their modules and of the tests,
which compile_types puts in a module of its own.
"""

import hashlib
import pathlib
import re

FUZZ = pathlib.Path(__file__).resolve().parent
ROOT = FUZZ.parents[2]
# Larger specifications are slow to run, and most of what is in them is
# in the smaller ones too.
LIMIT = 32 * 1024
SKIP = {"target", ".venv", ".git", "node_modules", "corpus", "artifacts"}


def write(directory, data):
    directory.mkdir(parents=True, exist_ok=True)
    name = hashlib.sha1(data).hexdigest()
    (directory / name).write_bytes(data)


def specifications():
    for path in sorted(ROOT.rglob("*.asn")):
        if SKIP.isdisjoint(path.relative_to(ROOT).parts):
            if path.stat().st_size <= LIMIT:
                yield path.read_bytes()


def bodies(text):
    """What is between BEGIN and END of each module."""
    pattern = r"\bDEFINITIONS\b.*?::=\s*BEGIN\b(.*?)\bEND\b\s*(?=$|\S+\s+(?:\{[^}]*\}\s*)?DEFINITIONS)"

    for match in re.finditer(pattern, text, re.S):
        yield match.group(1).strip()


def test_types():
    """The types that the tests of the compiler put in a module, which are
    those that it followed without end or that ran out of stack."""
    for path in sorted((ROOT / "packages/asnkit-compiler/tests").glob("*.rs")):
        text = path.read_text()

        for match in re.finditer(
            r'(?:error_of|warnings_of|kinds_of|module)\(\s*"((?:[^"\\]|\\.)*)"', text
        ):
            yield match.group(1).encode().decode("unicode_escape")


# Objects and sets that name one another, which the compiler follows to
# resolve them: sets in sets, objects in the settings of objects, and
# those that are in themselves, which are errors.
OBJECTS = (
    "C ::= CLASS { &id INTEGER }\na C ::= { &id 1 }\nA C ::= { a, ... }\n"
    "B C ::= { A | { &id 2 } }\nD C ::= { B | A | a, ..., B }",
    "C ::= CLASS { &id INTEGER }\nS C ::= { S }",
    "C ::= CLASS { &id INTEGER }\nA C ::= { B | { &id 1 } }\nB C ::= { A, ... }",
    "C ::= CLASS { &o C OPTIONAL, &id INTEGER }\no C ::= { &o o, &id 1 }",
    "C ::= CLASS { &O C OPTIONAL, &id INTEGER }\no C ::= { &O { S }, &id 1 }\n"
    "S C ::= { o }",
    "C ::= CLASS { &o C DEFAULT p, &id INTEGER }\np C ::= { &id 1 }",
    "C ::= CLASS { &o C DEFAULT { &id 1 }, &id INTEGER }\np C ::= { &id 2 }",
    "C ::= CLASS { &id INTEGER UNIQUE } WITH SYNTAX { ID &id }\n"
    "a C ::= { ID 1 }\nS C ::= { a | { ID 1 } | { ID 2 } }\nT C ::= { S EXCEPT a }\n"
    "U C ::= { ALL EXCEPT a }\nV C ::= { S ^ T }",
    # Tagged type settings, settings the reader skips, which may end at
    # a word of the syntax, a string over lines and a real number.
    "C ::= CLASS { &T, &id INTEGER UNIQUE, &T2 DEFAULT [2] BOOLEAN } WITH SYNTAX { TYPE &T OF &id }\n"
    "a C ::= { TYPE [1] SEQUENCE OF INTEGER OF 2 }\nb C ::= { TYPE INSTANCE OF X OF 3 }\n"
    "c C ::= { TYPE EMBEDDED PDV OF OF OF 4 }\nS C ::= { { TYPE [1] INTEGER OF 5 } | a }",
    "C ::= CLASS { &id INTEGER, &s IA5String OPTIONAL, &r REAL OPTIONAL, &v INTEGER OPTIONAL } "
    "WITH SYNTAX { ID &id [S &s] [R &r] [V &v] }\n"
    'a C ::= { ID 1 S "a\n  b" R 1.5 }\nb C ::= { ID 2 V e.&id }\nc C ::= { ID 3 V p{a} }',
    # Parameterized classes, objects and sets, and classes given actual
    # parameters.
    "C ::= CLASS { &id INTEGER UNIQUE, &o C OPTIONAL } WITH SYNTAX { ID &id [O &o] }\n"
    "PC{T} ::= CLASS { &id INTEGER UNIQUE, &V T OPTIONAL }\npo{C:x} C ::= { ID 1 O x }\n"
    "PSet{C:x} C ::= { x | { ID 9 } }\np PC{INTEGER} ::= { &id 1 }\nq PC{INTEGER} ::= { BAD }\n"
    "Ps PC{INTEGER} ::= { p | q }",
    # The same members of a SET in another order.
    "C ::= CLASS { &id INTEGER UNIQUE, &T } WITH SYNTAX { ID &id TYPE &T }\n"
    "a C ::= { ID 1 TYPE SET { a INTEGER, b BOOLEAN } }\n"
    "b C ::= { ID 1 TYPE SET { b BOOLEAN, a INTEGER } }\nS C ::= { a | b }",
)


def diamonds():
    """Objects, defaults and sets that each name the one before them twice,
    and chains of them, which are many if each is copied where it is
    named or followed on the stack."""
    depth = 12
    yield (
        "C ::= CLASS { &id INTEGER, &a C OPTIONAL, &b C OPTIONAL }\no0 C ::= { &id 0 }\n"
        + "".join(
            f"o{n} C ::= {{ &id {n}, &a o{n - 1}, &b o{n - 1} }}\n"
            for n in range(1, depth)
        )
    )
    yield (
        "".join(
            f"C{n} ::= CLASS {{ &id INTEGER DEFAULT {n}, &a C{n + 1} DEFAULT {{ }}, &b C{n + 1} DEFAULT {{ }} }}\n"
            for n in range(depth)
        )
        + f"C{depth} ::= CLASS {{ &id INTEGER DEFAULT 0 }}\no C0 ::= {{ }}"
    )
    yield (
        "C ::= CLASS { &id INTEGER, &A C OPTIONAL, &B C OPTIONAL }\nS0 C ::= { { &id 0 } }\n"
        + "".join(
            f"S{n} C ::= {{ {{ &id {n}, &A {{ S{n - 1} }}, &B {{ S{n - 1} }} }} }}\n"
            for n in range(1, depth)
        )
    )
    yield (
        "C ::= CLASS { &id INTEGER UNIQUE }\no C ::= { &id 0 }\nS0 C ::= { o }\n"
        + "".join(
            f"S{n} C ::= {{ S{n - 1} | S{n - 1} | {{ &id {n} }} }}\n"
            for n in range(1, 200)
        )
    )
    yield "C ::= CLASS { &id INTEGER UNIQUE }\nS0 C ::= { { &id 0 } }\n" + "".join(
        f"S{n} C ::= {{ S{n - 1} | {{ &id {n} }} }}\n" for n in range(1, 200)
    )
    yield (
        "C ::= CLASS { &id INTEGER, &next C OPTIONAL }\no0 C ::= { &id 0 }\n"
        + "".join(f"o{n} C ::= {{ &id {n}, &next o{n - 1} }}\n" for n in range(1, 200))
    )
    # A class of many defaults and many objects that take them, all with
    # the same UNIQUE value, which hold each default once and are
    # compared by the settings they give.
    yield (
        "C ::= CLASS { &id INTEGER UNIQUE, &T"
        + "".join(f", &f{n} INTEGER DEFAULT 1" for n in range(200))
        + " }\n"
        + "".join(f"o{n} C ::= {{ &id 1, &T INTEGER (0..{n}) }}\n" for n in range(200))
        + "S C ::= { "
        + " | ".join(f"o{n}" for n in range(200))
        + " }"
    )


def test_specifications():
    """The whole specifications that the tests of the compiler have as
    constants, as one with modules that import from one another."""
    for path in sorted((ROOT / "packages/asnkit-compiler/tests").glob("*.rs")):
        text = path.read_text()

        for match in re.finditer(r'const [A-Z_]+: &str = "((?:[^"\\]|\\.)*)"', text):
            yield match.group(1).encode().decode("unicode_escape")


def main():
    compile_ = FUZZ / "corpus/compile"
    types = FUZZ / "corpus/compile_types"
    count = {compile_: 0, types: 0}

    for data in specifications():
        write(compile_, data)
        count[compile_] += 1

        for body in bodies(data.decode("utf-8", "replace")):
            write(types, body.encode())
            count[types] += 1

    for data in test_specifications():
        write(compile_, data.encode())
        count[compile_] += 1

    for body in test_types():
        write(types, body.encode())
        count[types] += 1

    for body in [*OBJECTS, *diamonds()]:
        write(types, body.encode())
        count[types] += 1

    for directory, number in count.items():
        print(f"{number} inputs in {directory.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
