// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! A value that is not of its type is an error, wherever it is written:
//! the default of a member, a value assignment, the number of a named
//! number, a named bit or an item of an enumeration, and a single value
//! of a constraint. It is never truncated, converted or passed through.
//! What the compiler can not be sure of is not an error.

use asnkit_compiler::{CompileOptions, Input, compile, compile_to_asni_with_warnings};

/// A module of `body`, one assignment on each line from the second.
fn module(body: &str) -> Input {
    Input::String(format!(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{body}\nEND\n"
    ))
}

/// The message of the error of `body`, without where it is.
fn error_of(body: &str) -> String {
    let error = compile(&module(body)).unwrap_err();

    assert_eq!(error.kind, "CompileError", "{body}");

    error.message.split(", at line").next().unwrap().to_string()
}

/// Fails if `body` does not compile, or has a warning but that of a
/// constraint no runtime checks (`tests/not_enforced.rs`).
fn compiles(body: &str) {
    let mut compiled = compile_to_asni_with_warnings(&module(body), &CompileOptions::default())
        .unwrap_or_else(|error| panic!("{body}: {error}"));

    compiled
        .warnings
        .retain(|warning| !warning.message.contains("which no runtime checks"));

    assert!(
        compiled.warnings.is_empty(),
        "{body}: {:?}",
        compiled.warnings
    );
}

#[test]
fn a_default_that_is_not_of_its_type_is_an_error() {
    for (body, expected) in [
        (
            "S ::= SEQUENCE { a INTEGER DEFAULT TRUE }",
            "The default of 'S.a' in module 'M' is TRUE, which is not a value of INTEGER",
        ),
        (
            "S ::= SEQUENCE { a INTEGER DEFAULT \"x\" }",
            "The default of 'S.a' in module 'M' is \"x\", which is not a value of INTEGER",
        ),
        (
            "S ::= SEQUENCE { a INTEGER DEFAULT 1.5 }",
            "The default of 'S.a' in module 'M' is 1.5, which is not a value of INTEGER",
        ),
        (
            "S ::= SEQUENCE { a INTEGER DEFAULT 2.0 }",
            "The default of 'S.a' in module 'M' is 2.0, which is not a value of INTEGER",
        ),
        (
            "S ::= SEQUENCE { a BOOLEAN DEFAULT 1 }",
            "The default of 'S.a' in module 'M' is 1, which is not a value of BOOLEAN",
        ),
        (
            "S ::= SEQUENCE { a BOOLEAN DEFAULT \"TRUE\" }",
            "The default of 'S.a' in module 'M' is \"TRUE\", which is not a value of BOOLEAN",
        ),
        (
            "S ::= SEQUENCE { a ENUMERATED { x, y } DEFAULT 1 }",
            "The default of 'S.a' in module 'M' is 1, which is not a value of ENUMERATED",
        ),
        (
            "S ::= SEQUENCE { a ENUMERATED { x, y } DEFAULT z }",
            "The default of 'S.a' in module 'M' is 'z', which is not an item of ENUMERATED, and \
             names no value",
        ),
        (
            "S ::= SEQUENCE { a REAL DEFAULT TRUE }",
            "The default of 'S.a' in module 'M' is TRUE, which is not a value of REAL",
        ),
        (
            "S ::= SEQUENCE { a REAL DEFAULT \"1.5\" }",
            "The default of 'S.a' in module 'M' is \"1.5\", which is not a value of REAL",
        ),
        (
            "S ::= SEQUENCE { a BIT STRING DEFAULT 5 }",
            "The default of 'S.a' in module 'M' is 5, which is not a value of BIT STRING",
        ),
        (
            "S ::= SEQUENCE { a BIT STRING { b(0) } DEFAULT { c } }",
            "The default of 'S.a' in module 'M' is { c }, which has c, which is not a named bit \
             of BIT STRING",
        ),
        (
            "S ::= SEQUENCE { a OCTET STRING DEFAULT \"abc\" }",
            "The default of 'S.a' in module 'M' is \"abc\", which is not a value of OCTET STRING",
        ),
        (
            "S ::= SEQUENCE { a NULL DEFAULT 5 }",
            "The default of 'S.a' in module 'M' is 5, which is not a value of NULL",
        ),
        (
            "S ::= SEQUENCE { a OBJECT IDENTIFIER DEFAULT 5 }",
            "The default of 'S.a' in module 'M' is 5, which is not a value of OBJECT IDENTIFIER",
        ),
        (
            "S ::= SEQUENCE { a IA5String DEFAULT 5 }",
            "The default of 'S.a' in module 'M' is 5, which is not a value of IA5String",
        ),
        (
            "S ::= SEQUENCE { a NumericString DEFAULT \"12a\" }",
            "The default of 'S.a' in module 'M' is \"12a\", which has 'a', which is not a \
             character of NumericString",
        ),
        (
            "S ::= SEQUENCE { a UTCTime DEFAULT 5 }",
            "The default of 'S.a' in module 'M' is 5, which is not a value of UTCTime",
        ),
        (
            "T ::= SEQUENCE { x INTEGER }\nS ::= SEQUENCE { a T DEFAULT 5 }",
            "The default of 'S.a' in module 'M' is 5, which is not a value of 'T' (SEQUENCE)",
        ),
        (
            "T ::= SEQUENCE { x INTEGER }\nS ::= SEQUENCE { a T DEFAULT { x 1.5 } }",
            "The default of 'S.a' in module 'M' is { x 1.5 }, which has 1.5 for 'x', which is \
             not a value of INTEGER",
        ),
        (
            "T ::= SEQUENCE { x INTEGER }\nS ::= SEQUENCE { a T DEFAULT { y 1 } }",
            "The default of 'S.a' in module 'M' is { y 1 }, which has 'y', which is not a member \
             of 'T' (SEQUENCE)",
        ),
        (
            "T ::= SEQUENCE { x INTEGER, y INTEGER }\nS ::= SEQUENCE { a T DEFAULT { x 1 } }",
            "The default of 'S.a' in module 'M' is { x 1 }, which has no value of 'y', which \
             'T' (SEQUENCE) has",
        ),
        (
            "T ::= CHOICE { x INTEGER }\nS ::= SEQUENCE { a T DEFAULT x : 1.5 }",
            "The default of 'S.a' in module 'M' is x : 1.5, which has 1.5 for 'x', which is not \
             a value of INTEGER",
        ),
        (
            "T ::= CHOICE { x INTEGER }\nS ::= SEQUENCE { a T DEFAULT y : 1 }",
            "The default of 'S.a' in module 'M' is y : 1, which names 'y', which is not an \
             alternative of 'T' (CHOICE)",
        ),
        (
            "S ::= SEQUENCE { a SEQUENCE OF INTEGER DEFAULT { 1.5 } }",
            "The default of 'S.a' in module 'M' is { 1.5 }, which has 1.5, which is not a value \
             of INTEGER",
        ),
        // Through references, tags and constraints.
        (
            "T ::= [5] INTEGER (0..9)\nU ::= T\nS ::= SEQUENCE { a U DEFAULT TRUE }",
            "The default of 'S.a' in module 'M' is TRUE, which is not a value of 'U' (INTEGER)",
        ),
        // A value by reference is judged by the type of the value it names.
        (
            "r BOOLEAN ::= TRUE\nS ::= SEQUENCE { a INTEGER DEFAULT r }",
            "The default of 'S.a' in module 'M' is 'r' (TRUE), which is a value of BOOLEAN, not \
             of INTEGER",
        ),
        (
            "r REAL ::= 2\nS ::= SEQUENCE { a INTEGER DEFAULT r }",
            "The default of 'S.a' in module 'M' is 'r' (2), which is a value of REAL, not of \
             INTEGER",
        ),
        (
            "S ::= SEQUENCE { a INTEGER DEFAULT nothing }",
            "The default of 'S.a' in module 'M' is 'nothing', which names no value, of INTEGER \
             or any other type",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }
}

#[test]
fn a_value_assignment_that_is_not_of_its_type_is_an_error() {
    for (body, expected) in [
        (
            "x INTEGER ::= 1.5",
            "Value 'x' in module 'M' is 1.5, which is not a value of INTEGER",
        ),
        (
            "x INTEGER ::= TRUE",
            "Value 'x' in module 'M' is TRUE, which is not a value of INTEGER",
        ),
        (
            "x BOOLEAN ::= 1",
            "Value 'x' in module 'M' is 1, which is not a value of BOOLEAN",
        ),
        (
            "x IA5String ::= 5",
            "Value 'x' in module 'M' is 5, which is not a value of IA5String",
        ),
        (
            "x REAL ::= { mantissa 1, base 3, exponent 1 }",
            "Value 'x' in module 'M' is { mantissa 1, base 3, exponent 1 }, which has the base \
             3, which is neither 2 nor 10",
        ),
        (
            "x OBJECT IDENTIFIER ::= { 1 2 3 }\ny INTEGER ::= x",
            "Value 'y' in module 'M' is 'x' ({ 1 2 3 }), which is a value of OBJECT IDENTIFIER, \
             not of INTEGER",
        ),
        (
            "E ::= ENUMERATED { a, b }\nx E ::= 1",
            "Value 'x' in module 'M' is 1, which is not a value of 'E' (ENUMERATED)",
        ),
        (
            "x INTEGER ::= y\ny INTEGER ::= x",
            "Value 'x' in module 'M' is defined by itself, through 'y', and is not a value",
        ),
        (
            "T ::= SEQUENCE { x INTEGER }\nt T ::= { x TRUE }",
            "Value 't' in module 'M' is { x TRUE }, which has TRUE for 'x', which is not a value \
             of INTEGER",
        ),
        // Of the type as written, with its constraints.
        (
            "x INTEGER (0..7) ::= 9",
            "Value 'x' in module 'M' is 9, which the constraints of its type, INTEGER, do not \
             permit",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }
}

#[test]
fn a_number_by_reference_that_is_not_an_integer_is_an_error() {
    for (body, expected) in [
        (
            "x INTEGER ::= 1.5\nT ::= INTEGER { a(x) }",
            "The number of named number 'a' of 'T' in module 'M' is 'x' (1.5), which is not a \
             value of INTEGER",
        ),
        (
            "x REAL ::= 2.0\nT ::= BIT STRING { a(x) }",
            "The number of named bit 'a' of 'T' in module 'M' is 'x' (2.0), which is not a value \
             of INTEGER",
        ),
        (
            "x BOOLEAN ::= TRUE\nT ::= ENUMERATED { a(x) }",
            "The number of item 'a' of 'T' in module 'M' is 'x' (TRUE), which is not a value of \
             INTEGER",
        ),
        (
            "x INTEGER ::= -1\nT ::= BIT STRING { a(x) }",
            "The number of named bit 'a' of 'T' in module 'M' is -1, which is negative, and the \
             number of a bit is not",
        ),
        (
            "T ::= INTEGER { a(nothing) }",
            "The number of named number 'a' of 'T' in module 'M' is 'nothing', which names no \
             value",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }
}

#[test]
fn zero_written_with_a_minus_is_an_error() {
    // Zero is not written with a minus (X.680 19.2), which -0 is, and it
    // was taken for zero; -00 is a number with a zero before its other
    // digits too (12.8), which is told first.
    for (body, column) in [
        ("T ::= INTEGER { m(-0) }", 19),
        ("T ::= ENUMERATED { a(1), m(-0) }", 28),
    ] {
        let error = compile(&module(body)).unwrap_err();

        assert_eq!(error.kind, "ParseError", "{body}");
        assert_eq!(
            error.message,
            format!(
                "The number of 'm' is zero written with a minus, which a number is not, at line \
                 2, column {column}."
            ),
            "{body}"
        );
    }
}

#[test]
fn two_named_numbers_with_the_same_name_or_number_are_an_error() {
    for (body, expected) in [
        (
            "T ::= BIT STRING { a(1), b(1) }",
            "Type 'T' in module 'M' has the number 1 for two named bits, 'a' and 'b', where each \
             has a number of its own, the first at line 2, column 20, and the second",
        ),
        (
            "T ::= INTEGER { a(1), b(1) }",
            "Type 'T' in module 'M' has the number 1 for two named numbers, 'a' and 'b', where \
             each has a number of its own, the first at line 2, column 17, and the second",
        ),
        (
            "T ::= INTEGER { a(1), a(2) }",
            "Type 'T' in module 'M' has two named numbers 'a', where each has a name of its own, \
             the first at line 2, column 17, and the second",
        ),
        (
            "T ::= BIT STRING { a(1), a(2) }",
            "Type 'T' in module 'M' has two named bits 'a', where each has a name of its own, the \
             first at line 2, column 20, and the second",
        ),
        (
            "T ::= ENUMERATED { a, b, a }",
            "Type 'T' in module 'M' has two items 'a', where each has a name of its own, the first \
             at line 2, column 20, and the second",
        ),
        (
            "one INTEGER ::= 1\nuno INTEGER ::= 1\nT ::= ENUMERATED { a(one), b(uno) }",
            "Type 'T' in module 'M' has the number 1 for two items, 'a' and 'b', where each has \
             a number of its own, the first at line 4, column 20, and the second",
        ),
        (
            "S ::= SEQUENCE { f BIT STRING { a(0), b(0) } }",
            "Type 'S.f' in module 'M' has the number 0 for two named bits, 'a' and 'b', where \
             each has a number of its own, the first at line 2, column 33, and the second",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }
}

#[test]
fn a_constraint_of_a_kind_its_type_can_not_have_is_an_error() {
    for (body, expected) in [
        (
            "T ::= IA5String (5)",
            "The constraint of 'T' in module 'M' has 5, which is not a value of IA5String",
        ),
        (
            "T ::= BOOLEAN (1)",
            "The constraint of 'T' in module 'M' has 1, which is not a value of BOOLEAN",
        ),
        (
            "T ::= REAL (TRUE)",
            "The constraint of 'T' in module 'M' has TRUE, which is not a value of REAL",
        ),
        (
            "T ::= NULL (5)",
            "The constraint of 'T' in module 'M' has 5, which is not a value of NULL",
        ),
        (
            "T ::= ENUMERATED { a, b } (1)",
            "The constraint of 'T' in module 'M' has 1, which is not a value of ENUMERATED",
        ),
        (
            "T ::= SEQUENCE { a INTEGER } (5)",
            "The constraint of 'T' in module 'M' has 5, which is not a value of SEQUENCE",
        ),
        (
            "T ::= IA5String (\"a\"..\"z\")",
            "The constraint of 'T' in module 'M' has a range of values, which a constraint of \
             IA5String can not have",
        ),
        (
            "T ::= IA5String (FROM (1..5))",
            "The constraint of 'T' in module 'M' has 1, which is not a value of IA5String",
        ),
        (
            "T ::= BOOLEAN (SIZE (1))",
            "The constraint of 'T' in module 'M' has SIZE, which a constraint of BOOLEAN can not \
             have",
        ),
        (
            "T ::= DATE (SIZE (10))",
            "The constraint of 'T' in module 'M' has SIZE, which a constraint of DATE can not have",
        ),
        (
            "T ::= EXTERNAL (SIZE (1))",
            "The constraint of 'T' in module 'M' has SIZE, which a constraint of EXTERNAL can not \
             have",
        ),
        (
            "T ::= INTEGER (1..5 ^ SIZE (4))",
            "The constraint of 'T' in module 'M' has SIZE, which a constraint of INTEGER can not \
             have",
        ),
        (
            "T ::= OCTET STRING (FROM (\"a\"))",
            "The constraint of 'T' in module 'M' has FROM, which a constraint of OCTET STRING can \
             not have",
        ),
        (
            "T ::= INTEGER (PATTERN \"a\")",
            "The constraint of 'T' in module 'M' has PATTERN, which a constraint of INTEGER can \
             not have",
        ),
        (
            "U ::= IA5String\nS ::= SEQUENCE { a U (TRUE) }",
            "The constraint of 'S.a' in module 'M' has TRUE, which is not a value of 'U' \
             (IA5String)",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }
}

#[test]
fn a_value_outside_a_constraint_told_in_full_is_an_error() {
    for (body, expected) in [
        (
            "S ::= SEQUENCE { a INTEGER (0..7) DEFAULT 9 }",
            "The default of 'S.a' in module 'M' is 9, which the constraints of its type, \
             INTEGER, do not permit",
        ),
        (
            "T ::= INTEGER (0..7)\nU ::= T (1..3)\nS ::= SEQUENCE { a U DEFAULT 5 }",
            "The default of 'S.a' in module 'M' is 5, which the constraints of its type, 'U' \
             (INTEGER), do not permit",
        ),
        (
            "S ::= SEQUENCE { a IA5String (SIZE (1..2)) DEFAULT \"abc\" }",
            "The default of 'S.a' in module 'M' is \"abc\", which has a size of 3, which the \
             constraints of its type, IA5String, do not permit",
        ),
        (
            "S ::= SEQUENCE { a OCTET STRING (SIZE (1)) DEFAULT '0102'H }",
            "The default of 'S.a' in module 'M' is '0102'H, which has a size of 2, which the \
             constraints of its type, OCTET STRING, do not permit",
        ),
        (
            "S ::= SEQUENCE { a BOOLEAN (TRUE) DEFAULT FALSE }",
            "The default of 'S.a' in module 'M' is FALSE, which the constraints of its type, \
             BOOLEAN, do not permit",
        ),
        (
            "x INTEGER (0..7) ::= 3\nS ::= SEQUENCE { a INTEGER (0..2) DEFAULT x }",
            "The default of 'S.a' in module 'M' is 'x' (3), which the constraints of its type, \
             INTEGER, do not permit",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }

    // A value outside the root of an extensible constraint, or of one
    // the compiler does not tell in full, may be of the type.
    for body in [
        "S ::= SEQUENCE { a INTEGER (0..7, ...) DEFAULT 9 }",
        "T ::= INTEGER (0..7, ...)\nS ::= SEQUENCE { a T DEFAULT 9 }",
        "S ::= SEQUENCE { a IA5String (SIZE (1..2, ...)) DEFAULT \"abc\" }",
        "S ::= SEQUENCE { a IA5String (SIZE (1..2) | FROM (\"a\")) DEFAULT \"aaa\" }",
        "S ::= SEQUENCE { a TeletexString (SIZE (1)) DEFAULT \"ab\" }",
    ] {
        compiles(body);
    }
}

#[test]
fn a_value_that_may_be_of_its_type_compiles() {
    for body in [
        // SIZE of the types that are strings.
        "W ::= ObjectDescriptor (SIZE (1..4))",
        // A real number of a REAL, and an integer, which is one too
        // (X.680 21.6).
        "r REAL ::= 1.5\ns REAL ::= 5\nt REAL ::= 0\nu REAL ::= -0.0\n\
         v REAL ::= { mantissa 1, base 2, exponent -3 }\nw REAL ::= PLUS-INFINITY",
        // A named number of the type, and a value by reference to a value
        // of a type with named numbers, which is judged by that type.
        "S ::= SEQUENCE { a INTEGER { one(1) } DEFAULT one }",
        "T ::= INTEGER { six(6) }\nvsix T ::= six\nS ::= SEQUENCE { a INTEGER DEFAULT vsix }",
        "T ::= INTEGER { a(1), b(2) }\nx T ::= b\nS ::= SEQUENCE { m T (0..5) DEFAULT x }",
        // Items, bits and strings.
        "E ::= ENUMERATED { a, b }\ne E ::= b\nS ::= SEQUENCE { m E DEFAULT e, n E DEFAULT a }",
        "S ::= SEQUENCE { a BIT STRING { x(0), y(1) } DEFAULT { x, y }, b BIT STRING DEFAULT \
         '0101'B, c BIT STRING DEFAULT 'F'H, d BIT STRING DEFAULT { } }",
        "S ::= SEQUENCE { a OCTET STRING DEFAULT ''H, b OCTET STRING (SIZE (1)) DEFAULT 'FF'H }",
        "S ::= SEQUENCE { a NumericString DEFAULT \"12 3\", b PrintableString DEFAULT \"A-z\", \
         c UTF8String DEFAULT \"\u{e9}\", d IA5String (SIZE (3)) DEFAULT \"abc\" }",
        "S ::= SEQUENCE { a VisibleString (\"a\" | \"b\") DEFAULT \"b\" }",
        "S ::= SEQUENCE { a GeneralizedTime DEFAULT \"20200101000000Z\" }",
        "S ::= SEQUENCE { a NULL DEFAULT NULL }",
        "N ::= NULL\nS ::= SEQUENCE { a N DEFAULT NULL }",
        "id OBJECT IDENTIFIER ::= { iso standard 8571 }\n\
         id2 OBJECT IDENTIFIER ::= { id 2 }\nid3 OBJECT IDENTIFIER ::= { 1 3 6 }",
        // Values in braces, with what is in them.
        "T ::= SEQUENCE { x INTEGER, y BOOLEAN OPTIONAL, z INTEGER DEFAULT 1, ..., w INTEGER }\n\
         S ::= SEQUENCE { a T DEFAULT { x 1 } }\nt T ::= { x 2, y TRUE }",
        "T ::= SEQUENCE { x INTEGER }\nU ::= SEQUENCE { COMPONENTS OF T, y INTEGER }\n\
         u U ::= { x 1, y 2 }",
        "T ::= CHOICE { x INTEGER, ..., [[ y BOOLEAN ]] }\nt T ::= y : TRUE",
        "S ::= SEQUENCE { a SEQUENCE (SIZE (2)) OF INTEGER DEFAULT { 1, 2 } }",
        // A value by reference to a value of another type of the same
        // kind.
        "x INTEGER (0..9) ::= 3\nS ::= SEQUENCE { a INTEGER (0..5) DEFAULT x }",
        "x IA5String ::= \"ab\"\nS ::= SEQUENCE { a VisibleString DEFAULT x }",
        // An OBJECT IDENTIFIER of two components, the first a name, in
        // another value, where it is read as `{ name value }` of a
        // SEQUENCE is (X.680 32.3): in a SEQUENCE, a SEQUENCE OF, a CHOICE,
        // a DEFAULT and a setting.
        "id-a OBJECT IDENTIFIER ::= { 1 2 }\nS ::= SEQUENCE { algorithm OBJECT IDENTIFIER }\n\
         s S ::= { algorithm { id-a 3 } }\nT ::= SEQUENCE { alg S DEFAULT { algorithm { id-a 3 } } }",
        "P ::= SEQUENCE OF OBJECT IDENTIFIER\np P ::= { { iso 3 }, { 1 2 3 } }",
        "C ::= CHOICE { o OBJECT IDENTIFIER, n NULL }\nc C ::= o : { iso 3 }",
        "S ::= SEQUENCE { algorithm OBJECT IDENTIFIER }\nC ::= CLASS { &ai S }\n\
         o C ::= { &ai { algorithm { iso 3 } } }",
    ] {
        compiles(body);
    }

    // An open type takes any value, but one not given with its type, as
    // `T : v`, is no value the runtimes can hold as the bytes of its
    // encoding, which is told.
    assert_eq!(
        warning_of("C ::= CLASS { &Type }\nS ::= SEQUENCE { a C.&Type DEFAULT 5 }"),
        "The default of 'S.a' in module 'M' is not read: it is a value of an open type that is \
         not given with its type, as T : v; it is compiled as a default of a value the runtimes \
         do not know, which may be left out and is then not in the value decoded"
    );
}

#[test]
fn what_the_compiler_can_not_follow_is_not_judged() {
    for body in [
        // A dummy parameter, which may be any type or value.
        "P {X} ::= SEQUENCE { a X DEFAULT 1.5 }\nQ ::= P {REAL}",
        "P {INTEGER: v} ::= SEQUENCE { a INTEGER DEFAULT v }\nv BOOLEAN ::= TRUE\nQ ::= P {5}",
        // A type given actual parameters.
        "P {X} ::= SEQUENCE { a X }\nx P {INTEGER} ::= { a 5 }",
    ] {
        assert!(compile(&module(body)).is_ok(), "{body}");
    }
}

/// The numbers of the items of the enumeration `T` of `body`, as the
/// syntax tree has them, in order, with `...` for the extension marker.
fn items_of(body: &str) -> Vec<String> {
    let tree = asnkit_compiler::parse(&module(body)).unwrap();
    let types = tree["modules"][0]["types"].as_array().unwrap();
    let t = types.iter().find(|t| t["name"] == "T").unwrap();

    t["type"]["values"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| match item["kind"].as_str().unwrap() {
            "ExtensionMarker" => "...".to_string(),
            _ => match &item["number"] {
                serde_json::Value::Number(number) => format!("{}({number})", item["name"]),
                other => format!("{}({})", item["name"], other["name"]),
            },
        })
        .map(|item| item.replace('"', ""))
        .collect()
}

/// The items of an enumeration that have no number take, in the root,
/// the smallest numbers from 0 that no item of the root is written with
/// (X.680 20.3), and after the extension marker the smallest that no
/// item of the root has and that is greater than those before it there
/// (20.6), however the numbers of the others are written. Those by
/// reference were not counted, as the parser numbered the items before
/// it knew the values: `ENUMERATED { a(zero), b }` had two items of 0.
#[test]
fn the_items_of_an_enumeration_are_numbered_with_the_numbers_by_reference() {
    let values = "zero INTEGER ::= zero2\nzero2 INTEGER ::= 0\none INTEGER ::= 1\n\
                  three INTEGER ::= 3\nfive INTEGER ::= 5\n";

    for (body, expected) in [
        // The examples of X.680 20.5 and 20.6 that are valid.
        (
            "T ::= ENUMERATED { a, b(3), ..., c(1) }",
            "a(0) b(3) ... c(1)",
        ),
        ("T ::= ENUMERATED { a, b, ..., c(2) }", "a(0) b(1) ... c(2)"),
        ("T ::= ENUMERATED { a, b, ..., c }", "a(0) b(1) ... c(2)"),
        (
            "T ::= ENUMERATED { a, b, c(0), ..., d }",
            "a(1) b(2) c(0) ... d(3)",
        ),
        (
            "T ::= ENUMERATED { a, b, ..., c(3), d }",
            "a(0) b(1) ... c(3) d(4)",
        ),
        (
            "T ::= ENUMERATED { a, z(25), ..., d }",
            "a(0) z(25) ... d(1)",
        ),
        // An item after the marker skips the numbers of the root, where
        // it was refused as taking one of them.
        (
            "T ::= ENUMERATED { a, b(2), ..., c, d }",
            "a(0) b(2) ... c(1) d(3)",
        ),
        // By reference, through a value that names another.
        ("T ::= ENUMERATED { a(zero), b }", "a(zero) b(1)"),
        ("T ::= ENUMERATED { a, b(one), c }", "a(0) b(one) c(2)"),
        (
            "T ::= ENUMERATED { a, b(one), ..., c, d(five), e }",
            "a(0) b(one) ... c(2) d(five) e(6)",
        ),
        (
            "T ::= ENUMERATED { a, ..., b(three), c }",
            "a(0) ... b(three) c(4)",
        ),
    ] {
        let body = format!("{values}{body}");

        assert_eq!(items_of(&body).join(" "), expected, "{body}");
        compiles(&body);
    }

    // What is compiled has the numbers, of values that name others too,
    // where it had the name of the value the first named, which a runtime
    // can not load.
    let compiled = compile(&module(&format!(
        "{values}T ::= ENUMERATED {{ a(zero), b }}\nU ::= INTEGER {{ z(zero) }}"
    )))
    .unwrap()
    .to_string();

    assert!(
        compiled.contains(r#"[7,"a",0],[7,"b",1]"#) && compiled.contains(r#"[7,"z",0]"#),
        "{compiled}"
    );

    // Of a value of another module, and in a type in a type.
    let input = Input::String(
        "M DEFINITIONS ::= BEGIN\nIMPORTS zero FROM N;\n\
         T ::= SEQUENCE { f ENUMERATED { x(zero), y } }\nEND\n\
         N DEFINITIONS ::= BEGIN\nzero INTEGER ::= 0\nEND\n"
            .to_string(),
    );
    let tree = asnkit_compiler::parse(&input).unwrap();

    assert_eq!(
        tree["modules"][0]["types"][0]["type"]["members"][0]["type"]["values"][1]["number"],
        1
    );
    assert!(compile(&input).is_ok());
}

/// Each enumeration is numbered by itself, whatever others look like:
/// one with the same items, numbered by reference to other values, was
/// given the numbers of the first of its shape, in silence, as
/// `ENUMERATED { a, c(five) }` the numbers of `ENUMERATED { a, c(zero) }`,
/// and refused when they made two items of one number.
#[test]
fn an_enumeration_is_numbered_by_itself_and_not_by_one_of_its_shape() {
    // The values named, by their names: 0, 1 and 5 in turn, in M and N.
    let number = |k: usize| [0, 1, 5][k % 3];
    let mut m = String::from(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nIMPORTS w0, w1, w2, w3, w4, w5 FROM N;\n\
         C ::= CLASS { &e ENUMERATED { a, c(v0) }, &T OPTIONAL }\n",
    );
    let mut n = String::from("N DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n");
    let count = 30;

    for k in 0..count {
        m += &format!("v{k} INTEGER ::= {}\n", number(k));
    }

    for k in 0..6 {
        n += &format!(
            "w{k} INTEGER ::= {}\nN{k} ::= ENUMERATED {{ a, c(w{k}) }}\n",
            number(k)
        );
    }

    // Each form a type is written in, with an enumeration of the same
    // items named by a value of its own.
    let forms = [
        "T{k} ::= ENUMERATED { a, c(V) }",
        "S{k} ::= SEQUENCE { s ENUMERATED { a, c(V) } DEFAULT a,\n\
         o SEQUENCE OF ENUMERATED { a, c(V) } }",
        "x{k} ENUMERATED { a, c(V) } ::= a",
        "K{k} ::= CLASS { &e ENUMERATED { a, c(V) } }",
        "o{k} C ::= { &e a, &T ENUMERATED { a, c(V) } }",
        "Os{k} C ::= { { &e a, &T ENUMERATED { a, c(V) } } }",
        "P{k} {X} ::= SEQUENCE { p ENUMERATED { a, c(V) }, x X }",
        "I{k} ::= P{k} {BOOLEAN}",
    ];

    for k in 0..count {
        for (f, form) in forms.iter().enumerate() {
            // Values of M and of N, each named once in each form.
            let reference = match (k + f) % 5 {
                4 => format!("w{}", (k + f) % 6),
                _ => format!("v{}", (k * 7 + f) % count),
            };
            m += &form.replace("{k}", &k.to_string()).replace("V", &reference);
            m.push('\n');
        }
    }

    let input = Input::String(format!("{m}END\n{n}END\n"));
    let value = |name: &str| -> i64 {
        let k: usize = name[1..].parse().unwrap();

        number(k)
    };

    // The syntax tree: an item `a` is 1 where `c` names 0, and 0 where it
    // names another.
    let tree = asnkit_compiler::parse(&input).unwrap();
    let mut found = 0;
    let mut stack = vec![&tree];

    while let Some(node) = stack.pop() {
        match node {
            serde_json::Value::Array(items) => stack.extend(items),
            serde_json::Value::Object(fields) => {
                if fields.get("kind").and_then(|kind| kind.as_str()) == Some("EnumeratedType") {
                    let items = fields["values"].as_array().unwrap();
                    let c = items[1]["number"]["name"].as_str().unwrap();
                    let a = items[0]["number"].as_i64().unwrap();

                    assert_eq!(
                        a,
                        i64::from(value(c) == 0),
                        "a of an enumeration with c({c})"
                    );
                    found += 1;
                }

                stack.extend(fields.values());
            }
            _ => {}
        }
    }

    // Every one written is in the tree, but in the types of value
    // assignments, which it has the names of only: of `C`, of `N`, two of
    // `S{k}`, and one of each other form but `x{k}` and `I{k}`.
    assert_eq!(found, 1 + 6 + count * (forms.len() - 1), "{tree}");

    // What is compiled: no two items of one number, and each `a` as above.
    let compiled = compile_to_asni_with_warnings(&input, &CompileOptions::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let json = compile(&input).unwrap().to_string();
    let pattern = r#"[7,"a","#;
    let mut compiled_found = 0;

    for (at, _) in json.match_indices(pattern) {
        let rest = &json[at + pattern.len()..];
        let (a, rest) = rest.split_once("],[7,\"c\",").unwrap();
        let c = rest.split(']').next().unwrap();

        assert_eq!(a, if c == "0" { "1" } else { "0" }, "a({a}) with c({c})");
        compiled_found += 1;
    }

    assert!(compiled_found >= 6 + 3 * count, "{compiled_found}: {json}");
    assert!(compiled.warnings.is_empty(), "{:?}", compiled.warnings);
}

/// No two items of an enumeration have the same number (X.680 20.2,
/// 20.5), however each is written, and after the extension marker each
/// is greater than those before it there (20.4).
#[test]
fn items_of_an_enumeration_with_the_same_number_or_out_of_order_are_an_error() {
    let values = "zero INTEGER ::= 0\nthree INTEGER ::= 3\nfive INTEGER ::= 5\n";

    for (body, expected) in [
        // The examples of X.680 20.5 that are not valid.
        (
            "T ::= ENUMERATED { a, b, ..., c(0) }",
            "Duplicated ENUMERATED number 0 at line 5.",
        ),
        (
            "T ::= ENUMERATED { a, b, ..., c, d(2) }",
            "Duplicated ENUMERATED number 2 at line 5.",
        ),
        (
            "T ::= ENUMERATED { a, ..., c(5), d(3) }",
            "ENUMERATED number 3 at line 5 is not greater than 5, which is before it after the \
             extension marker.",
        ),
    ] {
        let error = compile(&module(&format!("{values}{body}"))).unwrap_err();

        assert_eq!(error.message, expected, "{body}");
    }

    for (body, expected) in [
        (
            "T ::= ENUMERATED { a(zero), b(0) }",
            "Type 'T' in module 'M' has the number 0 for two items, 'a' and 'b', where each has \
             a number of its own, the first at line 5, column 20, and the second",
        ),
        (
            "T ::= ENUMERATED { a, b, ..., c, d(zero) }",
            "Type 'T' in module 'M' has the number 0 for two items, 'a' and 'd', where each has \
             a number of its own, the first at line 5, column 20, and the second",
        ),
        (
            "T ::= ENUMERATED { a, ..., c(five), d(three) }",
            "Type 'T' in module 'M' has the number 3 for item 'd' after the extension marker, \
             which is not greater than 5 of 'c' before it there",
        ),
    ] {
        assert_eq!(error_of(&format!("{values}{body}")), expected, "{body}");
    }
}

/// Which forms of constraint each type may have, as Tables 11 and 12 of
/// X.680 51.1 (02/2021) tell, form by form and type by type: a form a
/// type may not have is refused with an error that says so, and one it
/// may have is not. A range of the time types is a duration range, a
/// time point range or a recurrence range (51.11 to 51.13); of a
/// restricted character string type, it is only in its FROM (51.4.2).
#[test]
fn the_forms_of_constraint_of_each_type_are_those_of_x680_51() {
    // Of each type: a single value, and the forms it may have, in the
    // order of the columns of Table 11: S contained subtype, R value
    // range, Z size, F permitted alphabet, I inner subtyping, P pattern.
    let types: [(&str, &str, &str); 24] = [
        ("BOOLEAN", "TRUE", "S"),
        ("INTEGER", "1", "SR"),
        ("ENUMERATED { a, b }", "a", "S"),
        ("REAL", "1.5", "SRI"),
        ("BIT STRING", "'01'B", "SZ"),
        ("OCTET STRING", "'01'H", "SZ"),
        ("NULL", "NULL", "S"),
        ("OBJECT IDENTIFIER", "{ 1 2 }", "S"),
        ("IA5String", "\"a\"", "SZFP"),
        ("TeletexString", "\"a\"", "SZFP"),
        ("UTCTime", "\"0101010000Z\"", "S"),
        ("GeneralizedTime", "\"20010101000000Z\"", "S"),
        ("ObjectDescriptor", "\"a\"", "SZF"),
        ("DATE", "\"2000-01-01\"", "SR"),
        ("TIME-OF-DAY", "\"00:00:00\"", "SR"),
        ("DATE-TIME", "\"2000-01-01T00:00:00\"", "SR"),
        ("DURATION", "\"PT1S\"", "SRI"),
        ("SEQUENCE { a INTEGER }", "{ a 1 }", "SI"),
        ("SET { a INTEGER }", "{ a 1 }", "SI"),
        ("CHOICE { a INTEGER }", "a : 1", "SI"),
        ("SEQUENCE OF INTEGER", "{ 1 }", "SZI"),
        ("SET OF INTEGER", "{ 1 }", "SZI"),
        ("EXTERNAL", "", "I"),
        ("CHARACTER STRING", "", "ZI"),
    ];
    // Each form, as its column, and a constraint of it.
    let forms: [(char, &str, &str); 6] = [
        ('S', "a contained subtype", "(INCLUDES B)"),
        ('R', "a range of values", "(1..2)"),
        ('Z', "SIZE", "(SIZE (1))"),
        ('F', "FROM", "(FROM (\"a\"))"),
        ('I', "WITH COMPONENTS", "(WITH COMPONENTS { ..., a (1) })"),
        ('P', "PATTERN", "(PATTERN \"a\")"),
    ];

    for (type_, value, columns) in types {
        // A single value, which every type of the table has; one in
        // braces is not read in a constraint, which is told.
        if !value.is_empty() {
            let body = format!("B ::= {type_}\nT ::= B ({value})");

            assert!(compile(&module(&body)).is_ok(), "{body}");
        }

        for (column, name, constraint) in forms {
            // The types of one inner type have WITH COMPONENT.
            let (name, constraint) = match (column, type_.contains(" OF ")) {
                ('I', true) => ("WITH COMPONENT", "(WITH COMPONENT (1))"),
                _ => (name, constraint),
            };
            let body = format!("B ::= {type_}\nT ::= B {constraint}");
            let refused = format!(
                "which a constraint of 'B' ({}) can not have",
                base_name(type_)
            );

            match compile(&module(&body)) {
                Err(error) if error.message.contains(&refused) => {
                    assert!(!columns.contains(column), "{body}: {error}");
                    assert!(
                        error.message.contains(&format!("has {name}")),
                        "{body}: {error}"
                    );
                }
                other => assert!(
                    columns.contains(column),
                    "{body}: {name} is refused by Table 11 or 12, and is {other:?}"
                ),
            }
        }
    }

    // A range in the FROM of the seven types of note a) of Table 11, and
    // not of the others.
    compiles("T ::= IA5String (FROM (\"a\"..\"z\"))");
    compiles("T ::= UTF8String (FROM (\"a\"..\"z\"))");
    assert_eq!(
        error_of("T ::= TeletexString (FROM (\"a\"..\"z\"))"),
        "The constraint of 'T' in module 'M' has a range of values in FROM, which a constraint \
         of TeletexString can not have"
    );
    // The time point ranges of the examples of X.680 51.12.
    compiles(
        "T ::= TIME-OF-DAY (\"00:00:00\"..\"09:00:00\")\nD ::= DATE (\"2000-01-01\"..\"2020-12-31\")",
    );

    // An ObjectDescriptor has no range in its FROM, which compiled.
    assert_eq!(
        error_of("V ::= ObjectDescriptor (FROM (\"a\"..\"z\"))"),
        "The constraint of 'V' in module 'M' has a range of values in FROM, which a constraint \
         of ObjectDescriptor can not have"
    );
    compiles("V ::= ObjectDescriptor (FROM (\"a\" | \"b\"))");

    // The bounds of a range of a time type or of a REAL are values of it,
    // where a range of integers of a DATE, or TRUE of a REAL, compiled.
    assert_eq!(
        error_of("D ::= DATE (1..2)"),
        "The constraint of 'D' in module 'M' has 1, which is not a value of DATE"
    );
    assert_eq!(
        error_of("R ::= REAL (0..TRUE)"),
        "The constraint of 'R' in module 'M' has TRUE, which is not a value of REAL"
    );

    // An open type, the type of a type field of a class, has a type
    // constraint alone; each other form compiled. Directly, and by
    // reference.
    let class = "C ::= CLASS { &id INTEGER, &T }\nB2 ::= INTEGER\nB ::= C.&T\n";

    compiles(&format!(
        "{class}T ::= B (B2)\nS ::= SEQUENCE {{ t C.&T (B2) }}"
    ));

    for (constraint, form) in [
        ("(INCLUDES B2)", "a contained subtype"),
        ("(1..2)", "a range of values"),
        ("(5)", "a single value"),
        ("(SIZE (1))", "SIZE"),
        ("(FROM (\"a\"))", "FROM"),
        ("(WITH COMPONENTS { ..., a (1) })", "WITH COMPONENTS"),
        ("(PATTERN \"a\")", "PATTERN"),
    ] {
        for (body, path) in [
            (format!("{class}T ::= B {constraint}"), "T"),
            (
                format!("{class}S ::= SEQUENCE {{ t C.&T {constraint} }}"),
                "S.t",
            ),
        ] {
            assert_eq!(
                error_of(&body),
                format!(
                    "The constraint of '{path}' in module 'M' has {form}, which a constraint of an \
                     open type can not have, but a type alone (X.680 51.6, Table 11)"
                ),
                "{body}"
            );
        }
    }

    // The type of a field of values is its own, with its single values,
    // contained subtypes, and ranges of its INTEGER, of which X.680 is
    // not clear, and is not refused.
    compiles(&format!(
        "{class}I ::= C.&id (1)\nJ ::= C.&id (1..2)\nK ::= C.&id (B2)"
    ));
}

/// An actual parameter given for a dummy value is a value of its governor
/// (X.683 9.2, 9.3), of the type given for it if it is a dummy too: one
/// that was not compiled.
#[test]
fn an_actual_parameter_is_a_value_of_its_governor() {
    let types = "Q {INTEGER (0..5):d} ::= SEQUENCE { a INTEGER DEFAULT d }\n\
                 B {BOOLEAN:d} ::= SEQUENCE { a BOOLEAN DEFAULT d }\n\
                 G {T, T:d} ::= SEQUENCE { a T DEFAULT d }\n";

    for (given, expected) in [
        (
            "C ::= Q {9}",
            "Actual parameter 1 of 'Q' in type 'C' in module 'M' is 9, which the constraints of \
             its type, INTEGER, do not permit",
        ),
        (
            "C ::= B {5}",
            "Actual parameter 1 of 'B' in type 'C' in module 'M' is 5, which is not a value of \
             BOOLEAN",
        ),
        (
            "C ::= G {IA5String (SIZE (1)), \"ab\"}",
            "Actual parameter 2 of 'G' in type 'C' in module 'M' is \"ab\", which has a size of \
             2, which the constraints of its type, IA5String, do not permit",
        ),
        (
            "C ::= SEQUENCE { c Q {7} }",
            "Actual parameter 1 of 'Q' in type 'C' in module 'M' is 7, which the constraints of \
             its type, INTEGER, do not permit",
        ),
    ] {
        assert_eq!(error_of(&format!("{types}{given}")), expected, "{given}");
    }

    compiles(&format!(
        "{types}C ::= Q {{3}}\nD ::= B {{TRUE}}\nE ::= G {{IA5String (SIZE (1)), \"a\"}}\n\
         five INTEGER ::= 5\nF ::= Q {{five}}"
    ));
}

/// The name of a built-in type as a message tells it.
fn base_name(type_: &str) -> &str {
    match type_.split_once(' ') {
        Some(("SEQUENCE", rest)) if rest.starts_with("OF") => "SEQUENCE OF",
        Some(("SET", rest)) if rest.starts_with("OF") => "SET OF",
        Some((first, _)) if ["SEQUENCE", "SET", "CHOICE", "ENUMERATED"].contains(&first) => first,
        _ => type_,
    }
}

/// What a type given actual parameters is with them is checked, as any
/// type is: the error names the place of the value, and the types given
/// the parameters and where. Nothing was checked after the parameters
/// were given, and `BOOLEAN DEFAULT 5` was written to the `.asni` file.
#[test]
fn a_type_given_actual_parameters_is_checked_as_it_is_with_them() {
    for (body, expected) in [
        (
            "P {T} ::= SEQUENCE { a T DEFAULT 5 }\nX ::= P {BOOLEAN}",
            "The default of 'X.a' in module 'M' is 5, which is not a value of BOOLEAN, at line 2, \
             column 22, of 'P' given actual parameters in 'X', at line 3, column 1.",
        ),
        (
            "Q {INTEGER:max} ::= INTEGER (0..max)\nI2 ::= Q {7}\nS ::= SEQUENCE { o I2 DEFAULT 9 }",
            "The default of 'S.o' in module 'M' is 9, which the constraints of its type, 'I2' \
             (INTEGER), do not permit, at line 4, column 18.",
        ),
        (
            "Q {INTEGER:max} ::= INTEGER (0..max)\nx Q {7} ::= 99",
            "Value 'x' in module 'M' is 99, which the constraints of its type, INTEGER, do not \
             permit, at line 3, column 1, of 'Q' given actual parameters.",
        ),
    ] {
        assert_eq!(
            compile(&module(body)).unwrap_err().message,
            expected,
            "{body}"
        );
    }

    compiles("P {T} ::= SEQUENCE { a T DEFAULT 5 }\nX ::= P {INTEGER}");
    compiles("Q {INTEGER:max} ::= INTEGER (0..max)\nx Q {7} ::= 7");
}

/// What the parser did not read, and passed on as an `UnsupportedValue`,
/// is judged as it is written where that tells: `NULL`, and the
/// components of an OBJECT IDENTIFIER. The names of an OBJECT IDENTIFIER
/// are looked up (X.680 32.3 to 32.7).
#[test]
fn an_object_identifier_and_null_are_judged_as_written() {
    for (body, expected) in [
        (
            "S ::= SEQUENCE { a INTEGER DEFAULT NULL }",
            "The default of 'S.a' in module 'M' is NULL, which is not a value of INTEGER",
        ),
        (
            "S ::= SEQUENCE { a OBJECT IDENTIFIER DEFAULT { 1 -2 } }",
            "The default of 'S.a' in module 'M' is { 1 -2 }, which has -2, which is not the \
             number of an arc, of OBJECT IDENTIFIER",
        ),
        (
            "S ::= SEQUENCE { a OBJECT IDENTIFIER DEFAULT { 1 2.5 } }",
            "The default of 'S.a' in module 'M' is { 1 2.5 }, which has 2.5, which is not the \
             number of an arc, of OBJECT IDENTIFIER",
        ),
        (
            "x OBJECT IDENTIFIER ::= { }",
            "Value 'x' in module 'M' is { }, which has no component, which a value of OBJECT \
             IDENTIFIER has",
        ),
        (
            "b BOOLEAN ::= TRUE\nx OBJECT IDENTIFIER ::= { 1 2 b }",
            "Value 'x' in module 'M' is { 1 2 b }, which has 'b', which is a value of BOOLEAN, not \
             the number of an arc, of OBJECT IDENTIFIER",
        ),
        (
            "x OBJECT IDENTIFIER ::= { 1 2 nothing }",
            "Value 'x' in module 'M' is { 1 2 nothing }, which has 'nothing', which names no \
             value, and is not a name that X.660 gives an arc beneath { 1 2 } (X.680 32.7), of \
             OBJECT IDENTIFIER",
        ),
        (
            "x OBJECT IDENTIFIER ::= { nothing 2 }",
            "Value 'x' in module 'M' is { nothing 2 }, which has 'nothing', which names no value, \
             and is not a name that X.660 gives an arc at the root (X.680 32.7), of OBJECT \
             IDENTIFIER",
        ),
        (
            "n INTEGER ::= -1\nx OBJECT IDENTIFIER ::= { 1 2 n }",
            "Value 'x' in module 'M' is { 1 2 n }, which has 'n' (-1), which is not the number of \
             an arc, of OBJECT IDENTIFIER",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }

    compiles(
        "id-a OBJECT IDENTIFIER ::= { 1 2 }\nn INTEGER ::= 5\n\
         a OBJECT IDENTIFIER ::= { id-a 3 n }\nb OBJECT IDENTIFIER ::= { itu-t recommendation x 680 }\n\
         c OBJECT IDENTIFIER ::= { iso standard 8571 application-context(1) }\n\
         d OBJECT IDENTIFIER ::= { joint-iso-itu-t ds(5) module(1) }",
    );
}

/// A name alone in an OBJECT IDENTIFIER, a "NameForm", is a name X.660
/// gives the arc it is, beneath the arcs before it (X.680 32.7, X.660
/// A.2 to A.5), or names a value; the arcs of a value of the module that
/// comes first are those before the others. Where the arcs are known,
/// there are two at least, three arcs at the root and forty under the
/// first two (X.660 7.6, X.680 32.11). A value in itself through its
/// first component is defined by itself, as one by reference is. Each
/// of these compiled, and a text as a component was not read.
#[test]
fn an_object_identifier_names_its_arcs_as_x660_names_them() {
    for (body, expected) in [
        (
            "a OBJECT IDENTIFIER ::= { iso foo 3 }",
            "Value 'a' in module 'M' is { iso foo 3 }, which has 'foo', which names no value, and \
             is not a name that X.660 gives an arc beneath { 1 } (X.680 32.7), of OBJECT \
             IDENTIFIER",
        ),
        (
            "a OBJECT IDENTIFIER ::= { joint-iso-itu-t ds 5 }",
            "Value 'a' in module 'M' is { joint-iso-itu-t ds 5 }, which has 'ds', which names no \
             value, and is not a name that X.660 gives an arc beneath { 2 } (X.680 32.7), of \
             OBJECT IDENTIFIER",
        ),
        (
            "a OBJECT IDENTIFIER ::= { standard 5 }",
            "Value 'a' in module 'M' is { standard 5 }, which has 'standard', which names no \
             value, and is not a name that X.660 gives an arc at the root (X.680 32.7), of OBJECT \
             IDENTIFIER",
        ),
        (
            "a OBJECT IDENTIFIER ::= { iso recommendation 5 }",
            "Value 'a' in module 'M' is { iso recommendation 5 }, which has 'recommendation', \
             which names no value, and is not a name that X.660 gives an arc beneath { 1 } (X.680 \
             32.7), of OBJECT IDENTIFIER",
        ),
        // Of A.3.2, not to be named alone.
        (
            "a OBJECT IDENTIFIER ::= { itu-t data 9 }",
            "Value 'a' in module 'M' is { itu-t data 9 }, which has 'data', which names no value, \
             and is not a name that X.660 gives an arc beneath { 0 } (X.680 32.7), of OBJECT \
             IDENTIFIER",
        ),
        (
            "p OBJECT IDENTIFIER ::= { iso standard }\na OBJECT IDENTIFIER ::= { p x 5 }",
            "Value 'a' in module 'M' is { p x 5 }, which has 'x', which names no value, and is \
             not a name that X.660 gives an arc beneath { 1 0 } (X.680 32.7), of OBJECT \
             IDENTIFIER",
        ),
        (
            "a OBJECT IDENTIFIER ::= { a 1 }",
            "Value 'a' in module 'M' is defined by itself, and is not a value",
        ),
        (
            "a OBJECT IDENTIFIER ::= { b 1 }\nb OBJECT IDENTIFIER ::= { a 1 }",
            "Value 'a' in module 'M' is 'b', which is defined by itself, through 'a', and is not a \
             value",
        ),
        (
            "a OBJECT IDENTIFIER ::= { 3 1 }",
            "Value 'a' in module 'M' is { 3 1 }, which has 3 for its first arc, where X.660 has \
             three arcs at the root, 0 to 2 (X.660 7.6)",
        ),
        (
            "a OBJECT IDENTIFIER ::= { 1 40 }",
            "Value 'a' in module 'M' is { 1 40 }, which has 40 for its second arc, where X.660 has \
             forty arcs under 1, 0 to 39 (X.660 7.6)",
        ),
        (
            "a OBJECT IDENTIFIER ::= { 1 }",
            "Value 'a' in module 'M' is { 1 }, which has one arc, where a value of OBJECT \
             IDENTIFIER has two at least (X.680 32.11, X.660)",
        ),
        (
            "a OBJECT IDENTIFIER ::= { iso }",
            "Value 'a' in module 'M' is { iso }, which has one arc, where a value of OBJECT \
             IDENTIFIER has two at least (X.680 32.11, X.660)",
        ),
        (
            "S ::= SEQUENCE { o OBJECT IDENTIFIER DEFAULT { 1 2 \"three\" } }",
            "The default of 'S.o' in module 'M' is { 1, 2, \"three\" }, which has \"three\", which \
             is not the number of an arc, of OBJECT IDENTIFIER",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }

    compiles(
        "id-a OBJECT IDENTIFIER ::= { 1 2 }\nn INTEGER ::= 5\n\
         a OBJECT IDENTIFIER ::= { id-a 3 n }\nb OBJECT IDENTIFIER ::= { itu-t recommendation x 680 }\n\
         c OBJECT IDENTIFIER ::= { iso standard 8571 application-context(1) }\n\
         d OBJECT IDENTIFIER ::= { joint-iso-itu-t ds(5) module(1) }\n\
         e OBJECT IDENTIFIER ::= { ccitt question 5 }\nf OBJECT IDENTIFIER ::= { 2 40 }\n\
         g OBJECT IDENTIFIER ::= { joint-iso-ccitt registration-procedures module 3 }\n\
         h OBJECT IDENTIFIER ::= { iso member-body 250 }\ni OBJECT IDENTIFIER ::= { 0 39 }\n\
         p OBJECT IDENTIFIER ::= { itu-t recommendation }\nj OBJECT IDENTIFIER ::= { p q 1248 }\n\
         k OBJECT IDENTIFIER ::= { c 2 }\nl OBJECT IDENTIFIER ::= { id-a }",
    );

    // A name of X.660 is the arc before a value of that name (32.8).
    compiles("standard BOOLEAN ::= TRUE\na OBJECT IDENTIFIER ::= { iso standard 1 }");

    // A way of 3000 values that each come first in the next is followed
    // once, and not one in another, and one that comes back is defined by
    // itself; a value wrong at its end is told of it, and of those it is
    // in, by their arcs.
    let way = |last: &str| -> String {
        (0..3000)
            .map(|at| format!("o{at} OBJECT IDENTIFIER ::= {{ o{} 5 }}\n", at + 1))
            .collect::<String>()
            + &format!("o3000 OBJECT IDENTIFIER ::= {last}")
    };

    compiles(&way("{ iso standard 8571 }"));
    assert!(error_of(&way("{ o0 1 }")).starts_with(
        "Value 'o0' in module 'M' is 'o3000', which is defined by itself, through 'o0'"
    ));
    assert_eq!(
        error_of(&way("{ 1 40 }")),
        "Value 'o0' in module 'M' is { o1 5 }, which has 40 for its second arc, where X.660 has \
         forty arcs under 1, 0 to 39 (X.660 7.6)"
    );
}

/// A value of a restricted character string type in braces is a list of
/// strings, quadruples, tuples and values of the type, a quadruple of a
/// group less than 128 and of a plane, a row and a cell less than 256, or
/// a tuple, of an IA5String, of a column of 0 to 7 and a row of 0 to 15
/// (X.680 41.8, 41.11, 41.12, 41.14). What is in braces was not looked
/// into.
#[test]
fn a_character_string_in_braces_is_looked_into() {
    for (body, expected) in [
        (
            "S ::= SEQUENCE { a IA5String DEFAULT { \"a\", TRUE } }",
            "The default of 'S.a' in module 'M' is { \"a\", TRUE }, which has TRUE, which is not a \
             string, a quadruple, a tuple or a value of IA5String",
        ),
        (
            "S ::= SEQUENCE { a IA5String DEFAULT { 9, 99 } }",
            "The default of 'S.a' in module 'M' is { 9 99 }, which is not a tuple of a column of 0 \
             to 7 and a row of 0 to 15",
        ),
        (
            "S ::= SEQUENCE { a BMPString DEFAULT { 4, 1 } }",
            "The default of 'S.a' in module 'M' is { 4 1 }, which is not a tuple, which only an \
             IA5String has, not BMPString",
        ),
        (
            "S ::= SEQUENCE { a UTF8String DEFAULT { 0, 0, 0, 256 } }",
            "The default of 'S.a' in module 'M' is { 0 0 0 256 }, which is not a quadruple of a \
             group less than 128 and of a plane, a row and a cell less than 256",
        ),
        (
            "n INTEGER ::= 5\nS ::= SEQUENCE { a IA5String DEFAULT { \"a\", n } }",
            "The default of 'S.a' in module 'M' is { \"a\", n }, which has 'n', which is a value of \
             INTEGER, not of IA5String",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }

    compiles(
        "s IA5String ::= \"b\"\nT ::= SEQUENCE { a IA5String DEFAULT { \"a\", s, { 4, 1 } }, \
         b UTF8String DEFAULT { 0, 0, 0, 65 }, c IA5String DEFAULT { 4, 1 } }",
    );
}

/// Of a REAL, the names of its components name values (X.680 21.5), and a
/// value outside a range of numbers that is told in full is not of it.
/// Of an INTEGER or a SIZE, a bound by reference is an INTEGER (51.4.2,
/// 51.5.3): `r REAL ::= 2` was taken for one.
#[test]
fn reals_and_bounds_are_of_their_types() {
    for (body, expected) in [
        (
            "x REAL ::= { mantissa nothing, base 2, exponent 0 }",
            "Value 'x' in module 'M' is { mantissa nothing, base 2, exponent 0 }, which has \
             'nothing' for 'mantissa', which names no value",
        ),
        (
            "S ::= SEQUENCE { a REAL (0..1) DEFAULT 5 }",
            "The default of 'S.a' in module 'M' is 5, which the constraints of its type, REAL, do \
             not permit",
        ),
        (
            "S ::= SEQUENCE { a REAL (0<..1) DEFAULT 0 }",
            "The default of 'S.a' in module 'M' is 0, which the constraints of its type, REAL, do \
             not permit",
        ),
        // Minus zero is less than plus zero, and NOT-A-NUMBER greater than
        // PLUS-INFINITY (X.680 51.4.2 NOTE).
        (
            "S ::= SEQUENCE { a REAL (0..10) DEFAULT -0 }",
            "The default of 'S.a' in module 'M' is -0, which the constraints of its type, REAL, \
             do not permit",
        ),
        (
            "S ::= SEQUENCE { a REAL (0..PLUS-INFINITY) DEFAULT NOT-A-NUMBER }",
            "The default of 'S.a' in module 'M' is NOT-A-NUMBER, which the constraints of its \
             type, REAL, do not permit",
        ),
        // A WITH COMPONENTS permits neither the zeros nor the special
        // values (X.680 21.5 NOTE 2).
        (
            "S ::= SEQUENCE { a REAL (WITH COMPONENTS { ..., base (2) }) DEFAULT 0 }",
            "The default of 'S.a' in module 'M' is 0, which the constraints of its type, REAL, do \
             not permit",
        ),
        (
            "S ::= SEQUENCE { a REAL (WITH COMPONENTS { ..., base (2) }) DEFAULT PLUS-INFINITY }",
            "The default of 'S.a' in module 'M' is PLUS-INFINITY, which the constraints of its \
             type, REAL, do not permit",
        ),
        (
            "r REAL ::= 2\nT ::= INTEGER (0..r)",
            "The constraint of 'T' in module 'M' has 'r' (2), which is a value of REAL, not of \
             INTEGER",
        ),
        (
            "r REAL ::= 2\nT ::= OCTET STRING (SIZE (r))",
            "The constraint of 'T' in module 'M' has 'r' (2), which is a value of REAL, not of \
             INTEGER",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }

    compiles(
        "S ::= SEQUENCE { a REAL (0..1) DEFAULT 0.5, b REAL (0..1, ...) DEFAULT 5, \
         c REAL (0..1) DEFAULT { mantissa 1, base 2, exponent -1 } }\nn INTEGER ::= 4\n\
         T ::= OCTET STRING (SIZE (0..n))",
    );
}

/// A member of a value of a SEQUENCE is given once, in the order of the
/// type, and of a SET once, in any order (X.680 25.20, 27.9): a member
/// given twice was taken once, the last.
#[test]
fn the_members_of_a_value_are_given_once_and_in_order() {
    for (body, expected) in [
        (
            "T ::= SEQUENCE { x INTEGER OPTIONAL, y INTEGER OPTIONAL }\nt T ::= { x 1, x 2 }",
            "Value 't' in module 'M' is { x 1, x 2 }, which has 'x' twice",
        ),
        (
            "T ::= SEQUENCE { x INTEGER, y INTEGER }\nt T ::= { y 1, x 2 }",
            "Value 't' in module 'M' is { y 1, x 2 }, which has 'x' after 'y', and 'T' \
             (SEQUENCE) has 'x' before 'y'",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }

    compiles("T ::= SET { x INTEGER, y INTEGER }\nt T ::= { y 1, x 2 }");
}

/// A number the runtimes hold in less than any number is refused, with
/// an error that names the limit: of a named bit, 64 bits, and of an
/// item of an enumeration, a 64-bit integer.
#[test]
fn a_number_beyond_what_asnkit_holds_is_an_error_that_names_the_limit() {
    for (body, expected) in [
        (
            "T ::= BIT STRING { a(18446744073709551616) }",
            "The number of named bit 'a' of 'T' in module 'M' is 18446744073709551616, beyond what \
             asnkit holds the numbers of named bits in, from 0 to 2^64 - 1",
        ),
        (
            "T ::= ENUMERATED { a(9223372036854775808) }",
            "The number of item 'a' of 'T' in module 'M' is 9223372036854775808, beyond what \
             asnkit holds the numbers of items in, from -2^63 to 2^63 - 1",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }

    compiles(
        "T ::= BIT STRING { a(18446744073709551615) }\nE ::= ENUMERATED { a(-9223372036854775808) }",
    );
}

/// A value the compiler can not check, as one imported from a module
/// that is not given, is told as a `NotRead`, as in an object: once for
/// each module not given, with how many more there are. A default so is
/// then compiled as one of a value the runtimes do not know, which is told
/// of each.
#[test]
fn a_value_that_can_not_be_checked_is_told() {
    let compiled = compile_to_asni_with_warnings(
        &module(
            "IMPORTS v, w FROM Elsewhere;\nS ::= SEQUENCE { a INTEGER DEFAULT v, b INTEGER DEFAULT w }\n\
             x INTEGER ::= v",
        ),
        &CompileOptions::default(),
    )
    .unwrap();
    let told: Vec<(&str, &str)> = compiled
        .warnings
        .iter()
        .map(|warning| (warning.kind.as_str(), warning.message.as_str()))
        .collect();

    assert_eq!(
        told,
        [
            (
                "NotRead",
                "The default of 'S.a' in module 'M' is not read: value 'v' is imported from module \
             'Elsewhere', which is not given; it is not checked, nor is what else is of that \
             module, at line 3, column 18. 2 more names imported from module 'Elsewhere' are not \
             read, which are not told."
            ),
            (
                "NotRead",
                "The default of 'S.a' in module 'M' is not read: 'v' is imported from module \
             'Elsewhere', which is not given; it is compiled as a default of a value the \
             runtimes do not know, which may be left out and is then not in the value \
             decoded, at line 3, column 18."
            ),
            (
                "NotRead",
                "The default of 'S.b' in module 'M' is not read: 'w' is imported from module \
             'Elsewhere', which is not given; it is compiled as a default of a value the \
             runtimes do not know, which may be left out and is then not in the value \
             decoded, at line 3, column 39."
            )
        ]
    );
}

/// A real number may have an exponent after its integer part, with no
/// decimal point (X.680 12.9), as `1e5`: it was a syntax error. It is the
/// real number it is, and not an integer.
#[test]
fn a_real_number_with_an_exponent_and_no_fraction_is_read() {
    for (exponent, fraction) in [
        ("x REAL ::= 1e5", "x REAL ::= 100000.0"),
        ("x REAL ::= 1E-2", "x REAL ::= 0.01"),
        ("x REAL ::= -1e+3", "x REAL ::= -1000.0"),
        (
            "S ::= SEQUENCE { a REAL DEFAULT 2e3 }",
            "S ::= SEQUENCE { a REAL DEFAULT 2000.0 }",
        ),
        ("T ::= REAL (0..1e2)", "T ::= REAL (0..100.0)"),
    ] {
        assert_eq!(
            compile(&module(exponent)).unwrap(),
            compile(&module(fraction)).unwrap(),
            "{exponent}"
        );
    }

    assert!(
        error_of("S ::= SEQUENCE { a INTEGER DEFAULT 1e5 }").starts_with(
            "The default of 'S.a' in module 'M' is 100000.0, which is not a value of INTEGER"
        )
    );
}

/// The default of `S.a` as compiled, where it is `default`, of a REAL.
fn real_default(default: &str) -> Result<serde_json::Value, String> {
    let nodes = compile(&module(&format!(
        "S ::= SEQUENCE {{ a REAL DEFAULT {default} }}"
    )))
    .map_err(|error| error.message)?;

    Ok(nodes[1][1][2][1][2][1][1][4].clone())
}

/// A real number is read as X.680 12.9 tells it is written, sentence by
/// sentence, and a number as 12.8 tells. The pass that refuses a zero
/// before other digits took the exponent of `1.e+05` for a number, `05`,
/// as it took `1.e` for a name, and refused it, where `1.e05` compiled.
#[test]
fn a_real_number_is_read_as_x680_12_9_tells() {
    for (written, expected) in [
        // "an integer part that is a series of one or more digits, and
        // optionally a decimal point (.)"
        ("5", (5.0, false)),
        ("12", (12.0, false)),
        ("1.", (1.0, true)),
        // "The decimal point can optionally be followed by a fractional
        // part which is one or more digits."
        ("1.5", (1.5, true)),
        ("2.0625", (2.0625, true)),
        // "The integer part, decimal point or fractional part (whichever
        // is last present) can optionally be followed by an e or E and an
        // optionally-signed exponent which is one or more digits", any
        // digits, with zeros first or not.
        ("1e5", (100000.0, true)),
        ("1.e5", (100000.0, true)),
        ("1.e+05", (100000.0, true)),
        ("1.e05", (100000.0, true)),
        ("1.E-05", (0.00001, true)),
        ("1e05", (100000.0, true)),
        ("1.5e-007", (0.00000015, true)),
        ("2.5E+3", (2500.0, true)),
        // "The leading digit of the "realnumber" shall not be zero unless
        // it is either the only digit or is immediately followed by a
        // decimal point followed by a fractional part of which at least
        // one digit is not zero."
        ("0", (0.0, false)),
        ("0.5", (0.5, true)),
        ("0.05", (0.05, true)),
        ("0.0001e3", (0.1, true)),
    ] {
        // The number, and whether it is a real number, which an integer
        // is not, whatever its digits.
        let compiled = real_default(written).unwrap();

        assert_eq!(
            (compiled.as_f64().unwrap(), compiled.is_f64()),
            expected,
            "{written}"
        );
    }

    // The leading digit zero, but alone or before a decimal point.
    for (written, number) in [
        ("01.5", "01"),
        ("00.5", "00"),
        ("007e1", "007"),
        ("012E+5", "012"),
    ] {
        let error = real_default(written).unwrap_err();

        assert!(
            error.starts_with(&format!(
                "The number '{number}' has a zero before its other digits, which the integer \
                 part of a real number does not have (X.680 12.9)"
            )),
            "{written}: {error}"
        );
    }

    // "A "number" shall consist of one or more digits. The first digit
    // shall not be zero unless the "number" is a single digit." (12.8)
    for (written, number) in [("INTEGER DEFAULT 007", "007"), ("INTEGER (0..05)", "05")] {
        let error = compile(&module(&format!("S ::= SEQUENCE {{ a {written} }}"))).unwrap_err();

        assert!(
            error.message.starts_with(&format!(
                "The number '{number}' has a zero before its other digits, which a number does \
                 not have (X.680 12.8)"
            )),
            "{written}: {error}"
        );
    }

    compiles("S ::= SEQUENCE { a INTEGER (0..10) DEFAULT 0, b INTEGER (1..2) DEFAULT 1 }");
}

/// A zero written as a real number of an integer part `0` is taken, as
/// a deliberate deviation from X.680 12.9, which refuses it: its leading
/// digit is zero, and it is neither the only digit nor followed by a
/// decimal point and a fraction with a digit that is not zero. They
/// compiled before zeros before other digits were refused, and still do,
/// to what they compiled to: a zero is no other number.
#[test]
fn zero_written_as_a_real_number_is_taken_against_x680_12_9() {
    for written in [
        "0.0", "0.00", "0.00e1", "0e0", "0.e5", "0.0e5", "0.", "0E-3",
    ] {
        assert_eq!(
            real_default(written).unwrap().to_string(),
            "0.0",
            "{written}"
        );
    }

    assert_eq!(real_default("-0.0").unwrap().to_string(), "-0.0");
    compiles("x REAL ::= 0.0\ny REAL ::= -0.0\nz REAL ::= 0e0\nT ::= REAL (0.0..1.0)");
}

/// A value of a SEQUENCE or a SET that has a member of an extension
/// addition group has those of the group that are neither OPTIONAL nor
/// DEFAULT (X.680 25.13, 27.4), and one of a SEQUENCE that has an
/// extension addition has those before it that are neither (25.15), of
/// which a group as a whole is optional. Each compiled.
#[test]
fn a_value_has_what_its_extension_additions_need() {
    for (body, expected) in [
        (
            "S ::= SEQUENCE { x INTEGER, ..., [[ p INTEGER, q INTEGER ]] }\nv S ::= { x 1, p 2 }",
            "Value 'v' in module 'M' is { x 1, p 2 }, which has 'p' of an extension addition \
             group, and not 'q' of it, which is neither OPTIONAL nor DEFAULT (X.680 25.13)",
        ),
        (
            "S ::= SET { x INTEGER, ..., [[ p INTEGER OPTIONAL, q INTEGER ]] }\n\
             v S ::= { x 1, p 2 }",
            "Value 'v' in module 'M' is { x 1, p 2 }, which has 'p' of an extension addition \
             group, and not 'q' of it, which is neither OPTIONAL nor DEFAULT (X.680 25.13)",
        ),
        (
            "S ::= SEQUENCE { a INTEGER, ..., b INTEGER, c INTEGER }\nv S ::= { a 1, c 3 }",
            "Value 'v' in module 'M' is { a 1, c 3 }, which has 'c', an extension addition, and \
             not 'b' before it, which is neither OPTIONAL nor DEFAULT (X.680 25.15)",
        ),
        (
            "S ::= SEQUENCE { a INTEGER, ..., b INTEGER, [[ c INTEGER ]] }\n\
             T ::= SEQUENCE { s S DEFAULT { a 1, c 3 } }",
            "The default of 'T.s' in module 'M' is { a 1, c 3 }, which has 'c', an extension \
             addition, and not 'b' before it, which is neither OPTIONAL nor DEFAULT (X.680 25.15)",
        ),
    ] {
        assert_eq!(error_of(body), expected, "{body}");
    }

    compiles(
        "S ::= SEQUENCE { x INTEGER, ..., [[ p INTEGER, q INTEGER OPTIONAL ]], [[ r INTEGER ]] }\n\
         a S ::= { x 1 }\nb S ::= { x 1, p 2 }\nc S ::= { x 1, r 3 }\n\
         T ::= SEQUENCE { a INTEGER, ..., b INTEGER OPTIONAL, c INTEGER DEFAULT 0, d INTEGER, \
         ..., z INTEGER }\nd T ::= { a 1, d 4, z 9 }\ne T ::= { a 1, z 9 }\n\
         U ::= SET { a INTEGER, ..., b INTEGER, c INTEGER }\nf U ::= { a 1, c 3 }",
    );
}

/// A real number written is held as the double of IEEE 754 nearest it,
/// as an `.asni` file and the runtimes hold it: one beyond the greatest,
/// or not zero and so near zero that its double is zero, is an error that
/// names the limit; any other compiles (see `tests/reals.rs`). A REAL of
/// a mantissa, a base and an exponent is compared with the bounds of a
/// constraint exactly, where it was made a double, and one of 10^400 was
/// taken for none and compiled.
#[test]
fn a_real_number_is_held_exactly_or_refused_with_the_limit() {
    for (number, why) in [
        ("1e309", "has no finite double of IEEE 754"),
        ("1.0e400", "has no finite double of IEEE 754"),
        (
            "1.5e-400",
            "is not zero, and the double of IEEE 754 nearest it is",
        ),
    ] {
        for body in [
            format!("x REAL ::= {number}"),
            format!("S ::= SEQUENCE {{ a REAL DEFAULT {number} }}"),
            format!("T ::= REAL (0..{number})"),
        ] {
            let error = compile(&module(&body)).unwrap_err();

            assert!(
                error.message.starts_with(&format!(
                    "The real number '{number}' {why}, as which asnkit holds a REAL, a limit of \
                     asnkit"
                )),
                "{body}: {error}"
            );
        }
    }

    compiles(
        "a REAL ::= 0.1\nb REAL ::= 1.7976931348623157e308\nc REAL ::= 5e-324\n\
         d REAL ::= 2.2250738585072014e-308\ne REAL ::= 0.30000000000000004\nf REAL ::= 1e22\n\
         g REAL ::= 4.9e-324\nh REAL ::= 0.30000000000000001",
    );

    for (value, permitted) in [
        ("{ mantissa 1, base 10, exponent 400 }", false),
        ("{ mantissa 1, base 2, exponent 2000 }", false),
        ("{ mantissa 1, base 2, exponent 2000000000 }", false),
        ("{ mantissa -3, base 2, exponent -1 }", false),
        ("{ mantissa 2, base 2, exponent 0 }", false),
        ("{ mantissa 11, base 10, exponent -1 }", false),
        // Permitted, but held as no double, which is told.
        ("{ mantissa 1, base 2, exponent -2000 }", true),
        ("{ mantissa 1, base 10, exponent -400 }", true),
        ("{ mantissa 5, base 10, exponent -1 }", true),
        ("{ mantissa 10, base 10, exponent -1 }", true),
        ("{ mantissa 1, base 2, exponent 0 }", true),
        ("{ mantissa 0, base 2, exponent 5 }", true),
    ] {
        let body = format!("S ::= SEQUENCE {{ a REAL (0..1) DEFAULT {value} }}");

        match permitted {
            true if value.contains("-2000") || value.contains("-400") => {
                let mut compiled =
                    compile_to_asni_with_warnings(&module(&body), &CompileOptions::default())
                        .unwrap_or_else(|error| panic!("{body}: {error}"));

                compiled
                    .warnings
                    .retain(|warning| !warning.message.contains("which no runtime checks"));

                assert!(
                    compiled.warnings.len() == 1
                        && compiled.warnings[0].message.contains(
                            "meets a limit of the compiler: it is a REAL of a double of IEEE 754 \
                             nearest it that is zero"
                        ),
                    "{body}: {:?}",
                    compiled.warnings
                );
            }
            true => compiles(&body),
            false => assert!(
                error_of(&body).ends_with("which the constraints of its type, REAL, do not permit"),
                "{value}"
            ),
        }
    }

    // Open bounds, and bounds as far as the values, exactly.
    assert!(
        error_of("S ::= SEQUENCE { a REAL (0<..1) DEFAULT { mantissa 0, base 10, exponent 9 } }")
            .ends_with("do not permit")
    );
    compiles("S ::= SEQUENCE { a REAL (1e300..MAX) DEFAULT { mantissa 1, base 2, exponent 997 } }");
    assert!(
        error_of(
            "S ::= SEQUENCE { a REAL (1e300..MAX) DEFAULT { mantissa 1, base 2, exponent 996 } }"
        )
        .ends_with("do not permit")
    );
    compiles("S ::= SEQUENCE { a REAL (0.1..0.1) DEFAULT { mantissa 1, base 10, exponent -1 } }");
}

/// A single value of an ENUMERATED in a constraint is an item of it, by
/// its name, as `E (a | b)`, as a value of it is anywhere (X.680 20.10,
/// 51.2): it was looked up as a value of the module, and refused when
/// there was none. An item and a value of one name is the item (20.11).
#[test]
fn an_item_of_an_enumeration_is_a_single_value_of_it() {
    compiles("E ::= ENUMERATED { a, b, c }\nE5 ::= E (a | b)");
    compiles("E5 ::= ENUMERATED { a, b, c } (b)");
    compiles("E ::= ENUMERATED { a, b, c }\nS ::= SEQUENCE { e E (a | c) DEFAULT c }");
    compiles("E ::= ENUMERATED { a, b, c }\nx E ::= b\nE5 ::= E (x | a)");
    compiles("E ::= ENUMERATED { a, b, c }\na INTEGER ::= 5\nE5 ::= E (a)");
    compile(&Input::String(
        "A DEFINITIONS ::= BEGIN\nE ::= ENUMERATED { a, b }\nEND\n\
         B DEFINITIONS ::= BEGIN\nIMPORTS E FROM A;\nE5 ::= E (b)\nEND\n"
            .to_string(),
    ))
    .unwrap();

    assert_eq!(
        error_of("E ::= ENUMERATED { a, b, c }\nE5 ::= E (a | d)"),
        "The constraint of 'E5' in module 'M' has 'd', which is not an item of 'E' (ENUMERATED), \
         and names no value"
    );
    assert_eq!(
        error_of("E ::= ENUMERATED { a, b, c }\nS ::= SEQUENCE { e E (a | b) DEFAULT c }"),
        "The default of 'S.e' in module 'M' is c, which the constraints of its type, 'E' \
         (ENUMERATED), do not permit"
    );
}

/// An error of a bound of a constraint or of the number of a tag, found
/// as the type is worked out, tells the type and its place, which it did
/// not.
#[test]
fn an_error_of_a_bound_or_a_tag_tells_its_place() {
    for (body, expected) in [
        (
            "T ::= INTEGER (0..1e2)",
            "The bound 100.0 of a constraint is not an integer, in type 'T', at line 2, column 1.",
        ),
        (
            "x REAL ::= 1.5\nT ::= SEQUENCE { a INTEGER (0..x) }",
            "The bound 1.5 of a constraint is not an integer, in type 'T', at line 3, column 1.",
        ),
        (
            "r BOOLEAN ::= TRUE\nT ::= [r] INTEGER",
            "Tag number 'r' in module 'M' is not an integer, in type 'T', at line 3, column 1.",
        ),
    ] {
        assert_eq!(
            compile(&module(body)).unwrap_err().message,
            expected,
            "{body}"
        );
    }
}

/// Two quotes in a string are one quote of it (X.680 12.14.1): the
/// string ended at the first, and the specification was refused.
#[test]
fn two_quotes_in_a_string_are_one() {
    let compiled = compile(&module(
        "s IA5String ::= \"with \"\"quotes\"\"\"\nT ::= SEQUENCE { a IA5String DEFAULT \"\"\"\", \
         b IA5String DEFAULT s, c IA5String DEFAULT \"\" }",
    ))
    .unwrap();
    let text = compiled.to_string();

    assert!(text.contains(r#""with \"quotes\"""#), "{text}");
    assert!(text.contains(r#""\"""#), "{text}");
}

/// The message of the warning of `body`, which compiles with one
/// warning but those of a constraint no runtime checks, which are told
/// once for each member (`tests/not_enforced.rs`), without where it is.
fn warning_of(body: &str) -> String {
    let mut compiled = compile_to_asni_with_warnings(&module(body), &CompileOptions::default())
        .unwrap_or_else(|error| panic!("{body}: {error}"));

    compiled
        .warnings
        .retain(|warning| !warning.message.contains("which no runtime checks"));

    assert_eq!(
        compiled.warnings.len(),
        1,
        "{body}: {:?}",
        compiled.warnings
    );

    let warning = &compiled.warnings[0];

    assert_eq!(warning.kind, asnkit_compiler::NOT_READ, "{body}");

    warning
        .message
        .split(", at line")
        .next()
        .unwrap()
        .to_string()
}

/// A value outside `EXCEPT` or `ALL EXCEPT` of a constraint, or outside a
/// contained subtype, as the sets of values they are tell (X.680 51.3,
/// 51.10), is not of its type. Each compiled.
#[test]
fn a_value_outside_exclusions_and_contained_subtypes_is_an_error() {
    for (body, value) in [
        ("S ::= SEQUENCE { a INTEGER (ALL EXCEPT 5) DEFAULT 5 }", "5"),
        (
            "S ::= SEQUENCE { a INTEGER (0..7 EXCEPT 5) DEFAULT 5 }",
            "5",
        ),
        (
            "S ::= SEQUENCE { a INTEGER (0..7 EXCEPT (2..5)) DEFAULT 3 }",
            "3",
        ),
        (
            "S ::= SEQUENCE { a INTEGER (ALL EXCEPT (MIN..0)) DEFAULT 0 }",
            "0",
        ),
        (
            "A ::= INTEGER (0..5)\nS ::= SEQUENCE { a INTEGER (A) DEFAULT 9 }",
            "9",
        ),
        (
            "A ::= IA5String (\"x\" | \"y\")\nS ::= SEQUENCE { a IA5String (A) DEFAULT \"z\" }",
            "\"z\"",
        ),
    ] {
        assert!(
            error_of(body).starts_with(&format!(
                "The default of 'S.a' in module 'M' is {value}, which the constraints of its type"
            )),
            "{body}"
        );
    }

    assert!(
        error_of("S ::= SEQUENCE { a IA5String (SIZE (1..5) EXCEPT SIZE (3)) DEFAULT \"abc\" }")
            .contains("which has a size of 3")
    );
    compiles(
        "A ::= INTEGER (0..5)\nS ::= SEQUENCE { a INTEGER (ALL EXCEPT 5) DEFAULT 4, \
         b INTEGER (0..7 EXCEPT (2..5)) DEFAULT 6, c INTEGER (A) DEFAULT 5, \
         d BOOLEAN (TRUE | FALSE EXCEPT TRUE) DEFAULT TRUE }",
    );
}

/// A value of a SEQUENCE OF or a SET OF is held to `WITH COMPONENT`, and
/// one of a SEQUENCE, a SET or a CHOICE to `WITH COMPONENTS`: the value
/// constraint of each component given, and the presence of each, as
/// written, and of a full specification, `ABSENT` for those that may be
/// absent and are not named and `PRESENT` for those named with none
/// (X.680 51.8.7 to 51.8.10). Such subtyping in a union is told as not
/// read. Each compiled.
#[test]
fn a_value_is_held_to_the_inner_subtyping_of_its_type() {
    let types = "L ::= SEQUENCE OF INTEGER\nT ::= SEQUENCE { b INTEGER, c BOOLEAN OPTIONAL }\n\
                 C ::= CHOICE { b INTEGER, c BOOLEAN }\n";

    for (body, expected) in [
        (
            "S ::= SEQUENCE { a L (WITH COMPONENT (0..3)) DEFAULT { 9 } }",
            "The default of 'S.a' in module 'M' is { 9 }, which has 9, which the constraints of \
             its type, INTEGER, do not permit by WITH COMPONENT",
        ),
        (
            "S ::= SEQUENCE { a T (WITH COMPONENTS { b (0..3), c ABSENT }) DEFAULT { b 9 } }",
            "The default of 'S.a' in module 'M' is { b 9 }, which has 9 for 'b', which the \
             constraints of its type, INTEGER, do not permit by WITH COMPONENTS",
        ),
        (
            "S ::= SEQUENCE { a T (WITH COMPONENTS { b (0..3), c ABSENT }) DEFAULT { b 1, c TRUE } }",
            "The default of 'S.a' in module 'M' is { b 1, c TRUE }, which has 'c', which WITH \
             COMPONENTS of the constraints of its type, 'T' (SEQUENCE), makes absent",
        ),
        (
            "S ::= SEQUENCE { a T (WITH COMPONENTS { b }) DEFAULT { b 1, c TRUE } }",
            "The default of 'S.a' in module 'M' is { b 1, c TRUE }, which has 'c', which WITH \
             COMPONENTS of the constraints of its type, 'T' (SEQUENCE), makes absent",
        ),
        (
            "S ::= SEQUENCE { a T (WITH COMPONENTS { b, c }) DEFAULT { b 1 } }",
            "The default of 'S.a' in module 'M' is { b 1 }, which has no 'c', which WITH \
             COMPONENTS of the constraints of its type, 'T' (SEQUENCE), makes present",
        ),
        (
            "S ::= SEQUENCE { a C (WITH COMPONENTS { ..., c ABSENT }) DEFAULT c : TRUE }",
            "The default of 'S.a' in module 'M' is c : TRUE, which has 'c', which WITH COMPONENTS \
             of the constraints of its type, 'C' (CHOICE), makes absent",
        ),
    ] {
        assert_eq!(error_of(&format!("{types}{body}")), expected, "{body}");
    }

    compiles(&format!(
        "{types}S ::= SEQUENCE {{ a L (WITH COMPONENT (0..3)) DEFAULT {{ 1, 2 }}, \
         b T (WITH COMPONENTS {{ b (0..3), c ABSENT }}) DEFAULT {{ b 1 }}, \
         c T (WITH COMPONENTS {{ ..., b (0..3) }}) DEFAULT {{ b 1, c TRUE }}, \
         d C (WITH COMPONENTS {{ ..., c ABSENT }}) DEFAULT b : 5 }}"
    ));
    assert_eq!(
        warning_of(&format!(
            "{types}S ::= SEQUENCE {{ a T (WITH COMPONENTS {{ b (0..3) }} | WITH COMPONENTS {{ b \
             (5..6) }}) DEFAULT {{ b 9 }} }}"
        )),
        "The default of 'S.a' in module 'M' is not read: it is not checked against the WITH \
         COMPONENTS of the constraints of its type, which the compiler does not read; it is not \
         checked"
    );
}

/// A string is held to the characters of the `FROM` of its constraints
/// (X.680 51.7), and one of a type with `PATTERN` is told as not read
/// against it; a bit string of a type with named bits has a size of one
/// past its last bit that is one at least (22.6). Each compiled.
#[test]
fn a_string_is_held_to_from_and_a_bit_string_to_its_size() {
    assert_eq!(
        error_of("S ::= SEQUENCE { a IA5String (FROM (\"a\"..\"c\")) DEFAULT \"xyz\" }"),
        "The default of 'S.a' in module 'M' is \"xyz\", which has 'x', which the FROM of the \
         constraints of its type, IA5String, does not permit"
    );
    compiles(
        "S ::= SEQUENCE { a IA5String (FROM (\"a\"..\"c\")) DEFAULT \"abc\", \
         b IA5String (FROM (\"a\"..\"c\") | \"xyz\") DEFAULT \"xyz\" }",
    );
    assert_eq!(
        warning_of("S ::= SEQUENCE { a IA5String (PATTERN \"a*\") DEFAULT \"xyz\" }"),
        "The default of 'S.a' in module 'M' is not read: it is not checked against the PATTERN of \
         the constraints of its type, which the compiler does not read; it is not checked"
    );

    for default in ["{ x }", "'1111111111'B", "'0040'H"] {
        assert!(
            error_of(&format!(
                "S ::= SEQUENCE {{ a BIT STRING {{ x(9) }} (SIZE (4)) DEFAULT {default} }}"
            ))
            .contains("which has a size of 10 at least, to its last bit that is one"),
            "{default}"
        );
    }

    compiles(
        "S ::= SEQUENCE { a BIT STRING { x(2) } (SIZE (4)) DEFAULT { x }, \
         b BIT STRING { x(9) } (SIZE (4)) DEFAULT '1100000000'B, \
         c BIT STRING { x(9) } (SIZE (4..MAX)) DEFAULT { x } }",
    );
}

/// A value of a time type has its form: of UTCTime (X.680 47.3), of
/// GeneralizedTime (46.3), of DATE, TIME-OF-DAY and DATE-TIME (38.4.1)
/// and of DURATION (38.4.4). Each compiled.
#[test]
fn a_value_of_a_time_type_has_its_form() {
    for (type_, value) in [
        ("DATE", "13-13-13"),
        ("DATE", "2000-13-01"),
        ("UTCTime", "not a time"),
        ("UTCTime", "0101010000"),
        ("UTCTime", "0113010000Z"),
        ("GeneralizedTime", "é"),
        ("GeneralizedTime", "200101"),
        ("GeneralizedTime", "2001010125"),
        ("TIME-OF-DAY", "25:00:00"),
        ("DATE-TIME", "2000-01-01 00:00:00"),
        ("DURATION", "1S"),
    ] {
        let error = error_of(&format!(
            "S ::= SEQUENCE {{ a {type_} DEFAULT \"{value}\" }}"
        ));

        assert!(
            error.starts_with(&format!(
                "The default of 'S.a' in module 'M' is \"{value}\", which is not a value of \
                 {type_}: "
            )),
            "{error}"
        );
    }

    compiles(
        "S ::= SEQUENCE { a DATE DEFAULT \"2000-01-01\", b UTCTime DEFAULT \"0101010000Z\", \
         c UTCTime DEFAULT \"010101000000+0100\", d GeneralizedTime DEFAULT \"20010101000000Z\", \
         e GeneralizedTime DEFAULT \"2001010100\", f GeneralizedTime DEFAULT \
         \"20010101000000.5+0130\", g TIME-OF-DAY DEFAULT \"09:00:00\", \
         h DATE-TIME DEFAULT \"2000-01-01T00:00:00\", i DURATION DEFAULT \"P1Y2M3DT4H5M6.5S\" }\n\
         D ::= DATE (\"2000-01-01\"..\"2020-12-31\")",
    );
}

/// A value of an enumeration is a value of another only if they are the
/// same enumeration, of the same items of the same numbers (X.680
/// C.4.1); a value in braces of a restricted character string type is
/// held to the characters of the type and to its constraints, as the
/// string it is (41.8 to 41.14); and the elements of a SEQUENCE OF or a
/// SET OF of a named type are named by its identifier, and only they
/// (26.11, 26.12, 28.4, 28.5). Each compiled.
#[test]
fn values_of_enumerations_strings_in_braces_and_named_elements() {
    assert_eq!(
        error_of(
            "E1 ::= ENUMERATED { a, b }\nE2 ::= ENUMERATED { a, c }\nv E2 ::= a\n\
             S ::= SEQUENCE { e E1 DEFAULT v }"
        ),
        "The default of 'S.e' in module 'M' is 'v' (a), which is a value of 'E2' (ENUMERATED), \
         not of 'E1' (ENUMERATED), another enumeration (X.680 C.4.1)"
    );
    compiles(
        "E1 ::= ENUMERATED { a, b }\nE2 ::= ENUMERATED { a, b }\nE3 ::= E1 (a)\nv E2 ::= a\n\
         w E3 ::= a\nS ::= SEQUENCE { e E1 DEFAULT v, f E1 DEFAULT w }",
    );

    for (type_, value, why) in [
        (
            "BMPString",
            "{ 0, 1, 0, 0 }",
            "which is not a character of BMPString",
        ),
        (
            "BMPString (FROM (\"a\"))",
            "{ 0, 0, 1, 0 }",
            "which the FROM of the constraints of its type, BMPString, does not permit",
        ),
        (
            "IA5String",
            "{ 0, 0, 0, 200 }",
            "which is not a character of IA5String",
        ),
        (
            "PrintableString",
            "{ 0, 0, 0, 33 }",
            "which is not a character of PrintableString",
        ),
        (
            "IA5String (SIZE (1))",
            "{ \"ab\", { 4, 1 } }",
            "which has a size of 3, which the constraints of its type, IA5String, do not permit",
        ),
    ] {
        let error = error_of(&format!("S ::= SEQUENCE {{ a {type_} DEFAULT {value} }}"));

        assert!(error.ends_with(why), "{type_} {value}: {error}");
    }

    compiles(
        "S ::= SEQUENCE { a BMPString DEFAULT { 0, 0, 1, 0 }, b IA5String DEFAULT { 4, 1 }, \
         c UniversalString DEFAULT { 0, 1, 0, 0 } }",
    );

    for (type_, value, why) in [
        (
            "SEQUENCE OF x INTEGER",
            "{ y 1 }",
            "names an element 'y', where the elements of SEQUENCE OF are named 'x' (X.680 26.12, \
             28.5)",
        ),
        (
            "SET OF x INTEGER",
            "{ y 1 }",
            "names an element 'y', where the elements of SET OF are named 'x' (X.680 26.12, 28.5)",
        ),
        (
            "SEQUENCE OF x INTEGER",
            "{ 1, 2 }",
            "has elements without their name, where those of SEQUENCE OF are named 'x' (X.680 \
             26.12, 28.5)",
        ),
        (
            "SEQUENCE OF INTEGER",
            "{ x 1 }",
            "names an element 'x', where the elements of SEQUENCE OF have no name (X.680 26.11, \
             28.4)",
        ),
    ] {
        let error = error_of(&format!("S ::= SEQUENCE {{ a {type_} DEFAULT {value} }}"));

        assert!(error.ends_with(why), "{type_} {value}: {error}");
    }

    compiles(
        "S ::= SEQUENCE { a SEQUENCE OF x INTEGER DEFAULT { x 1, x 2 }, \
         b SEQUENCE OF x INTEGER DEFAULT { } }",
    );
}

/// What no runtime of asnkit takes is told when it is compiled for them:
/// a default of `ANY`, which is not read, as a warning, and which is
/// compiled as a default of a value the runtimes do not know, as they hold
/// the value of an ANY as the bytes of an encoding. A `CHARACTER STRING` is
/// compiled, as every runtime takes it.
#[test]
fn what_no_runtime_takes_is_told() {
    let compiled = compile_to_asni_with_warnings(
        &module("S ::= SEQUENCE { a ANY DEFAULT 5, b INTEGER }"),
        &CompileOptions::default(),
    )
    .unwrap();
    let told: Vec<&str> = compiled
        .warnings
        .iter()
        .map(|warning| warning.message.split(", at line").next().unwrap())
        .collect();

    assert_eq!(
        told,
        [
            "The default of 'S.a' in module 'M' is not read: it is a value of ANY, which the \
             compiler does not read, and of which the runtimes may not take it for one; it is not \
             checked",
            "The default of 'S.a' in module 'M' is not read: it is a value of ANY, which the \
             runtimes hold as the bytes of an encoding; it is compiled as a default of a value \
             the runtimes do not know, which may be left out and is then not in the value decoded"
        ]
    );

    compiles("S ::= SEQUENCE { a CHARACTER STRING, b INTEGER }");
}

/// A value of `CHARACTER STRING` is one of its associated type (X.680
/// 44.5, 44.7), a SEQUENCE with a CHOICE in it, which has no
/// `data-value-descriptor`; it is held to the inner subtyping of its
/// constraints, and, as the characters of a string of it are those of its
/// character abstract syntax, which the compiler does not know, told as
/// not read against a `SIZE` (51.5.4).
#[test]
fn a_value_of_character_string_is_one_of_its_associated_type() {
    let fixed = "CHARACTER STRING (WITH COMPONENTS { identification (WITH COMPONENTS { fixed \
                 PRESENT }) })";

    for (body, expected) in [
        (
            "S ::= SEQUENCE { a CHARACTER STRING DEFAULT 5 }".to_string(),
            "The default of 'S.a' in module 'M' is 5, which is not a value of CHARACTER STRING",
        ),
        (
            "S ::= SEQUENCE { a CHARACTER STRING DEFAULT { identification fixed : NULL } }"
                .to_string(),
            "The default of 'S.a' in module 'M' is { identification fixed : NULL }, which has no \
             value of 'string-value', which CHARACTER STRING has",
        ),
        (
            "S ::= SEQUENCE { a CHARACTER STRING DEFAULT { identification other : NULL, \
             string-value ''H } }"
                .to_string(),
            "The default of 'S.a' in module 'M' is { identification other : NULL, string-value \
             ''H }, which has other : NULL for 'identification', which names 'other', which is \
             not an alternative of CHOICE",
        ),
        (
            "S ::= SEQUENCE { a CHARACTER STRING DEFAULT { identification syntax : 5, \
             string-value ''H } }"
                .to_string(),
            "The default of 'S.a' in module 'M' is { identification syntax : 5, string-value ''H \
             }, which has syntax : 5 for 'identification', which has 5 for 'syntax', which is not \
             a value of OBJECT IDENTIFIER",
        ),
        (
            "S ::= SEQUENCE { a CHARACTER STRING DEFAULT { identification fixed : NULL, \
             data-value-descriptor \"d\", string-value ''H } }"
                .to_string(),
            "The default of 'S.a' in module 'M' is { identification fixed : NULL, \
             data-value-descriptor \"d\", string-value ''H }, which has \
             'data-value-descriptor', which a CHARACTER STRING does not have (X.680 44.5)",
        ),
        // Given after its string-value, it is told so too, and not as a
        // member out of its order.
        (
            "S ::= SEQUENCE { a CHARACTER STRING DEFAULT { identification fixed : NULL, \
             string-value ''H, data-value-descriptor \"d\" } }"
                .to_string(),
            "The default of 'S.a' in module 'M' is { identification fixed : NULL, string-value \
             ''H, data-value-descriptor \"d\" }, which has 'data-value-descriptor', which a \
             CHARACTER STRING does not have (X.680 44.5)",
        ),
        (
            format!(
                "S ::= SEQUENCE {{ a {fixed} DEFAULT {{ identification syntax : {{ 1 2 }}, \
                 string-value ''H }} }}"
            ),
            "The default of 'S.a' in module 'M' is { identification syntax : { 1 2 }, \
             string-value ''H }, which has syntax : { 1 2 } for 'identification', which has \
             'syntax', which WITH COMPONENTS of the constraints of its type, CHOICE, makes absent \
             by WITH COMPONENTS",
        ),
    ] {
        assert_eq!(error_of(&body), expected, "{body}");
    }

    compiles(&format!(
        "S ::= SEQUENCE {{ a CHARACTER STRING DEFAULT {{ identification syntaxes : {{ abstract \
         {{ 1 2 }}, transfer {{ 1 3 }} }}, string-value '00'H }}, \
         b CHARACTER STRING DEFAULT {{ identification presentation-context-id : 1, string-value \
         ''H }}, \
         c CHARACTER STRING DEFAULT {{ identification context-negotiation : {{ \
         presentation-context-id 1, transfer-syntax {{ 1 3 }} }}, string-value 'AB'H }}, \
         d CHARACTER STRING DEFAULT {{ identification transfer-syntax : {{ 2 1 }}, \
         string-value ''H }}, \
         e {fixed} DEFAULT {{ identification fixed : NULL, string-value '3132'H }} }}\n\
         v CHARACTER STRING ::= {{ identification syntax : {{ 1 2 3 }}, string-value '00'H }}"
    ));

    // Its SIZE, in characters (X.680 51.5.4), is not checked, and is
    // enforced by no runtime, which is told too.
    let body = "S ::= SEQUENCE { a CHARACTER STRING (SIZE (1..2)) DEFAULT { identification \
                fixed : NULL, string-value '00'H } }";
    let warnings: Vec<(String, String)> =
        compile_to_asni_with_warnings(&module(body), &CompileOptions::default())
            .unwrap()
            .warnings
            .into_iter()
            .map(|warning| {
                let message = warning.message.split(", at line").next().unwrap();

                (warning.kind, message.to_string())
            })
            .collect();

    assert_eq!(
        warnings,
        [
            (
                "NotRead".to_string(),
                "The default of 'S.a' in module 'M' is not read: it is not checked against the \
                 SIZE of the constraints of its type, which the compiler does not read; it is not \
                 checked"
                    .to_string()
            ),
            (
                "LimitReached".to_string(),
                "The constraint of 'S.a' in module 'M' is not enforced: the SIZE of a CHARACTER \
                 STRING counts the characters of its character abstract syntax (X.680 51.5.4), \
                 which asnkit does not know; no runtime checks it"
                    .to_string()
            ),
        ]
    );
}
