// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! Encoding instructions (X.680 31.3, 13.5 and 54). Those of JER (X.697)
//! are read, checked and compiled: see `jer_instructions.rs`. Those of
//! any other encoding reference, as XER (X.693), are not supported: each
//! of the ways they are written is an error that tells so, and where it
//! is, and not a syntax error. A tag, which may be written with the
//! encoding reference TAG (X.680 31.2.2), is read as it was.

use asnkit_compiler::{Input, compile, parse};
use serde_json::Value;

fn error_of(text: &str) -> String {
    let error = compile(&Input::String(text.to_string())).unwrap_err();

    assert_eq!(error.kind, "ParseError");

    error.message
}

fn prefix_error(reference: &str, line: usize, column: usize) -> String {
    format!(
        "The encoding prefix '[{reference}: ...]' gives an encoding instruction of {reference}, \
         and encoding instructions of {reference} are not supported (X.680 31.3), at line \
         {line}, column {column}."
    )
}

#[test]
fn an_encoding_prefix_of_an_assignment_is_an_error() {
    let message = error_of(
        "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
         Value ::= [XER:UNTAGGED] CHOICE { number REAL, string UTF8String }\n\
         END\n",
    );

    assert_eq!(message, prefix_error("XER", 2, 12));
}

#[test]
fn an_encoding_prefix_of_a_member_is_an_error() {
    let message = error_of(
        "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
         Point ::= SEQUENCE {\n\
         \x20 x INTEGER,\n\
         \x20 y [XER:ATTRIBUTE] INTEGER\n\
         }\n\
         END\n",
    );

    assert_eq!(message, prefix_error("XER", 4, 6));

    let message = error_of(
        "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
         Choice ::= CHOICE { a [ PER : SOMETHING ] INTEGER, b BOOLEAN }\n\
         END\n",
    );

    assert_eq!(message, prefix_error("PER", 2, 25));
}

#[test]
fn an_encoding_prefix_of_an_element_is_an_error() {
    let message = error_of(
        "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
         Items ::= SEQUENCE OF [OER:SOMETHING] INTEGER\n\
         END\n",
    );

    assert_eq!(message, prefix_error("OER", 2, 24));

    let message = error_of(
        "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
         Items ::= SET SIZE (1..4) OF item [XER:UNTAGGED] UTF8String\n\
         END\n",
    );

    assert_eq!(message, prefix_error("XER", 2, 36));
}

#[test]
fn an_encoding_prefix_of_any_reference_is_an_error() {
    // An encoding reference that X.680 Annex E does not list is refused
    // as one it does, as nothing may be left out.
    let message = error_of(
        "Foo DEFINITIONS ::= BEGIN\n\
         A ::= [FUTURE-ER2: ANYTHING 1 \"x\"] INTEGER\n\
         END\n",
    );

    assert_eq!(message, prefix_error("FUTURE-ER2", 2, 8));
}

#[test]
fn a_default_encoding_reference_is_an_error() {
    for reference in ["XER", "PER"] {
        let message = error_of(&format!(
            "Foo DEFINITIONS\n  {reference} INSTRUCTIONS AUTOMATIC TAGS ::= BEGIN\n\
             A ::= INTEGER\n\
             END\n"
        ));

        assert_eq!(
            message,
            format!(
                "Module 'Foo' has the default encoding reference '{reference} INSTRUCTIONS', of \
                 encoding instructions of {reference}, and encoding instructions of {reference} \
                 are not supported (X.680 13.5), at line 2, column 3."
            )
        );
    }
}

#[test]
fn the_default_encoding_reference_tag_is_the_default() {
    // TAG is the default encoding reference if none is given (X.680
    // 13.5), which a tag needs no reference with.
    let text = "Foo DEFINITIONS TAG INSTRUCTIONS IMPLICIT TAGS ::= BEGIN\n\
                A ::= [APPLICATION 3] INTEGER\n\
                END\n";

    assert!(compile(&Input::String(text.to_string())).is_ok());
}

#[test]
fn an_encoding_control_section_is_an_error() {
    let message = error_of(
        "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
         A ::= INTEGER\n\
         ENCODING-CONTROL XER\n\
         \x20 GLOBAL-DEFAULTS MODIFIED-ENCODINGS\n\
         END\n",
    );

    assert_eq!(
        message,
        "The encoding control section 'ENCODING-CONTROL XER' assigns encoding instructions of \
         XER, and encoding instructions of XER are not supported (X.680 54), at line 3, column \
         1."
    );

    // One of XER after one of JER.
    let message = error_of(
        "Foo DEFINITIONS ::= BEGIN\n\
         A ::= CHOICE { a INTEGER }\n\
         ENCODING-CONTROL JER\n\
         \x20 [UNWRAPPED] CHOICE\n\
         ENCODING-CONTROL XER\n\
         \x20 GLOBAL-DEFAULTS MODIFIED-ENCODINGS\n\
         END\n",
    );

    assert_eq!(
        message,
        "The encoding control section 'ENCODING-CONTROL XER' assigns encoding instructions of \
         XER, and encoding instructions of XER are not supported (X.680 54), at line 5, column \
         1."
    );
}

#[test]
fn an_encoding_control_section_of_tag_is_invalid() {
    let message = error_of(
        "Foo DEFINITIONS ::= BEGIN\n\
         A ::= INTEGER\n\
         ENCODING-CONTROL TAG\n\
         END\n",
    );

    assert_eq!(
        message,
        "The encoding reference of an encoding control section shall not be TAG (X.680 54.3), \
         at line 3, column 1."
    );
}

#[test]
fn an_encoding_control_section_needs_an_encoding_reference() {
    let message = error_of(
        "Foo DEFINITIONS ::= BEGIN\n\
         A ::= INTEGER\n\
         ENCODING-CONTROL\n\
         END\n",
    );

    assert!(
        message.starts_with("Invalid ASN.1 syntax at line 4, column 1"),
        "{message}"
    );
    assert!(message.contains("encodingreference"), "{message}");
}

/// The tags in a syntax tree, in the order of the tree, where the tag of
/// a type comes after those of its members, each as its class, its
/// number and its mode.
fn tags_in(tree: &Value, tags: &mut Vec<String>) {
    match tree {
        Value::Object(map) if map.get("kind").and_then(Value::as_str) == Some("Tag") => {
            let number = match &map["number"] {
                Value::Object(number) => number
                    .get("value")
                    .or_else(|| number.get("name"))
                    .map(|value| value.to_string().trim_matches('"').to_string())
                    .unwrap_or_else(|| map["number"].to_string()),
                number => number.to_string(),
            };
            let words = [
                map.get("tag_class"),
                Some(&Value::String(number)),
                map.get("mode"),
            ];

            tags.push(
                words
                    .into_iter()
                    .flatten()
                    .map(|word| word.as_str().unwrap_or_default().to_string())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        Value::Object(map) => map.values().for_each(|value| tags_in(value, tags)),
        Value::Array(values) => values.iter().for_each(|value| tags_in(value, tags)),
        _ => {}
    }
}

#[test]
fn ordinary_tags_are_read_as_they_were() {
    let text = "Foo DEFINITIONS IMPLICIT TAGS ::= BEGIN\n\
                tagNumber INTEGER ::= 7\n\
                A ::= [APPLICATION 3] INTEGER\n\
                B ::= [5] EXPLICIT BOOLEAN\n\
                C ::= [tagNumber] UTF8String\n\
                D ::= [PRIVATE 1] SEQUENCE {\n\
                \x20 x [0] INTEGER,\n\
                \x20 y [UNIVERSAL 30] IMPLICIT OCTET STRING OPTIONAL,\n\
                \x20 ...,\n\
                \x20 [[ z [2] BOOLEAN ]]\n\
                }\n\
                E ::= SEQUENCE OF [APPLICATION 4] INTEGER\n\
                F ::= [ TAG : APPLICATION 6 ] INTEGER\n\
                G ::= [TAG: 8] INTEGER\n\
                END\n";
    let tree = parse(&Input::String(text.to_string())).unwrap();
    let mut tags = Vec::new();
    tags_in(&tree, &mut tags);

    assert_eq!(
        tags,
        [
            "APPLICATION 3",
            "5 EXPLICIT",
            "tagNumber",
            "0",
            "UNIVERSAL 30 IMPLICIT",
            "2",
            "PRIVATE 1",
            "APPLICATION 4",
            "APPLICATION 6",
            "8",
        ]
    );
}

#[test]
fn a_tag_with_the_encoding_reference_tag_is_the_same_tag() {
    let compiled = |tag: &str| {
        let text = format!("Foo DEFINITIONS ::= BEGIN\nA ::= {tag} INTEGER\nEND\n");

        compile(&Input::String(text)).unwrap()
    };

    assert_eq!(
        compiled("[TAG: APPLICATION 3]"),
        compiled("[APPLICATION 3]")
    );
    assert_eq!(compiled("[TAG:5]"), compiled("[5]"));
}

#[test]
fn a_syntax_error_in_a_tag_is_told_as_before() {
    // An instruction is not a tag in a module of which the default
    // encoding reference is TAG.
    let message = error_of("Foo DEFINITIONS ::= BEGIN\nA ::= [UNWRAPPED] INTEGER\nEND\n");

    assert_eq!(
        message,
        "Invalid ASN.1 syntax at line 2, column 8: 'A ::= [>!<UNWRAPPED] INTEGER': Expected \
         UNIVERSAL or APPLICATION or PRIVATE or number or identifier."
    );
}
