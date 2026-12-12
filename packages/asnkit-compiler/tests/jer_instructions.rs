// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The JER encoding instructions of X.697: UNWRAPPED, OBJECT, ARRAY, NAME,
//! TEXT and BASE64, as they are read from prefixes (X.697 10), encoding
//! control sections (11, 12) and the default encoding reference of a
//! module (X.680 13.5, 31.3.4), the final instructions of each type they
//! are compiled to (13), the field `jer` of a type, and what of them is
//! an error, and where (14 to 19). The runtimes apply them: see
//! `tests/files/jer_instructions.json`.

use asnkit_compiler::{Input, compile, compile_to_asni, parse, parse_to_asnst};

fn module(body: &str) -> String {
    format!("M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{body}\nEND\n")
}

/// The compact nodes of what the text compiles to, as JSON.
fn compiled(text: &str) -> String {
    serde_json::to_string(&compile(&Input::String(text.to_string())).unwrap()).unwrap()
}

fn error_of(text: &str) -> String {
    compile(&Input::String(text.to_string()))
        .unwrap_err()
        .message
}

/// The message of an error of an instruction of `T` of module `M`.
fn instruction_error(path: &str, written: &str, why: &str, line: usize, column: usize) -> String {
    format!(
        "Type '{path}' in module 'M' has the JER encoding instruction '{written}', {why}, at \
         line {line}, column {column}."
    )
}

/// The version of an `.asnst` file, after its key `version`.
fn asnst_version(data: &[u8]) -> (u8, u8) {
    let key = b"\x67version\x82";
    let at = data
        .windows(key.len())
        .position(|window| window == key)
        .unwrap()
        + key.len();

    (data[at], data[at + 1])
}

#[test]
fn the_final_instructions_are_the_field_jer_of_a_type() {
    let nodes = compiled(&module(
        "C ::= [JER:UNWRAPPED] CHOICE { a INTEGER, b [JER:NAME AS \"B\"] BOOLEAN }\n\
         S ::= SEQUENCE { x [JER:NAME AS UPPERCASED] C }",
    ));

    // The kinds of each alternative: a number and a boolean, and the name
    // of an alternative in its type.
    assert!(nodes.contains("[68,[0,4,2]]"), "{nodes}");
    assert!(nodes.contains("[68,null,null,null,null,\"B\"]"), "{nodes}");
    // A member of the type has a NAME, and the instructions it inherits,
    // as those of a type are all there are, or none.
    assert!(
        nodes.contains("[68,[0,4,2],null,null,null,\"X\"]"),
        "{nodes}"
    );
}

#[test]
fn the_kinds_of_the_alternatives_of_a_choice_that_is_unwrapped() {
    let nodes = compiled(&module(
        "JsonValue ::= [JER:UNWRAPPED] CHOICE {\n\
         \x20 null NULL,\n\
         \x20 boolean BOOLEAN,\n\
         \x20 number REAL (0 | WITH COMPONENTS {..., base (10)}),\n\
         \x20 string UTF8String,\n\
         \x20 array SEQUENCE OF JsonValue,\n\
         \x20 object [JER:OBJECT] SET OF SEQUENCE { key UTF8String, value JsonValue }\n\
         }",
    ));

    // A REAL that is written as a number only, by its JER-visible
    // constraints (X.697 7.2, 23).
    assert!(nodes.contains("[68,[0,1,2,4,8,16,32]]"), "{nodes}");
    assert!(nodes.contains("[68,null,true]"), "{nodes}");

    // A REAL is otherwise also a string, a BIT STRING of no fixed size an
    // object, and a CHOICE that is unwrapped the kinds of its own.
    let nodes = compiled(&module(
        "Inner ::= [JER:UNWRAPPED] CHOICE { a BOOLEAN, b SEQUENCE OF INTEGER }\n\
         T ::= [JER:UNWRAPPED] CHOICE { r REAL, i Inner, b BIT STRING (SIZE (1..8)), n NULL }",
    ));

    assert!(nodes.contains("[68,[0,12,18,32,1]]"), "{nodes}");
}

#[test]
fn the_instructions_of_each_category() {
    let nodes = compiled(&module(
        "P ::= [JER:ARRAY] SEQUENCE { x INTEGER, y INTEGER }\n\
         D ::= [JER:BASE64] OCTET STRING\n\
         E ::= [JER:TEXT red AS \"Rouge\", ALL AS UPPERCAMELCASED] ENUMERATED { red, light-green, ..., dark-blue }\n\
         L ::= [JER:TEXT ALL AS UPPERCASED] ENUMERATED { low, high }",
    ));

    assert!(nodes.contains("[68,null,null,true]"), "{nodes}");
    assert!(nodes.contains("[68,null,null,null,true]"), "{nodes}");
    assert!(
        nodes.contains("[68,null,null,null,null,null,[0,\"Rouge\",\"LightGreen\",\"DarkBlue\"]]"),
        "{nodes}"
    );
    assert!(
        nodes.contains("[68,null,null,null,null,null,[0,\"LOW\",\"HIGH\"]]"),
        "{nodes}"
    );
}

#[test]
fn a_reference_inherits_the_final_instructions_but_name() {
    let nodes = compiled(&module(
        "C ::= [JER:UNWRAPPED] CHOICE { a INTEGER, b BOOLEAN }\n\
         Same ::= C\n\
         Wrapped ::= [JER:NOT UNWRAPPED] C\n\
         Named ::= SEQUENCE { m [JER:NAME AS \"n\"] INTEGER }\n\
         S ::= SEQUENCE { c Same, d INTEGER }",
    ));

    // C has them, a reference that inherits them has none of its own (X.697
    // 9.9), and one that takes them away has none at all (13.2).
    assert_eq!(nodes.matches("[68,[0,4,2]]").count(), 1, "{nodes}");
    assert!(nodes.contains("[68]"), "{nodes}");
}

#[test]
fn the_targets_of_an_encoding_control_section() {
    let nodes = compiled(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
         IMPORTS Imported FROM Other;\n\
         C ::= CHOICE { a INTEGER, b BOOLEAN }\n\
         K ::= [JER:NOT UNWRAPPED] CHOICE { a INTEGER, b BOOLEAN }\n\
         O ::= OCTET STRING\n\
         S ::= SEQUENCE { i Imported, o OCTET STRING }\n\
         ENCODING-CONTROL JER\n\
         \x20 [UNWRAPPED] CHOICE\n\
         \x20 [BASE64] OCTET STRING\n\
         \x20 [UNWRAPPED] ALL IMPORTS FROM Other\n\
         END\n\
         Other DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
         Imported ::= CHOICE { x INTEGER, y UTF8String }\n\
         END\n",
    );

    // Each CHOICE of M, but K, whose prefix is assigned after the section
    // (X.697 13.1.4), and the type imported, in M only (12.4).
    assert_eq!(nodes.matches("[68,[0,4,2]]").count(), 1, "{nodes}");
    assert_eq!(nodes.matches("[68,[0,4,8]]").count(), 1, "{nodes}");
    assert_eq!(
        nodes.matches("[68,null,null,null,true]").count(),
        2,
        "{nodes}"
    );
}

#[test]
fn instructions_with_no_encoding_reference_in_a_module_of_jer_instructions() {
    let nodes = compiled(
        "M DEFINITIONS JER INSTRUCTIONS AUTOMATIC TAGS ::= BEGIN\n\
         C ::= [UNWRAPPED] CHOICE { a [TAG: 1] INTEGER, b [NAME AS \"B\"] BOOLEAN }\n\
         END\n",
    );

    assert!(nodes.contains("[68,[0,4,2]]"), "{nodes}");
    assert!(nodes.contains("\"B\""), "{nodes}");

    // A tag with no encoding reference is then an error (X.680 31.2.2).
    let message = error_of(
        "M DEFINITIONS JER INSTRUCTIONS AUTOMATIC TAGS ::= BEGIN\n\
         C ::= CHOICE { a [1] INTEGER, b BOOLEAN }\n\
         END\n",
    );

    assert_eq!(
        message,
        "A tag in a module whose default encoding reference is JER is written with its encoding \
         reference, as '[TAG: 1]' (X.680 31.2.2), at line 2, column 19."
    );
}

#[test]
fn a_parameterized_type_and_its_instances() {
    let nodes = compiled(&module(
        "Pair{K} ::= [JER:OBJECT] SET OF SEQUENCE { key K, value INTEGER }\n\
         Named{T} ::= SEQUENCE { m [JER:NAME AS \"n\"] T }\n\
         A ::= Pair{UTF8String}\n\
         B ::= Named{BOOLEAN}",
    ));

    assert!(nodes.contains("[68,null,true]"), "{nodes}");
    assert!(nodes.contains("[68,null,null,null,null,\"n\"]"), "{nodes}");
}

#[test]
fn the_syntax_tree_has_the_instructions_as_they_are_written() {
    let tree = parse(&Input::String(module(
        "C ::= [JER:UNWRAPPED] CHOICE { a INTEGER, b [JER:NAME AS UPPERCASED] BOOLEAN }\n\
         E ::= [JER:TEXT a AS \"A\", ALL AS LOWERCASED] ENUMERATED { a, b }\n\
         ENCODING-CONTROL JER [BASE64] OCTET STRING [NOT UNWRAPPED] ALL",
    )))
    .unwrap();
    let text = serde_json::to_string(&tree).unwrap();

    for part in [
        "\"encoding_prefixes\":[{\"instruction\":\"UNWRAPPED\",\"kind\":\"JerInstruction\"",
        "\"instruction\":\"NAME\",\"keyword\":\"UPPERCASED\"",
        "\"changes\":[{\"identifier\":\"a\",\"kind\":\"JerTextChange\",\"text\":\"A\"},\
         {\"keyword\":\"LOWERCASED\",\"kind\":\"JerTextChange\"}]",
        "\"targets\":[\"OCTET STRING\"]",
        "\"instruction\":\"UNWRAPPED\",\"kind\":\"JerInstruction\",\"location\":[0,4,45],\
         \"negated\":true},\"kind\":\"JerTargetedInstruction\",\"targets\":[\"ALL\"]",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
}

#[test]
fn only_files_with_instructions_are_of_the_versions_that_have_them() {
    let with = module("D ::= [JER:BASE64] OCTET STRING");
    let without = module("D ::= OCTET STRING");
    let asni = |text: &str| compile_to_asni(&Input::String(text.to_string())).unwrap();
    let asnst = |text: &str| parse_to_asnst(&Input::String(text.to_string())).unwrap();

    assert_eq!(asni(&with)[4..6], [3, 0]);
    assert_eq!(asni(&without)[4], 2);
    assert_eq!(asnst_version(&asnst(&with)), (1, 3));
    assert_eq!(asnst_version(&asnst(&without)), (1, 2));

    // An instruction that leaves the final ones as they would be without
    // it is none in the compiled specification.
    assert_eq!(asni(&module("D ::= [JER:NOT BASE64] OCTET STRING"))[4], 2);
}

#[test]
fn an_instruction_of_a_type_that_may_not_have_it_is_an_error() {
    for (body, path, written, why) in [
        (
            "T ::= [JER:UNWRAPPED] INTEGER",
            "T",
            "UNWRAPPED",
            "which only a CHOICE may have (X.697 19.1.2)",
        ),
        (
            "T ::= [JER:ARRAY] SET { a INTEGER }",
            "T",
            "ARRAY",
            "which only a SEQUENCE may have (X.697 14.2)",
        ),
        (
            "T ::= [JER:BASE64] INTEGER",
            "T",
            "BASE64",
            "which only an OCTET STRING may have (X.697 15.2)",
        ),
        (
            "T ::= [JER:TEXT ALL AS UPPERCASED] INTEGER",
            "T",
            "TEXT ALL AS UPPERCASED",
            "which only an ENUMERATED may have (X.697 18.2.1)",
        ),
    ] {
        assert_eq!(
            error_of(&module(body)),
            instruction_error(path, written, why, 2, 12),
            "{body}"
        );
    }
}

#[test]
fn an_object_of_a_type_that_may_not_have_it_is_an_error() {
    let why = "which only a SET OF may have of which the type of the items is a SEQUENCE of two \
               members, neither OPTIONAL nor DEFAULT, with no extension marker, of which the first \
               is of an ENUMERATED or of one of IA5String, ISO646String, VisibleString, \
               NumericString, PrintableString, BMPString, UniversalString and UTF8String (X.697 \
               17.2)";

    for body in [
        "T ::= [JER:OBJECT] SEQUENCE OF SEQUENCE { k UTF8String, v INTEGER }",
        "T ::= [JER:OBJECT] SET OF SEQUENCE { k INTEGER, v INTEGER }",
        "T ::= [JER:OBJECT] SET OF SEQUENCE { k UTF8String, v INTEGER, w INTEGER }",
        "T ::= [JER:OBJECT] SET OF SEQUENCE { k UTF8String, v INTEGER OPTIONAL }",
        "T ::= [JER:OBJECT] SET OF SEQUENCE { k UTF8String, v INTEGER, ... }",
    ] {
        assert_eq!(
            error_of(&module(body)),
            instruction_error("T", "OBJECT", why, 2, 12),
            "{body}"
        );
    }
}

#[test]
fn alternatives_of_a_choice_that_is_unwrapped_that_are_not_told_apart_are_an_error() {
    for (body, why, line) in [
        (
            "T ::= [JER:UNWRAPPED] CHOICE { a INTEGER, b REAL (WITH COMPONENTS {..., base (10)}) }",
            "and its alternatives 'a' and 'b' may both be written as a number, which only one may \
             be (X.697 19.2.2)",
            2,
        ),
        (
            "T ::= [JER:UNWRAPPED] CHOICE { a BOOLEAN, b NULL, c UTF8String, d VisibleString }",
            "and its alternatives 'c' and 'd' may both be written as a string, which only one may \
             be (X.697 19.2.2)",
            2,
        ),
        (
            "T ::= [JER:UNWRAPPED] CHOICE { a SEQUENCE { x INTEGER, y INTEGER OPTIONAL }, b \
             SEQUENCE { x INTEGER } }",
            "and its alternatives 'a' and 'b' are written as objects that are not told apart: \
             neither has a member that must be there of a name the other has no member of (X.697 \
             19.2.3)",
            2,
        ),
        (
            "T ::= [JER:UNWRAPPED] CHOICE { a SEQUENCE { x INTEGER, ... }, b SEQUENCE { y INTEGER \
             } }",
            "and its alternative 'a' is written as an object, as another is, but is not a SEQUENCE \
             or a SET with no extension marker, which it must then be (X.697 19.2.3)",
            2,
        ),
        (
            "T ::= [JER:UNWRAPPED] CHOICE { a INTEGER, b ANY }",
            "and its alternative 'b' is of an open type or of an extensible CHOICE that is \
             UNWRAPPED, which it may not be (X.697 19.2.4)",
            2,
        ),
        (
            "U ::= [JER:UNWRAPPED] CHOICE { a INTEGER, ... }\n\
             T ::= [JER:UNWRAPPED] CHOICE { a U, b BOOLEAN }",
            "and its alternative 'a' is of an open type or of an extensible CHOICE that is \
             UNWRAPPED, which it may not be (X.697 19.2.4)",
            3,
        ),
    ] {
        assert_eq!(
            error_of(&module(body)),
            instruction_error("T", "UNWRAPPED", why, line, 12),
            "{body}"
        );
    }
}

/// The constraints of a REAL that leave out minus zero, the infinities
/// and NaN, which are written as strings (X.697 23.2), make it a number
/// only, if they are JER-visible: single values of plus zero, `WITH
/// COMPONENTS` on its base, of single values and value ranges, which have
/// no special value and no zero (X.680 21.5 NOTE 2), and the unions and
/// intersections of those, through references and `INCLUDES` (X.697
/// 7.2.1). A value range of a REAL is not JER-visible (7.2.2 m), nor what
/// follows EXCEPT (7.2.6), nor an extensible constraint (7.2.2 g).
#[test]
fn a_real_is_a_number_only_if_its_jer_visible_constraints_leave_out_the_special_values() {
    let choice = |constraint: &str| {
        module(&format!(
            "ten INTEGER ::= 10\n\
             Number ::= REAL (0 | WITH COMPONENTS {{..., base (10)}})\n\
             T ::= [JER:UNWRAPPED] CHOICE {{ a REAL {constraint}, b UTF8String }}"
        ))
    };

    for constraint in [
        "(0)",
        "(0 | WITH COMPONENTS {..., base (10)})",
        "(0 | WITH COMPONENTS {..., base (2)})",
        "(WITH COMPONENTS {..., base (10)})",
        "(0 | WITH COMPONENTS {..., base (2..10)})",
        "(0 | WITH COMPONENTS {..., base (10..MAX)})",
        "(0 | WITH COMPONENTS {..., base (2<..MAX)})",
        "(0 | WITH COMPONENTS {..., base (MIN..<10)})",
        "(0 | WITH COMPONENTS {..., base (ten)})",
        "(0 | WITH COMPONENTS {..., base (2 | 10 EXCEPT 10)})",
        "(0 | WITH COMPONENTS { mantissa (1..9), base (10), exponent (0..3) })",
        "(WITH COMPONENTS {..., base (10)} ^ (0..1))",
        "(WITH COMPONENTS {..., base (10)}) (0..1)",
        "(INCLUDES Number)",
        "(Number)",
    ] {
        let nodes = compiled(&choice(constraint));

        // A number, and a string.
        assert!(nodes.contains("[68,[0,4,8]]"), "{constraint}: {nodes}");
    }

    // Through a reference.
    let nodes = compiled(&module(
        "Number ::= REAL (0 | WITH COMPONENTS {..., base (10)})\n\
         T ::= [JER:UNWRAPPED] CHOICE { a Number, b UTF8String }",
    ));

    assert!(nodes.contains("[68,[0,4,8]]"), "{nodes}");

    let why = "and its alternatives 'a' and 'b' may both be written as a string, which only one may \
               be (X.697 19.2.2); 'a' is a REAL, which is written as a string for minus zero, the \
               infinities and NaN unless its JER-visible constraints leave them out, as those of \
               REAL (0 | WITH COMPONENTS {..., base (10)}) do; a value range of a REAL, what \
               follows EXCEPT and a constraint with an extension marker are not JER-visible \
               (X.697 7.2, 23.2)";

    for constraint in [
        "",
        // Of which no value range is JER-visible, and in which minus zero,
        // which is greater than every negative number and less than plus
        // zero (X.680 51.4.2 NOTE), is.
        "(MINUS-INFINITY<..<PLUS-INFINITY)",
        "(-1e300..1e300)",
        "(MIN..MAX)",
        // Of which none is either, though minus zero is not in them.
        "(0<..<PLUS-INFINITY)",
        "(0..1e300)",
        "(1 | 2)",
        "(0 | 1)",
        // What follows EXCEPT is ignored.
        "(ALL EXCEPT -0)",
        "(-0 EXCEPT -0 | 0)",
        // Minus zero and the special values themselves.
        "(0 | -0)",
        "(-0)",
        "(PLUS-INFINITY)",
        "(WITH COMPONENTS {..., base (10)} | NOT-A-NUMBER)",
        // A constraint with an extension marker.
        "(0, ...)",
        "(WITH COMPONENTS {..., base (10)}, ...)",
        "(0 | WITH COMPONENTS {..., base (10, ...)})",
        // A WITH COMPONENTS of no value of the base.
        "(0 | WITH COMPONENTS {..., mantissa (1..9)})",
    ] {
        assert_eq!(
            error_of(&choice(constraint)),
            instruction_error("T", "UNWRAPPED", why, 4, 12),
            "{constraint}"
        );
    }

    let nodes = compiled(&module(
        "T ::= [JER:UNWRAPPED] CHOICE { a REAL (MINUS-INFINITY<..<PLUS-INFINITY), b BOOLEAN }",
    ));

    // A number and a string, of a REAL with no other string beside it.
    assert!(nodes.contains("[68,[0,12,2]]"), "{nodes}");
}

#[test]
fn a_member_that_may_not_be_there_of_an_array_that_is_null_is_an_error() {
    let why = |member: &str| {
        format!(
            "and its member '{member}', which may not be there, is of an open type, of an \
             extensible CHOICE that is UNWRAPPED or of a type written as null, which it may not be \
             (X.697 14.2)"
        )
    };

    for (body, line) in [
        (
            "T ::= [JER:ARRAY] SEQUENCE { a INTEGER, b NULL OPTIONAL }",
            2,
        ),
        (
            "T ::= [JER:ARRAY] SEQUENCE { a INTEGER, b ANY OPTIONAL }",
            2,
        ),
        (
            "U ::= [JER:UNWRAPPED] CHOICE { a NULL, b INTEGER }\n\
             T ::= [JER:ARRAY] SEQUENCE { a INTEGER, ..., b U }",
            3,
        ),
    ] {
        assert_eq!(
            error_of(&module(body)),
            instruction_error("T", "ARRAY", &why("b"), line, 12),
            "{body}"
        );
    }
}

#[test]
fn names_and_texts_given_twice_are_an_error() {
    assert_eq!(
        error_of(&module(
            "T ::= SEQUENCE { a INTEGER, b [JER:NAME AS \"a\"] INTEGER }"
        )),
        instruction_error(
            "T.b",
            "NAME AS \"a\"",
            "and two members of the type it is a member of are then named \"a\" in JSON, which \
             they may not be (X.697 16.2)",
            2,
            36
        )
    );
    assert_eq!(
        error_of(&module(
            "T ::= SEQUENCE { aB INTEGER, a-b [JER:NAME AS LOWERCAMELCASED] INTEGER }"
        )),
        instruction_error(
            "T.a-b",
            "NAME AS LOWERCAMELCASED",
            "and two members of the type it is a member of are then named \"aB\" in JSON, which \
             they may not be (X.697 16.2)",
            2,
            39
        )
    );

    for (body, written, why) in [
        (
            "T ::= [JER:TEXT c AS \"C\"] ENUMERATED { a, b }",
            "TEXT c AS \"C\"",
            "and the ENUMERATED has no item 'c' (X.697 18.2.2)",
        ),
        (
            "T ::= [JER:TEXT a AS \"A\", a AS \"B\"] ENUMERATED { a, b }",
            "TEXT a AS \"A\", a AS \"B\"",
            "which names 'a' twice (X.697 18.2.2)",
        ),
        (
            "T ::= [JER:TEXT a AS \"b\"] ENUMERATED { a, b }",
            "TEXT a AS \"b\"",
            "which writes two items as \"b\" (X.697 18.2.3)",
        ),
        (
            "T ::= [JER:TEXT ALL AS UPPERCAMELCASED] ENUMERATED { a-b, aB }",
            "TEXT ALL AS UPPERCAMELCASED",
            "which writes two items as \"AB\" (X.697 18.2.3)",
        ),
        (
            "T ::= [JER:TEXT ALL AS \"x\"] ENUMERATED { a, b }",
            "TEXT ALL AS \"x\"",
            "of which ALL is given a text, and not a keyword (X.697 18.2.2)",
        ),
        (
            "T ::= [JER:TEXT ALL AS UPPERCASED, ALL AS LOWERCASED] ENUMERATED { a, b }",
            "TEXT ALL AS UPPERCASED, ALL AS LOWERCASED",
            "which names 'ALL' twice (X.697 18.2.2)",
        ),
    ] {
        assert_eq!(
            error_of(&module(body)),
            instruction_error("T", written, why, 2, 12),
            "{body}"
        );
    }
}

#[test]
fn what_is_not_read_is_an_error_that_tells_so() {
    for (text, message) in [
        (
            module("T ::= SEQUENCE { a [JER:NAME AS x] INTEGER }"),
            "The new name or text of a JER encoding instruction is supported as a string in quotes, \
             as \"name\", only, at line 2, column 33.",
        ),
        (
            module("T ::= INTEGER\nENCODING-CONTROL JER [ARRAY] SEQUENCE OF"),
            "SEQUENCE OF is not a target of a JER encoding instruction, which is one of ALL, \
             CHOICE, ENUMERATED, OCTET STRING, SEQUENCE, SET OF and ALL IMPORTS FROM a module \
             (X.697 12), at line 3, column 30.",
        ),
        (
            module("T ::= INTEGER\nENCODING-CONTROL JER [UNWRAPPED] ALL IMPORTS FROM Other"),
            "Module 'M' assigns the JER encoding instruction 'UNWRAPPED' to the types it imports \
             from module 'Other', which it imports none from (X.697 12.4.2), at line 3, column \
             23.",
        ),
        (
            module(
                "T ::= INTEGER\nENCODING-CONTROL JER [BASE64] OCTET STRING\n\
                 ENCODING-CONTROL JER [ARRAY] SEQUENCE",
            ),
            "Module has two encoding control sections of JER, and a module has one of an encoding \
             reference at most (X.680 54.4), at line 4, column 1.",
        ),
        (
            module("T ::= INTEGER\nENCODING-CONTROL TAG [BASE64] OCTET STRING"),
            "The encoding reference of an encoding control section shall not be TAG (X.680 54.3), \
             at line 3, column 1.",
        ),
        (
            module("P{X} ::= SEQUENCE { x X }\nT ::= P{[JER:BASE64] OCTET STRING}"),
            "JER encoding instructions in prefixes of an actual parameter are not supported, at \
             line 3, column 14.",
        ),
    ] {
        assert_eq!(error_of(&text), message, "{text}");
    }
}
