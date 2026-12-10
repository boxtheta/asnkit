// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! A constraint that the compiler takes and that no runtime enforces is
//! told as a warning, and never left in silence.

use asnkit_compiler::{
    CompileOptions, Input, LIMIT_REACHED, NOT_READ, Warning, compile_to_asni_with_warnings,
};

/// A module of `body`, one assignment on each line from the second.
fn module(body: &str) -> Input {
    Input::String(format!(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{body}\nEND\n"
    ))
}

fn warnings_of(body: &str) -> Vec<Warning> {
    compile_to_asni_with_warnings(&module(body), &CompileOptions::default())
        .unwrap_or_else(|error| panic!("{body}: {error}"))
        .warnings
}

/// The SIZE of a CHARACTER STRING counts the characters of its character
/// abstract syntax (X.680 51.5.4), which asnkit does not know: a limit
/// of asnkit, told as such, which `--quiet` does not hide.
#[test]
fn the_size_of_a_character_string_is_told_as_not_enforced() {
    for (body, path) in [
        ("T ::= CHARACTER STRING (SIZE (1..10))", "T"),
        ("T ::= SEQUENCE { s CHARACTER STRING (SIZE (4)) }", "T.s"),
        (
            "C ::= CHARACTER STRING\nT ::= C (SIZE (1..10) ^ SIZE (2..3))",
            "T",
        ),
    ] {
        let warnings = warnings_of(body);

        assert_eq!(warnings.len(), 1, "{body}: {warnings:?}");
        assert_eq!(warnings[0].kind, LIMIT_REACHED, "{body}");
        assert!(
            warnings[0].message.starts_with(&format!(
                "The constraint of '{path}' in module 'M' is not enforced: the SIZE of a \
                 CHARACTER STRING counts the characters of its character abstract syntax (X.680 \
                 51.5.4), which asnkit does not know; no runtime checks it, at line"
            )),
            "{body}: {}",
            warnings[0].message
        );
    }

    // That of its string-value is a SIZE of an OCTET STRING, in octets.
    assert!(
        warnings_of("T ::= CHARACTER STRING (WITH COMPONENTS { ..., string-value (SIZE (1..3)) })")
            .is_empty()
    );
}

/// The warnings of `body`, of their kinds and their messages without
/// where they are.
fn told(body: &str) -> Vec<(String, String)> {
    warnings_of(body)
        .into_iter()
        .map(|warning| {
            let message = warning.message.split(", at line").next().unwrap();

            (warning.kind, message.to_string())
        })
        .collect()
}

fn not_read(path: &str, why: &str) -> (String, String) {
    (
        NOT_READ.to_string(),
        format!("The constraint of '{path}' in module 'M' is not read: {why}; it is not checked"),
    )
}

fn in_schemas(path: &str, name: &str) -> (String, String) {
    (
        NOT_READ.to_string(),
        format!(
            "The constraint of '{path}' in module 'M' is not enforced: it has a single value of \
             {name}, which no runtime checks; the JSON Schema and the XML Schema of asnkitcc \
             schema have it if the constraints of the type permit single values alone, and are \
             not extensible"
        ),
    )
}

/// A single value or a range of a REAL, of the type, which the JSON
/// Schema has, and the XML Schema of which only the special values.
fn real_in_schemas(path: &str, what: &str) -> (String, String) {
    (
        NOT_READ.to_string(),
        format!(
            "The constraint of '{path}' in module 'M' is not enforced: it has {what} of REAL, \
             which no runtime checks; {IN_SCHEMAS}"
        ),
    )
}

/// What the compiler tells of a constraint of a REAL the schemas have.
const IN_SCHEMAS: &str = "the schemas of asnkitcc schema have what they can of it, and tell what \
                          they do not";

const REAL_COMPONENTS: &str = "it has a WITH COMPONENTS of REAL, which no runtime checks: OER \
                               looks at it only to choose whether to write the REAL as a \
                               binary32 or a binary64 of IEEE 754 (X.696 12)";

fn real_components_in_schemas(path: &str) -> (String, String) {
    (
        NOT_READ.to_string(),
        format!(
            "The constraint of '{path}' in module 'M' is not enforced: {REAL_COMPONENTS}; \
             {IN_SCHEMAS}"
        ),
    )
}

/// A single value is enforced as a constraint of an INTEGER only, written
/// in place or by reference: of any other type no runtime checks it, as
/// it is not visible to PER (X.691 10.3.17, 10.3.18), which is told, as
/// is a range of a type that is not an INTEGER and a PATTERN (10.3.8,
/// 10.3.14). Only that of a restricted character string type, in quotes
/// or by reference, is written in a compiled specification, of which the
/// schemas have it, and is told as such.
#[test]
fn a_single_value_no_runtime_checks_is_told() {
    let single = |name: &str| format!("it has a single value of {name}, which no runtime checks");

    for (body, expected) in [
        (
            "o OCTET STRING ::= '0102'H\nT ::= OCTET STRING (o)",
            vec![not_read("T", &single("OCTET STRING"))],
        ),
        (
            "T ::= OCTET STRING ('0102'H)",
            vec![not_read("T", &single("OCTET STRING"))],
        ),
        (
            "T ::= IA5String (\"ab\" | \"cd\")",
            vec![in_schemas("T", "IA5String")],
        ),
        (
            "v UTF8String ::= \"x\"\nT ::= UTF8String (v)",
            vec![in_schemas("T", "UTF8String")],
        ),
        // In an inner constraint, which no schema has.
        (
            "T ::= SEQUENCE { a UTF8String } (WITH COMPONENTS { a (\"x\") })",
            vec![not_read("T", &single("UTF8String"))],
        ),
        (
            "v CHARACTER STRING ::= { identification fixed : NULL, string-value '6869'H }\n\
             T ::= CHARACTER STRING (v)",
            vec![not_read("T", &single("CHARACTER STRING"))],
        ),
        (
            "E ::= ENUMERATED { a, b }\nT ::= E (a)",
            vec![not_read("T", &single("ENUMERATED"))],
        ),
        (
            "T ::= SEQUENCE { a INTEGER, b BOOLEAN } (WITH COMPONENTS { a (1), b (TRUE) })",
            vec![not_read("T", &single("BOOLEAN"))],
        ),
        (
            "T ::= SEQUENCE OF IA5String (\"x\")",
            vec![in_schemas("T[]", "IA5String")],
        ),
        ("T ::= REAL (0..1)", vec![real_in_schemas("T", "a range")]),
        (
            "v REAL ::= 2.5\nT ::= REAL (v | PLUS-INFINITY)",
            vec![real_in_schemas("T", "a single value")],
        ),
        // In an inner constraint, which no schema has.
        (
            "T ::= SEQUENCE { r REAL } (WITH COMPONENTS { r (0..1) })",
            vec![not_read(
                "T",
                "it has a range of REAL, which no runtime checks",
            )],
        ),
        // A WITH COMPONENTS of a REAL, of which OER reads the parts.
        (
            "T ::= REAL (WITH COMPONENTS { mantissa (1..5), base (2), exponent (0..3) })",
            vec![real_components_in_schemas("T")],
        ),
        (
            "T ::= SEQUENCE { f REAL (WITH COMPONENTS { ..., base (10) }) OPTIONAL }",
            vec![real_components_in_schemas("T.f")],
        ),
        (
            "T ::= SEQUENCE OF REAL (WITH COMPONENTS { ..., base (10) })",
            vec![real_components_in_schemas("T[]")],
        ),
        (
            "T ::= SEQUENCE { r REAL } (WITH COMPONENTS { r (WITH COMPONENTS { ..., base (2) \
             }) })",
            // Not the OER text: OER looks at that of the REAL alone.
            vec![not_read(
                "T",
                "it has a WITH COMPONENTS of REAL, which no runtime checks",
            )],
        ),
        (
            "T ::= IA5String (PATTERN \"a*\")",
            vec![not_read("T", "it has a PATTERN, which no runtime checks")],
        ),
        (
            "T ::= CHARACTER STRING (WITH COMPONENTS { ..., identification (WITH COMPONENTS { \
             ..., syntax ({ 1 2 3 }) }) })",
            vec![not_read(
                "T",
                "it has a single value in braces, or of a CHOICE, which the compiler does not \
                 read in a constraint",
            )],
        ),
    ] {
        assert_eq!(told(body), expected, "{body}");
    }

    // Of an INTEGER, it is enforced, and so is a size and an alphabet.
    for body in [
        "i INTEGER ::= 5\nT ::= INTEGER (i | 7)",
        "T ::= SEQUENCE { a INTEGER } (WITH COMPONENTS { a (1..3) })",
        "T ::= IA5String (SIZE (1..3) ^ FROM (\"a\"..\"z\"))",
        "T ::= OCTET STRING (SIZE (2))",
        "T ::= NULL (NULL)",
    ] {
        assert_eq!(told(body), [], "{body}");
    }
}

/// What no runtime checks is told once for each member it is of, which
/// it names, with how many more of it there are in that member, and not
/// once for each assignment, which left the others untold.
#[test]
fn what_no_runtime_checks_is_told_of_each_member() {
    let body = "Document ::= SEQUENCE {\n\
                    format UTF8String (\"example.doc\"),\n\
                    kind UTF8String (\"a\" | \"b\" | \"c\"),\n\
                    count INTEGER (3),\n\
                    data OCTET STRING ('00'H | '01'H),\n\
                    name IA5String (PATTERN \"a*\")\n\
                }";
    let warnings = warnings_of(body);
    let messages: Vec<&str> = warnings
        .iter()
        .map(|warning| warning.message.as_str())
        .collect();

    assert!(warnings.iter().all(|warning| warning.kind == NOT_READ));
    assert_eq!(messages.len(), 4, "{messages:#?}");
    assert!(
        messages[0]
            .starts_with("The constraint of 'Document.format' in module 'M' is not enforced")
    );
    assert!(
        messages[0].ends_with("at line 3, column 1."),
        "{}",
        messages[0]
    );
    assert!(
        messages[1].starts_with("The constraint of 'Document.kind' in module 'M' is not enforced")
    );
    assert!(
        messages[1].ends_with(
            "at line 4, column 1. 2 more values or PATTERNs in it are not checked by any runtime \
             either."
        ),
        "{}",
        messages[1]
    );
    assert!(messages[2].starts_with(
        "The constraint of 'Document.data' in module 'M' is not read: it has a single value of \
         OCTET STRING"
    ));
    assert!(
        messages[2].ends_with(
            "at line 6, column 1. One more value or PATTERN in it is not checked by any runtime \
             either."
        ),
        "{}",
        messages[2]
    );
    assert!(messages[3].starts_with(
        "The constraint of 'Document.name' in module 'M' is not read: it has a PATTERN"
    ));

    // What the compiler does not read is still told once for the
    // assignment.
    let warnings = warnings_of(
        "T ::= CHARACTER STRING (WITH COMPONENTS { ..., identification (WITH COMPONENTS { \
         ..., syntax ({ 1 2 3 }) }), string-value ({ 1 }) })",
    );

    assert_eq!(warnings.len(), 1, "{warnings:#?}");
}
