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

/// Fails if `body` does not compile, or has a warning.
fn compiles(body: &str) {
    let compiled = compile_to_asni_with_warnings(&module(body), &CompileOptions::default())
        .unwrap_or_else(|error| panic!("{body}: {error}"));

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
    // Zero is not written with a minus (X.680 19), which -0 and -00 are,
    // and they were taken for zero.
    for (body, column) in [
        ("T ::= INTEGER { m(-0) }", 19),
        ("T ::= ENUMERATED { a(1), m(-00) }", 28),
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
             has a number of its own",
        ),
        (
            "T ::= INTEGER { a(1), b(1) }",
            "Type 'T' in module 'M' has the number 1 for two named numbers, 'a' and 'b', where \
             each has a number of its own",
        ),
        (
            "T ::= INTEGER { a(1), a(2) }",
            "Type 'T' in module 'M' has two named numbers 'a', where each has a name of its own",
        ),
        (
            "T ::= BIT STRING { a(1), a(2) }",
            "Type 'T' in module 'M' has two named bits 'a', where each has a name of its own",
        ),
        (
            "T ::= ENUMERATED { a, b, a }",
            "Type 'T' in module 'M' has two items 'a', where each has a name of its own",
        ),
        (
            "one INTEGER ::= 1\nuno INTEGER ::= 1\nT ::= ENUMERATED { a(one), b(uno) }",
            "Type 'T' in module 'M' has the number 1 for two items, 'a' and 'b', where each has \
             a number of its own",
        ),
        (
            "S ::= SEQUENCE { f BIT STRING { a(0), b(0) } }",
            "Type 'S.f' in module 'M' has the number 0 for two named bits, 'a' and 'b', where \
             each has a number of its own",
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
        "T ::= INTEGER (0..7)\nS ::= SEQUENCE { a INTEGER (T) DEFAULT 9 }",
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
        "V ::= CHARACTER STRING (SIZE (1..4))\nW ::= ObjectDescriptor (SIZE (1..4))",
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
        // An open type takes any value.
        "C ::= CLASS { &Type }\nS ::= SEQUENCE { a C.&Type DEFAULT 5 }",
    ] {
        compiles(body);
    }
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
             a number of its own",
        ),
        (
            "T ::= ENUMERATED { a, b, ..., c, d(zero) }",
            "Type 'T' in module 'M' has the number 0 for two items, 'a' and 'd', where each has \
             a number of its own",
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
        ("ENUMERATED { a, b }", "", "S"),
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
        // A single value, which every type of the table has.
        if !value.is_empty() {
            compiles(&format!("B ::= {type_}\nT ::= B ({value})"));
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
