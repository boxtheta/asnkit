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

/// A single value is enforced as a constraint of an INTEGER only, written
/// in place or by reference: of any other type it is not written in a
/// compiled specification, and no runtime checks it, as it is not
/// visible to PER (X.691 10.3.17, 10.3.18), which is told, as is a range
/// of a type that is not an INTEGER and a PATTERN (10.3.8, 10.3.14).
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
            vec![not_read("T", &single("IA5String"))],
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
            vec![not_read("T[]", &single("IA5String"))],
        ),
        (
            "T ::= REAL (0..1)",
            vec![not_read(
                "T",
                "it has a range of REAL, which no runtime checks",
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
