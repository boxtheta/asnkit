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
rb REAL ::= { mantissa 5, base 2, exponent -1 }
mz REAL ::= -0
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
        // M x B^E (X.680 21.3), a double as a real number is.
        (
            "a REAL DEFAULT { mantissa 3, base 2, exponent -1 }",
            "a REAL DEFAULT 1.5",
        ),
        (
            "a REAL DEFAULT { mantissa 15, base 10, exponent -1 }",
            "a REAL DEFAULT 1.5",
        ),
        (
            "a REAL DEFAULT { mantissa -3, base 2, exponent 2 }",
            "a REAL DEFAULT -12.0",
        ),
        ("a REAL DEFAULT rb", "a REAL DEFAULT 2.5"),
        // Minus zero (X.680 21.6 NOTE, 21.8).
        ("a REAL DEFAULT -0", "a REAL DEFAULT -0.0"),
        ("a REAL DEFAULT mz", "a REAL DEFAULT -0.0"),
        // A member left out is its default (X.680 25.12), and {} has them
        // all left out (25.19).
        (
            "a SEQUENCE { x INTEGER DEFAULT 1, y BOOLEAN DEFAULT TRUE } DEFAULT { x 2 }",
            "a SEQUENCE { x INTEGER DEFAULT 1, y BOOLEAN DEFAULT TRUE } DEFAULT { x 2, y TRUE }",
        ),
        (
            "a SET { x INTEGER DEFAULT 1 } DEFAULT {}",
            "a SET { x INTEGER DEFAULT 1 } DEFAULT { x 1 }",
        ),
        (
            "a SEQUENCE OF SEQUENCE { x INTEGER DEFAULT 1 } DEFAULT { {}, { x 2 } }",
            "a SEQUENCE OF SEQUENCE { x INTEGER DEFAULT 1 } DEFAULT { { x 1 }, { x 2 } }",
        ),
        (
            "a CHOICE { s SEQUENCE { x INTEGER DEFAULT 1 } } DEFAULT s : {}",
            "a CHOICE { s SEQUENCE { x INTEGER DEFAULT 1 } } DEFAULT s : { x 1 }",
        ),
        // Bits as written (X.680 22.16, 22.17), of named bits without the
        // trailing zeros (22.18).
        ("a BIT STRING DEFAULT 'C'H", "a BIT STRING DEFAULT '1100'B"),
        (
            "a BIT STRING DEFAULT '00'H",
            "a BIT STRING DEFAULT '00000000'B",
        ),
        ("a B DEFAULT '0100'B", "a B DEFAULT '01'B"),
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
        (
            "a OCTET STRING (CONTAINING INTEGER) DEFAULT CONTAINING 5",
            "it is a value of OCTET STRING the compiler does not read, as CONTAINING v",
        ),
        (
            "a BIT STRING (CONTAINING BOOLEAN) DEFAULT CONTAINING TRUE",
            "it is a value of BIT STRING the compiler does not read, as CONTAINING v",
        ),
        (
            "a ANY DEFAULT 5",
            "it is a value of ANY, which the runtimes hold as the bytes of an encoding",
        ),
        (
            "a SEQUENCE { x INTEGER DEFAULT gone } DEFAULT {}",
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

/// The defaults of RFC 3447 have values of open types in them, as
/// `parameters SHA1Parameters : NULL` (X.681 14.6), which are the bytes of
/// the encodings of those values: DER `30 00`, the usual parameters of
/// RSASSA-PSS, decodes to them, and they are left out (X.690 11.5).
#[test]
fn defaults_of_values_of_open_types_are_used() {
    use asnkitrt::container::Checks;
    use asnkitrt::runtime::{Options, Specification};
    use asnkitrt::types::Codec;
    use asnkitrt::value::Value;

    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/files/ietf/rfc3447.asn"
    );
    let compiled = compile_to_asni_with_warnings(
        &Input::Files {
            paths: vec![path.into()],
            encoding: "utf-8".to_string(),
        },
        &CompileOptions::default(),
    )
    .unwrap();

    assert!(
        !compiled
            .warnings
            .iter()
            .any(|warning| warning.message.starts_with("The default of")),
        "{:?}",
        compiled.warnings
    );

    let spec =
        Specification::from_asni(&compiled.asni, &Checks::default(), Options::new(Codec::Der))
            .unwrap();
    let oid = |text: &str| Value::ObjectIdentifier(text.parse().unwrap());
    // sha1 is { id-sha1, SHA1Parameters : NULL }: 1.3.14.3.2.26 and the
    // DER of NULL, 05 00. mgf1SHA1 is { id-mgf1, HashAlgorithm : sha1 }:
    // 1.2.840.113549.1.1.8 and the DER of sha1, 30 09 { 06 05 2B 0E 03 02
    // 1A, 05 00 } (X.690 8.19, 8.9).
    let sha1 = Value::Map(vec![
        ("algorithm".into(), oid("1.3.14.3.2.26")),
        ("parameters".into(), Value::Bytes(vec![0x05, 0x00].into())),
    ]);
    let mgf1_sha1 = Value::Map(vec![
        ("algorithm".into(), oid("1.2.840.113549.1.1.8")),
        (
            "parameters".into(),
            Value::Bytes(
                vec![
                    0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00,
                ]
                .into(),
            ),
        ),
    ]);
    let expected = Value::Map(vec![
        ("hashAlgorithm".into(), sha1),
        ("maskGenAlgorithm".into(), mgf1_sha1),
        ("saltLength".into(), Value::Integer(20)),
        ("trailerField".into(), Value::Integer(1)),
    ]);
    let decoded = spec.decode("RSASSA-PSS-params", &[0x30, 0x00]).unwrap();

    assert_eq!(decoded.clone().into_owned(), expected);
    assert_eq!(
        spec.encode("RSASSA-PSS-params", &expected).unwrap(),
        [0x30, 0x00]
    );
}

/// A REAL in braces that a double does not hold, beyond its range, meets a
/// limit of asnkit, and one that it holds with fewer digits is told and
/// held as that double, as a real number written so is.
#[test]
fn a_real_in_braces_beyond_a_double_is_told() {
    use asnkit_compiler::LIMIT_REACHED;

    for (member, why) in [
        (
            "a REAL DEFAULT { mantissa 1, base 10, exponent 400 }",
            "meets a limit of the compiler: it is a REAL of no finite double of IEEE 754",
        ),
        (
            "a REAL DEFAULT { mantissa 1, base 2, exponent -1080 }",
            "meets a limit of the compiler: it is a REAL of a double of IEEE 754 nearest it \
             that is zero, and it is not",
        ),
        (
            "a REAL DEFAULT { mantissa 9007199254740993, base 2, exponent 0 }",
            "has a REAL that is held as 9.007199254740992e15, the double of IEEE 754 nearest it",
        ),
    ] {
        let text = format!(
            "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nS ::= SEQUENCE {{ m INTEGER, {member} }}\nEND\n"
        );
        let compiled =
            compile_to_asni_with_warnings(&Input::String(text), &CompileOptions::default())
                .unwrap_or_else(|e| panic!("{member}: {e}"));

        assert!(
            compiled
                .warnings
                .iter()
                .any(|warning| warning.kind == LIMIT_REACHED
                    && warning
                        .message
                        .starts_with(&format!("The default of 'S.a' in module 'M' {why}"))),
            "{member}: {:?}",
            compiled.warnings
        );
    }
}
