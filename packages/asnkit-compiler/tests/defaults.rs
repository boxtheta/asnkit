// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! A default is written in a compiled specification as the value it is,
//! in the form the same value written in place has, and never as a name
//! for a runtime to take as its text: a value by reference is followed to
//! its end, through imports and at every depth in braces, and an object
//! identifier is its numbers (X.680 32.3, 32.7, 32.8). One the compiler
//! can not resolve is written as a default of a value the runtimes do not
//! know, which keeps the presence of a `DEFAULT` member, and told as a
//! `NotRead`.

use asnkit_compiler::{CompileOptions, Input, NOT_READ, compile, compile_to_asni_with_warnings};

const VALUES: &str = "\
E ::= ENUMERATED { a, b }
e E ::= b
Q ::= SEQUENCE { x INTEGER, y E }
q Q ::= { x 1, y b }
i INTEGER ::= 7
T ::= INTEGER { six(6) }
vsix T ::= six
six INTEGER ::= 99
oid OBJECT IDENTIFIER ::= { 1 2 3 }
oid2 OBJECT IDENTIFIER ::= { oid 4 }
oid3 OBJECT IDENTIFIER ::= oid2
arc INTEGER ::= 9
o OBJECT IDENTIFIER ::= { 1 3 6 }
v CHARACTER STRING ::= { identification syntax : o, string-value '00'H }
s IA5String ::= \"b\"
B ::= BIT STRING { f(0), g(1) }
b B ::= { g }
";

fn module(member: &str) -> Input {
    Input::String(format!(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nIMPORTS ov FROM N;\n{VALUES}\
         S ::= SEQUENCE {{ m INTEGER, {member} }}\nEND\n\
         N DEFINITIONS ::= BEGIN\nEXPORTS ov;\nov OBJECT IDENTIFIER ::= {{ 2 5 }}\nEND\n"
    ))
}

#[test]
fn a_default_is_written_as_the_value_in_place_is() {
    for (by_reference, in_place) in [
        (
            "a OBJECT IDENTIFIER DEFAULT { iso standard 8571 }",
            "a OBJECT IDENTIFIER DEFAULT { 1 0 8571 }",
        ),
        (
            "a OBJECT IDENTIFIER DEFAULT { iso(1) standard(0) 8571 }",
            "a OBJECT IDENTIFIER DEFAULT { 1 0 8571 }",
        ),
        (
            "a OBJECT IDENTIFIER DEFAULT { joint-iso-itu-t country(16) }",
            "a OBJECT IDENTIFIER DEFAULT { 2 16 }",
        ),
        (
            "a OBJECT IDENTIFIER DEFAULT oid",
            "a OBJECT IDENTIFIER DEFAULT { 1 2 3 }",
        ),
        (
            "a OBJECT IDENTIFIER DEFAULT { oid 9 }",
            "a OBJECT IDENTIFIER DEFAULT { 1 2 3 9 }",
        ),
        (
            "a OBJECT IDENTIFIER DEFAULT { oid arc }",
            "a OBJECT IDENTIFIER DEFAULT { 1 2 3 9 }",
        ),
        (
            "a OBJECT IDENTIFIER DEFAULT { oid x(arc) }",
            "a OBJECT IDENTIFIER DEFAULT { 1 2 3 9 }",
        ),
        (
            "a OBJECT IDENTIFIER DEFAULT oid2",
            "a OBJECT IDENTIFIER DEFAULT { 1 2 3 4 }",
        ),
        (
            "a OBJECT IDENTIFIER DEFAULT { oid3 5 }",
            "a OBJECT IDENTIFIER DEFAULT { 1 2 3 4 5 }",
        ),
        (
            "a OBJECT IDENTIFIER DEFAULT ov",
            "a OBJECT IDENTIFIER DEFAULT { 2 5 }",
        ),
        ("a INTEGER DEFAULT i", "a INTEGER DEFAULT 7"),
        ("a INTEGER DEFAULT vsix", "a INTEGER DEFAULT 6"),
        ("a E DEFAULT e", "a E DEFAULT b"),
        ("a Q DEFAULT q", "a Q DEFAULT { x 1, y b }"),
        ("a Q DEFAULT { x i, y e }", "a Q DEFAULT { x 7, y b }"),
        (
            "a SEQUENCE OF E DEFAULT { a, e }",
            "a SEQUENCE OF E DEFAULT { a, b }",
        ),
        (
            "a SEQUENCE OF Q DEFAULT { q }",
            "a SEQUENCE OF Q DEFAULT { { x 1, y b } }",
        ),
        (
            "a CHOICE { q Q, n NULL } DEFAULT q : q",
            "a CHOICE { q Q, n NULL } DEFAULT q : { x 1, y b }",
        ),
        (
            "a CHARACTER STRING DEFAULT v",
            "a CHARACTER STRING DEFAULT { identification syntax : { 1 3 6 }, string-value '00'H }",
        ),
        (
            "a CHARACTER STRING DEFAULT { identification transfer-syntax : { iso standard 8571 }, \
             string-value ''H }",
            "a CHARACTER STRING DEFAULT { identification transfer-syntax : { 1 0 8571 }, \
             string-value ''H }",
        ),
        ("a B DEFAULT b", "a B DEFAULT '01'B"),
        (
            "a SEQUENCE { z B } DEFAULT { z { f } }",
            "a SEQUENCE { z B } DEFAULT { z '1'B }",
        ),
        (
            "a SEQUENCE { z B } DEFAULT { z b }",
            "a SEQUENCE { z B } DEFAULT { z '01'B }",
        ),
        (
            "a IA5String DEFAULT { \"a\", s, { 4, 1 } }",
            "a IA5String DEFAULT \"abA\"",
        ),
        (
            "a UTF8String DEFAULT { 0, 0, 0, 65 }",
            "a UTF8String DEFAULT \"A\"",
        ),
        (
            "a SEQUENCE { o OCTET STRING } DEFAULT { o '1'H }",
            "a SEQUENCE { o OCTET STRING } DEFAULT { o '10'H }",
        ),
    ] {
        let written =
            compile(&module(by_reference)).unwrap_or_else(|e| panic!("{by_reference}: {e}"));
        let expected = compile(&module(in_place)).unwrap_or_else(|e| panic!("{in_place}: {e}"));

        assert_eq!(written, expected, "{by_reference}");
    }
}

#[test]
fn a_default_that_can_not_be_resolved_is_told_and_not_used() {
    for (member, why) in [
        (
            "a OBJECT IDENTIFIER DEFAULT gone",
            "'gone' is imported from module 'Elsewhere', which is not given",
        ),
        (
            "a SEQUENCE { o OBJECT IDENTIFIER } DEFAULT { o { gone 1 } }",
            "'gone' is imported from module 'Elsewhere', which is not given",
        ),
    ] {
        let text = format!(
            "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nIMPORTS gone FROM Elsewhere;\n\
             S ::= SEQUENCE {{ m INTEGER, {member} }}\nEND\n"
        );
        let compiled =
            compile_to_asni_with_warnings(&Input::String(text), &CompileOptions::default())
                .unwrap_or_else(|e| panic!("{member}: {e}"));
        let told: Vec<&str> = compiled
            .warnings
            .iter()
            .filter(|warning| warning.kind == NOT_READ)
            .map(|warning| warning.message.as_str())
            .collect();

        assert!(
            told.contains(
                &format!(
                    "The default of 'S.a' in module 'M' is not read: {why}; it is compiled as a \
                 default of a value the runtimes do not know, which may be left out and is then \
                 not in the value decoded, at line 3, column 29."
                )
                .as_str()
            ),
            "{member}: {told:?}"
        );
    }
}
