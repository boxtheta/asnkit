// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! A type defined by itself alone is an error, as the runtimes refuse
//! it, and so are a type of which no value ends, and constraints that
//! permit no value, which the runtimes would take for none. What is
//! valid but likely to cause trouble is a warning: a type that refers to
//! itself.

use asnkit_compiler::{CompileOptions, Input, Warning, compile, compile_to_asni_with_warnings};
use std::fs;
use std::path::PathBuf;

/// A module of `types`, one on each line from the second.
fn module(types: &str) -> Input {
    Input::String(format!(
        "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{types}\nEND\n"
    ))
}

fn warnings_of(types: &str) -> Vec<Warning> {
    compile_to_asni_with_warnings(&module(types), &CompileOptions::default())
        .unwrap()
        .warnings
}

fn kinds_of(types: &str) -> Vec<String> {
    warnings_of(types)
        .into_iter()
        .map(|warning| warning.kind)
        .collect()
}

fn error_of(types: &str) -> String {
    let error = compile(&module(types)).unwrap_err();

    assert_eq!(error.kind, "CompileError");

    error.message
}

#[test]
fn a_type_that_is_only_itself_is_an_error() {
    assert_eq!(
        error_of("A ::= A"),
        "Type 'A' in module 'Foo' is defined by itself, at line 2, column 1."
    );

    // With a tag, or a constraint, it is still nothing else.
    assert_eq!(
        error_of("A ::= [0] A"),
        "Type 'A' in module 'Foo' is defined by itself, at line 2, column 1."
    );

    // Through other types, which are told in the order they refer to
    // one another.
    assert_eq!(
        error_of("X ::= A\nA ::= C (1..2)\nB ::= A\nC ::= B"),
        "Type 'A' in module 'Foo' is defined by itself, through 'C' and 'B', at line 3, \
         column 1."
    );
}

#[test]
fn a_type_defined_by_itself_is_refused_before_it_is_followed() {
    // These were followed without end.
    assert!(error_of("A ::= B (1..2)\nB ::= A").contains("is defined by itself"));
    assert!(
        error_of("S ::= SEQUENCE { a A DEFAULT 1 }\nA ::= B\nB ::= A")
            .contains("is defined by itself")
    );
}

#[test]
fn a_type_that_is_only_itself_once_parameters_are_given_is_an_error() {
    assert_eq!(
        error_of("P{X} ::= X\nA ::= P{A}"),
        "Type 'A' in module 'Foo' is defined by itself, at line 3, column 1."
    );
}

#[test]
fn a_type_defined_by_itself_across_modules_names_the_modules() {
    let error = compile(&Input::String(
        "Foo DEFINITIONS ::= BEGIN IMPORTS B FROM Bar; A ::= B END\n\
         Bar DEFINITIONS ::= BEGIN IMPORTS A FROM Foo; B ::= A END\n"
            .to_string(),
    ))
    .unwrap_err();

    assert_eq!(
        error.message,
        "Type 'Foo.A' is defined by itself, through 'Bar.B', at line 1, column 47."
    );
}

#[test]
fn components_of_itself_is_an_error() {
    assert_eq!(
        error_of("S ::= SEQUENCE { a INTEGER, COMPONENTS OF S }"),
        "Type 'S' in module 'Foo' takes COMPONENTS OF itself, at line 2, column 1."
    );
    assert_eq!(
        error_of("T ::= SEQUENCE { COMPONENTS OF U }\nU ::= SEQUENCE { COMPONENTS OF T }"),
        "Type 'T' in module 'Foo' takes COMPONENTS OF itself, through 'U', at line 2, column 1."
    );
}

#[test]
fn a_type_that_refers_to_itself_is_told_of() {
    let warnings = warnings_of("List ::= SEQUENCE { head INTEGER, tail List OPTIONAL }");

    assert_eq!(
        warnings,
        [Warning {
            kind: "RecursiveType".to_string(),
            message: "Type 'List' in module 'Foo' refers to itself, at line 2, column 1: its \
                      values nest as deep as the data has them, and asnkit decodes no more \
                      than 128 levels of nesting."
                .to_string(),
        }]
    );

    // Through a SEQUENCE OF, which may be empty.
    assert_eq!(
        kinds_of("Tree ::= SEQUENCE { value INTEGER, children SEQUENCE OF Tree }"),
        ["RecursiveType"]
    );
}

#[test]
fn types_that_refer_to_one_another_are_told_of_once() {
    let warnings =
        warnings_of("A ::= CHOICE { b B, n NULL }\nB ::= SEQUENCE { a A }\nC ::= SEQUENCE { b B }");

    assert_eq!(warnings.len(), 1);
    assert_eq!(
        warnings[0].message,
        "Types 'A' and 'B' in module 'Foo' refer to each other, at line 2, column 1: their \
         values nest as deep as the data has them, and asnkit decodes no more than 128 levels \
         of nesting."
    );
}

#[test]
fn a_long_list_of_types_is_cut_short() {
    let types: Vec<String> = (0..8)
        .map(|n| format!("T{n} ::= SEQUENCE {{ next T{} OPTIONAL }}", (n + 1) % 8))
        .collect();
    let warnings = warnings_of(&types.join("\n"));

    assert!(
        warnings[0]
            .message
            .starts_with("Types 'T0', 'T1', 'T2', 'T3', 'T4' and 3 more in module 'Foo' refer")
    );
}

#[test]
fn a_type_of_which_every_value_holds_another_is_an_error() {
    assert_eq!(
        error_of("Never ::= SEQUENCE { next Never }"),
        "Type 'Never' in module 'Foo' has no finite value, as each of its values would hold \
         another, at line 2, column 1."
    );

    for types in [
        "C ::= CHOICE { a C, b SEQUENCE { c C } }",
        "L ::= SEQUENCE { items SEQUENCE (SIZE (1..MAX)) OF L }",
        "S ::= SET { a INTEGER, s S }",
        // A member after the extension additions is in the root.
        "S ::= SEQUENCE { a INTEGER, ..., b BOOLEAN OPTIONAL, ..., s S }",
        // Once a parameterized type is given its parameters.
        "P{X} ::= SEQUENCE { x X }\nQ ::= P{Q}",
    ] {
        assert!(error_of(types).contains("has no finite value"), "{types}");
    }

    assert_eq!(
        error_of("Ping ::= SEQUENCE { pong Pong }\nPong ::= SEQUENCE { ping Ping }"),
        "Types 'Ping' and 'Pong' in module 'Foo' have no finite value, as each of their values \
         would hold another, at line 2, column 1."
    );
}

#[test]
fn a_type_with_a_way_out_has_values() {
    for types in [
        "S ::= SEQUENCE { s S OPTIONAL }",
        "S ::= SEQUENCE { a INTEGER DEFAULT 0, s S DEFAULT { a 1 } }",
        "S ::= SEQUENCE { a INTEGER, ..., s S }",
        "S ::= SEQUENCE { a INTEGER, ..., [[ s S ]] }",
        "C ::= CHOICE { c C, n NULL }",
        // An alternative that is not known may be what a value is.
        "C ::= CHOICE { c C, ... }",
        "L ::= SEQUENCE { items SEQUENCE (SIZE (0..2)) OF L }",
        "L ::= SEQUENCE { items SEQUENCE (SIZE (1..2, ...)) OF L }",
    ] {
        assert_eq!(kinds_of(types), ["RecursiveType"], "{types}");
    }
}

#[test]
fn only_the_types_that_hold_themselves_are_told_of() {
    // Message has no value as Never has none, and A refers to itself but
    // would have one if Never did, so Never is what is told.
    assert_eq!(
        error_of(
            "Message ::= SEQUENCE { never Never }\nNever ::= SEQUENCE { next Never }\n\
             A ::= SEQUENCE { a A OPTIONAL, never Never }",
        ),
        "Type 'Never' in module 'Foo' has no finite value, as each of its values would hold \
         another, at line 3, column 1."
    );

    // Of a group, those that have none of themselves.
    assert!(
        error_of("A ::= CHOICE { b B, n NULL }\nB ::= SEQUENCE { a A, b B }")
            .starts_with("Type 'B' in module 'Foo' has no finite value")
    );
}

#[test]
fn constraints_that_permit_no_value_are_an_error() {
    let cases = [
        (
            "I ::= INTEGER (5..1)",
            "Type 'I' in module 'Foo' permits no value, as its constraints have none in \
             common, at line 2, column 1.",
        ),
        // With those of the type it refers to.
        (
            "J ::= INTEGER (0..5)\nK ::= J (10..20)",
            "Type 'K' in module 'Foo' permits no value, as its constraints have none in \
             common, at line 3, column 1.",
        ),
        (
            "S ::= IA5String (SIZE (3..1))",
            "Type 'S' in module 'Foo' permits no value, as its constraints have none in \
             common, at line 2, column 1.",
        ),
        // Single values of a string, of which none is of its size or of
        // its alphabet.
        (
            "U ::= UTF8String (\"abc\") (SIZE (1))",
            "Type 'U' in module 'Foo' permits no value, as its constraints have none in \
             common, at line 2, column 1.",
        ),
        (
            "V ::= IA5String ((\"a\" | \"b\") ^ FROM (\"c\"))",
            "Type 'V' in module 'Foo' permits no value, as its constraints have none in \
             common, at line 2, column 1.",
        ),
        // In a member, where it is.
        (
            "T ::= SEQUENCE {\n  a INTEGER,\n  b SEQUENCE OF INTEGER (1..2 ^ 3..4)\n}",
            "The type of 'T.b[]' in module 'Foo' permits no value, as its constraints have \
             none in common, at line 4, column 3.",
        ),
        // In a WITH COMPONENTS, of a component each value has: one that
        // is not OPTIONAL, or is PRESENT, as an OPTIONAL one is in a full
        // specification (X.680 51.8.10.3), or the one alternative a CHOICE
        // has left.
        (
            "S ::= SEQUENCE { s IA5String } (WITH COMPONENTS { s (\"a\" ^ \"b\") })",
            "Type 'S' in module 'Foo' permits no value, as its constraints have none in \
             common, at line 2, column 1.",
        ),
        (
            "T0 ::= SEQUENCE { n INTEGER OPTIONAL }\n\
             T ::= T0 (WITH COMPONENTS { n (1 ^ 2) })",
            "Type 'T' in module 'Foo' permits no value, as its constraints have none in \
             common, at line 3, column 1.",
        ),
        (
            "C ::= CHOICE { a INTEGER, b BOOLEAN } (WITH COMPONENTS { a (1 ^ 2) })",
            "Type 'C' in module 'Foo' permits no value, as its constraints have none in \
             common, at line 2, column 1.",
        ),
        (
            "W ::= SEQUENCE { i SEQUENCE { n INTEGER } }\n\
             (WITH COMPONENTS { i (WITH COMPONENTS { n (1 ^ 2) }) })",
            "Type 'W' in module 'Foo' permits no value, as its constraints have none in \
             common, at line 2, column 1.",
        ),
        // In a field of an object class, which the types that use it take.
        (
            "C ::= CLASS {\n  &Type,\n  &id INTEGER (5..1) UNIQUE\n}\n\
             X ::= SEQUENCE { id C.&id }",
            "The type of 'C.&id' in module 'Foo' permits no value, as its constraints have \
             none in common, at line 4, column 3.",
        ),
    ];

    for (types, message) in cases {
        assert_eq!(error_of(types), message, "{types}");
    }

    // A root that has none but is extensible permits what is not in it,
    // and an empty SEQUENCE OF is a value.
    assert!(warnings_of("I ::= INTEGER (5..1, ...)").is_empty());
    assert!(
        warnings_of("U ::= UTF8String (\"a\" ^ \"b\", ...)")
            .iter()
            .all(|warning| warning.message.contains("which no runtime checks"))
    );
    assert!(warnings_of("L ::= SEQUENCE (SIZE (0)) OF INTEGER").is_empty());

    // A component that may be absent, an alternative of a CHOICE that
    // may not be the one, another alternative of the WITH COMPONENTS, and
    // elements of which there may be none, leave values.
    for types in [
        "T ::= SEQUENCE { n INTEGER OPTIONAL } (WITH COMPONENTS { ..., n (1 ^ 2) })",
        "C ::= CHOICE { a INTEGER, b BOOLEAN } (WITH COMPONENTS { ..., a (1 ^ 2) })",
        "U ::= SEQUENCE { n INTEGER } (WITH COMPONENTS { n (1 ^ 2) } | WITH COMPONENTS { n \
         (3) })",
        "L ::= SEQUENCE OF INTEGER\nM ::= L (WITH COMPONENT (1 ^ 2))",
    ] {
        let text = format!("Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{types}\nEND\n");

        assert!(compile(&Input::String(text)).is_ok(), "{types}");
    }
}

#[test]
fn a_specification_with_nothing_wrong_has_no_warnings() {
    assert!(
        warnings_of(
            "Question ::= SEQUENCE { id INTEGER (0..255), question IA5String (SIZE (1..64)) }\n\
             Answer ::= CHOICE { yes NULL, no NULL, items SEQUENCE OF Question }"
        )
        .is_empty()
    );
}

#[test]
fn a_warning_tells_the_file_it_is_in() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("checks");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("list.asn");
    fs::write(
        &path,
        "Foo DEFINITIONS ::= BEGIN\n\nList ::= SEQUENCE { tail List OPTIONAL }\nEND\n",
    )
    .unwrap();

    let compiled = compile_to_asni_with_warnings(
        &Input::Files {
            paths: vec![path.clone()],
            encoding: "utf-8".to_string(),
        },
        &CompileOptions::default(),
    )
    .unwrap();

    assert!(compiled.warnings[0].message.starts_with(&format!(
        "Type 'List' in module 'Foo' refers to itself, in '{}' at line 3, column 1:",
        path.display()
    )));
}

/// The members of a SEQUENCE or a SET have distinct names, with those of
/// COMPONENTS OF, of groups and after the extension marker (X.680 25.14,
/// which 27.4 takes for a SET), and so have the alternatives of a CHOICE
/// (29.10). Two of one name compiled, and a value took one of them.
#[test]
fn two_members_of_one_name_are_an_error() {
    for (types, expected) in [
        (
            "S ::= SEQUENCE { a INTEGER, a BOOLEAN }",
            "Type 'S' in module 'Foo' has two members named 'a', which a SEQUENCE may not have \
             (X.680 25.14), the first at line 2, column 18, and the second, at line 2, column 29.",
        ),
        (
            "S ::= SET { a INTEGER, b BOOLEAN, ..., a NULL }",
            "Type 'S' in module 'Foo' has two members named 'a', which a SET may not have (X.680 \
             25.14 and 27.4), the first at line 2, column 13, and the second, at line 2, column \
             40.",
        ),
        (
            "S ::= CHOICE { a INTEGER, ..., [[ b NULL, a BOOLEAN ]] }",
            "Type 'S' in module 'Foo' has two alternatives named 'a', which a CHOICE may not have \
             (X.680 29.10), the first at line 2, column 16, and the second, at line 2, column 43.",
        ),
        (
            "T ::= SEQUENCE { a INTEGER }\nS ::= SEQUENCE { COMPONENTS OF T, a BOOLEAN }",
            "Type 'S' in module 'Foo' has two members named 'a', which a SEQUENCE may not have \
             (X.680 25.14), the first at line 2, column 18, and the second, at line 3, column 35.",
        ),
        (
            "S ::= SEQUENCE { x SEQUENCE OF CHOICE { a INTEGER, a NULL } }",
            "Type 'S.x[]' in module 'Foo' has two alternatives named 'a', which a CHOICE may not \
             have (X.680 29.10), the first at line 2, column 41, and the second, at line 2, column \
             52.",
        ),
    ] {
        assert_eq!(error_of(types), expected, "{types}");
    }

    // The members of different types may have one name.
    assert!(
        compile(&module(
            "S ::= SEQUENCE { a INTEGER, b SEQUENCE { a INTEGER }, c CHOICE { a NULL } }"
        ))
        .is_ok()
    );
}

/// The members of the compiled type `name` of module `module` of
/// `input`, by their names, with those of the types of the members in
/// braces, as `m{b x}`.
fn compiled_members(input: &Input, module: &str, name: &str) -> String {
    fn names(type_: &serde_json::Value) -> String {
        // [15, [0, members...]], each [4, name, type, ...]
        let Some(members) = type_.get(1).and_then(|members| members.as_array()) else {
            return String::new();
        };

        members[1..]
            .iter()
            .map(|member| {
                let inner = match member[2][0].as_u64() {
                    Some(15..=17) => format!("{{{}}}", names(&member[2])),
                    Some(18 | 19) => format!("[{}]", names(&member[2][1])),
                    _ => String::new(),
                };

                format!("{}{inner}", member[1].as_str().unwrap_or("?"))
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    let nodes = compile(input).unwrap_or_else(|error| panic!("{error}"));
    let modules = nodes[1].as_array().unwrap();
    let found = modules[1..]
        .iter()
        .find(|node| node[1] == module)
        .and_then(|node| {
            node[2].as_array().unwrap()[1..]
                .iter()
                .find(|t| t[1] == name)
        })
        .unwrap_or_else(|| panic!("no {module}.{name} in {nodes}"));

    names(&found[2])
}

/// What COMPONENTS OF takes in is taken in at any depth, once for each
/// type, with the names in it looked up in the module it is written in
/// and with the actual parameters it is given (X.680 25.5, X.683 9). One
/// in a type in a type was left in what was compiled, which no runtime
/// loads; one of another module had its names looked up in the module
/// that took it in, which gave other members, or refused the module; one
/// of a parameterized type was taken without its actual parameters.
#[test]
fn components_of_takes_in_the_members_of_the_type_it_names_where_it_is() {
    let two = |m1: &str, m2: &str| {
        Input::String(format!(
            "M1 DEFINITIONS ::= BEGIN\nIMPORTS A FROM M2;\n{m1}\nEND\n\
             M2 DEFINITIONS ::= BEGIN\n{m2}\nEND\n"
        ))
    };

    // Of another module, in a type in a type, where M1 has a B of its own:
    // a false error of two members named x, and in what was compiled B of
    // M1, which made the members y and x.
    let input = two(
        "B ::= SEQUENCE { x INTEGER }\nD ::= SEQUENCE { COMPONENTS OF A }",
        "A ::= SEQUENCE { m SEQUENCE { COMPONENTS OF B, x INTEGER } }\nB ::= SEQUENCE { b INTEGER }",
    );

    assert_eq!(compiled_members(&input, "M1", "D"), "m{b x}");

    // The types of the members are those of the module they are written
    // in, which M1 did not have.
    let input = two(
        "B ::= SEQUENCE { y INTEGER }\nD ::= SEQUENCE { COMPONENTS OF A, d A }",
        "A ::= SEQUENCE { m B, n C, o INTEGER (0..max) DEFAULT max }\n\
         B ::= SEQUENCE { b INTEGER }\nC ::= BOOLEAN\nmax INTEGER ::= 3",
    );
    let nodes = compile(&input).unwrap().to_string();

    assert_eq!(compiled_members(&input, "M1", "D"), "m n o d");
    assert!(
        nodes.contains(r#"[4,"m",[11,"B",null,null,null,null,null,null,null,null,null,"M2"]]"#)
            && nodes.contains(r#"[4,"o",[12,null,null,null,[0,[6,0,3]]"#),
        "{nodes}"
    );

    // In a module of its own, in a type in a type, and in an element.
    let input = module(
        "B ::= SEQUENCE { b INTEGER, ..., c INTEGER }\n\
         A ::= SEQUENCE { m SEQUENCE { COMPONENTS OF B, x INTEGER }, \
         l SEQUENCE OF SEQUENCE { COMPONENTS OF B } }",
    );

    assert_eq!(compiled_members(&input, "Foo", "A"), "m{b x} l[b]");

    // With its actual parameters: the dummy T is INTEGER, and not the
    // type T of the module.
    let input = module(
        "P {X} ::= SEQUENCE { a X }\nS ::= SEQUENCE { COMPONENTS OF P {INTEGER}, b BOOLEAN }\n\
         T ::= SEQUENCE { s S DEFAULT { a 1, b TRUE } }\nQ {T} ::= SEQUENCE { a T }\n\
         R ::= SEQUENCE { COMPONENTS OF Q {BOOLEAN} }",
    );

    assert_eq!(compiled_members(&input, "Foo", "S"), "a b");
    assert_eq!(compiled_members(&input, "Foo", "R"), "a");
    assert!(
        error_of(
            "P {X} ::= SEQUENCE { a X }\nS ::= SEQUENCE { COMPONENTS OF P {INTEGER}, b BOOLEAN }\n\
             T ::= SEQUENCE { s S DEFAULT { a TRUE, b TRUE } }"
        )
        .starts_with("The default of 'T.s' in module 'Foo' is { a TRUE, b TRUE }, which has TRUE"),
    );

    // The runtime for Rust loads each.
    for input in [
        input,
        module("B ::= SEQUENCE { b INTEGER }\nA ::= SEQUENCE { m SEQUENCE { COMPONENTS OF B } }"),
    ] {
        let asni = asnkit_compiler::compile_to_asni(&input).unwrap();

        asnkitrt::runtime::Specification::from_asni(
            &asni,
            &asnkitrt::container::Checks::default(),
            asnkitrt::runtime::Options::new(asnkitrt::types::Codec::Der),
        )
        .unwrap();
    }

    // Itself, in a type in it, which ran out of memory.
    assert_eq!(
        error_of("A ::= SEQUENCE { x SEQUENCE { COMPONENTS OF A } }"),
        "Type 'A' in module 'Foo' takes COMPONENTS OF itself, in a type in it, in type 'A', at \
         line 2, column 1."
    );
}

/// `COMPONENTS OF` a type that is a sequence type by reference, as `A`
/// of `A ::= B`, through a tag or a constraint of its own, which are
/// ignored, or given actual parameters, as `I` of `I ::= P {INTEGER}`,
/// takes in the members of that sequence type (X.680 25.5): it took in
/// nothing, in silence, at the top of a type and in a type in a type. Of
/// a type written in place, which a syntax tree can not name, it is an
/// error that says so, where it was an extension marker, in silence.
#[test]
fn components_of_a_type_by_reference_takes_in_its_members() {
    let types = "B ::= SEQUENCE { a INTEGER, b BOOLEAN OPTIONAL, ..., x INTEGER }\n\
                 A ::= B\nC ::= [5] A (WITH COMPONENTS { ..., b ABSENT })\n\
                 P {T} ::= SEQUENCE { p T }\nI ::= P {INTEGER}\nJ ::= I\n\
                 PS {T} ::= SET { p T }\nK ::= PS {INTEGER}\nL ::= K\n\
                 R ::= SEQUENCE { COMPONENTS OF A, c NULL }\n\
                 S ::= SEQUENCE { m SEQUENCE { COMPONENTS OF C, c NULL } }\n\
                 T ::= SET { COMPONENTS OF L, c NULL }\n\
                 V ::= SEQUENCE { COMPONENTS OF J, c NULL }\n\
                 U ::= SEQUENCE { m SEQUENCE { COMPONENTS OF I } }";
    let input = module(types);

    assert_eq!(compiled_members(&input, "Foo", "R"), "a b c");
    assert_eq!(compiled_members(&input, "Foo", "S"), "m{a b c}");
    assert_eq!(compiled_members(&input, "Foo", "T"), "p c");
    assert_eq!(compiled_members(&input, "Foo", "V"), "p c");
    assert_eq!(compiled_members(&input, "Foo", "U"), "m{p}");

    // A value of it is checked as one of those members.
    assert!(compile(&module(&format!("{types}\nr R ::= {{ a 1, c NULL }}"))).is_ok());
    assert!(
        error_of(&format!("{types}\nr R ::= {{ a TRUE, c NULL }}"))
            .starts_with("Value 'r' in module 'Foo' is { a TRUE, c NULL }, which has TRUE for 'a'"),
    );

    let error = compile(&module(
        "I ::= SEQUENCE { COMPONENTS OF SEQUENCE { e INTEGER }, c NULL }",
    ))
    .unwrap_err();

    assert!(
        error.message.starts_with(
            "COMPONENTS OF a type written in place, as COMPONENTS OF SEQUENCE { ... }, is a form \
             asnkit does not read, a limit of asnkit: write the type in an assignment of its own, \
             as T ::= SEQUENCE { ... }, and COMPONENTS OF T"
        ),
        "{error}"
    );
}

/// `COMPONENTS OF` a dummy parameter takes in the members of the type
/// given for it, once the type is given its actual parameters, at the top
/// and in a type in a type, which was a false error, `Type 'T' not found`,
/// at base too, and in a module of AUTOMATIC TAGS, which was an error.
#[test]
fn components_of_a_dummy_parameter_takes_in_the_type_given() {
    let types = "P {T} ::= SEQUENCE { m SEQUENCE { COMPONENTS OF T, z BOOLEAN } }\n\
                 Q {T} ::= SET { COMPONENTS OF T, z BOOLEAN }\n\
                 A ::= SEQUENCE { a INTEGER, b BOOLEAN OPTIONAL }\n\
                 AS ::= SET { a INTEGER, b BOOLEAN OPTIONAL }\nS ::= P {A}\nR ::= Q {AS}";

    for tags in ["", "EXPLICIT TAGS", "IMPLICIT TAGS"] {
        let input = Input::String(format!("Foo DEFINITIONS {tags} ::= BEGIN\n{types}\nEND\n"));

        assert_eq!(compiled_members(&input, "Foo", "S"), "m{a b z}", "{tags}");
        assert_eq!(compiled_members(&input, "Foo", "R"), "a b z", "{tags}");
    }

    // In a module of AUTOMATIC TAGS, which was an error, the members are
    // given automatic tags once taken in (tests/tagging.rs).
    assert_eq!(compiled_members(&module(types), "Foo", "S"), "m{a b z}");
    // A type that takes in itself given other actual parameters, at each
    // level, which overflowed the stack once what is taken in at the
    // top was taken in again as the type was given them, meets the limit
    // of levels.
    let error = compile(&Input::String(
        "Foo DEFINITIONS ::= BEGIN\nP {T} ::= SEQUENCE { a T, m SEQUENCE { COMPONENTS OF P \
         {SEQUENCE OF T} } OPTIONAL }\nX ::= P {INTEGER}\nEND\n"
            .to_string(),
    ))
    .unwrap_err();

    assert!(
        error.message.contains(
            "is taken in by COMPONENTS OF with actual parameters more than 64 levels deep"
        ),
        "{error}"
    );
}

/// Every name in a member taken in by `COMPONENTS OF` from another module
/// is looked up in the module it is written in (X.680 25.5): its default,
/// the tag of its type and the named number its default names, which were
/// looked up in the module that takes it in, and compiled to 111 and [111]
/// where the module of the member has 5, in silence; the type and the
/// bound, which were right. And a type given as an actual parameter of a
/// type of another module taken in, as `COMPONENTS OF P {L}`, is looked up
/// where it is given, where it was looked up in the module of `P`.
#[test]
fn names_of_members_taken_in_from_another_module_are_looked_up_there() {
    use asnkitrt::container::Checks;
    use asnkitrt::runtime::{Options, Specification};
    use asnkitrt::types::Codec;

    let input = Input::String(
        "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nIMPORTS A, P FROM M2;\nv INTEGER ::= 111\n\
         T ::= BOOLEAN\nL ::= INTEGER\nS ::= SEQUENCE { COMPONENTS OF A }\n\
         N ::= SEQUENCE { m SEQUENCE { COMPONENTS OF A } }\n\
         Q ::= SEQUENCE { m SEQUENCE { COMPONENTS OF P {L}, q BOOLEAN } }\nEND\n\
         M2 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nv INTEGER ::= 5\nT ::= INTEGER\nL ::= BOOLEAN\n\
         A ::= SEQUENCE { a INTEGER DEFAULT v, f INTEGER (0..v) DEFAULT v, t T OPTIONAL, \
         g [v] INTEGER OPTIONAL, n INTEGER { x(v) } DEFAULT x }\nP {X} ::= SEQUENCE { t X }\nEND\n"
            .to_string(),
    );
    let asni = asnkit_compiler::compile_to_asni(&input).unwrap();
    let spec =
        Specification::from_asni(&asni, &Checks::default(), Options::new(Codec::Der)).unwrap();
    let json = |value: &asnkitrt::value::Value| format!("{value:?}");

    // At the top of a type, and in a type in a type.
    for (name, data) in [
        ("S", [0x30, 0x00].as_slice()),
        ("N", &[0x30, 0x02, 0xa0, 0x00]),
    ] {
        let decoded = json(&spec.decode_in("M1", name, data).unwrap());

        assert!(
            decoded.matches("Integer(5)").count() == 3 && !decoded.contains("111"),
            "{name}: {decoded}"
        );
    }

    // The tag [5] of g, and t an INTEGER.
    let nodes = compile(&input).unwrap().to_string();

    assert!(
        nodes.contains(r#"[4,"g",[12,null,[5,5,null,"IMPLICIT"]"#),
        "{nodes}"
    );

    // t of P {L} is the INTEGER L of M1.
    let value = asnkitrt::value::Value::Map(vec![(
        "m".into(),
        asnkitrt::value::Value::Map(vec![
            ("t".into(), asnkitrt::value::Value::Integer(5)),
            ("q".into(), asnkitrt::value::Value::Boolean(true)),
        ]),
    )]);

    assert_eq!(
        spec.encode_in("M1", "Q", &value).unwrap(),
        [0x30, 0x08, 0xa0, 0x06, 0x80, 0x01, 0x05, 0x81, 0x01, 0xff]
    );
}

/// A type given actual parameters in the type of a member taken in from
/// another module, at any depth, as `l SEQUENCE OF P{BOOLEAN}` and `m
/// SEQUENCE { n P{INTEGER} }`, is looked up in the module it is written
/// in: it was looked up in the module that takes the member in, which
/// gave it the `P` of that module in silence, or an error that there is
/// none (X.680 25.5, 13). And the values in the constraints of a type given
/// as an actual parameter, as `P{INTEGER (0..v)}`, are those of the module
/// it is given in, where they were those of the module of `P`.
#[test]
fn names_of_types_in_types_are_looked_up_where_they_are_written() {
    use asnkitrt::container::Checks;
    use asnkitrt::runtime::{Options, Specification};
    use asnkitrt::types::Codec;
    use asnkitrt::value::Value;

    let spec = |text: &str, codec: Codec| {
        let asni = asnkit_compiler::compile_to_asni(&Input::String(text.to_string()))
            .unwrap_or_else(|error| panic!("{error}"));

        Specification::from_asni(&asni, &Checks::default(), Options::new(Codec::Der))
            .and_then(|_| Specification::from_asni(&asni, &Checks::default(), Options::new(codec)))
            .unwrap()
    };
    let map = |members: Vec<(&str, Value<'static>)>| {
        Value::Map(
            members
                .into_iter()
                .map(|(name, value)| (name.to_string().into(), value))
                .collect(),
        )
    };
    let m2 = "M2 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nP{T} ::= SEQUENCE { x T }\n\
              A ::= SEQUENCE { l SEQUENCE OF P{BOOLEAN}, m SEQUENCE { n P{INTEGER} } }\nEND\n";
    let value = map(vec![
        (
            "l",
            Value::List(vec![map(vec![("x", Value::Boolean(true))])]),
        ),
        ("m", map(vec![("n", map(vec![("x", Value::Integer(1))]))])),
        ("c", Value::Null),
    ]);

    // With a P of its own in the module that takes them in, and without.
    for m1 in [
        "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN IMPORTS A FROM M2;\n\
         P{T} ::= SEQUENCE { wrong T, other NULL }\nS ::= SEQUENCE { COMPONENTS OF A, c NULL }\nEND\n",
        "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN IMPORTS A FROM M2;\n\
         S ::= SEQUENCE { COMPONENTS OF A, c NULL }\nEND\n",
    ] {
        for text in [format!("{m1}{m2}"), format!("{m2}{m1}")] {
            let spec = spec(&text, Codec::Der);
            let encoded = spec.encode_in("M1", "S", &value).unwrap();

            assert_eq!(spec.decode_in("M1", "S", &encoded).unwrap(), value);
        }
    }

    // PER of 2 in (0..3), of M1, is two bits; in (0..100), seven.
    let text = "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nIMPORTS P FROM M2;\nv INTEGER ::= 3\n\
                X ::= P{INTEGER (0..v)}\nY ::= P{SEQUENCE { a INTEGER (0..v) }}\nEND\n\
                M2 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nP{T} ::= SEQUENCE { x T }\n\
                v INTEGER ::= 100\nEND\n";
    let spec = spec(text, Codec::Per);

    assert_eq!(
        spec.encode_in("M1", "X", &map(vec![("x", Value::Integer(2))]))
            .unwrap(),
        [0x80]
    );
    assert_eq!(
        spec.encode_in(
            "M1",
            "Y",
            &map(vec![("x", map(vec![("a", Value::Integer(2))]))])
        )
        .unwrap(),
        [0x80]
    );
}

/// What COMPONENTS OF takes in is taken in once for each type: twelve
/// types that each take in two of the one before them, in types of their
/// members, are compiled, where it took time that doubled with each type,
/// and memory with it once taken in at any depth. More meet the limit of
/// what is copied (`compile::tests::components_of_in_one_another_meets_the_limit`).
#[test]
fn components_of_in_one_another_is_taken_in_once() {
    let mut types = String::from("A0 ::= SEQUENCE { a INTEGER OPTIONAL }\n");

    for i in 1..12 {
        types += &format!(
            "A{i} ::= SEQUENCE {{ x SEQUENCE {{ COMPONENTS OF A{} }}, \
             y SEQUENCE {{ COMPONENTS OF A{} }} }}\n",
            i - 1,
            i - 1
        );
    }

    assert!(compile(&module(&types)).is_ok());
}

/// `COMPONENTS OF` at the top of types takes in what it takes in, which is
/// counted as it is copied, as in the types of members: 70 types that
/// take in the 1000 members of one, and 363 that each take in the one
/// before, were refused over 65 536 members in all, which base compiled
/// (X.680 25.5), and so were 700 that each take in a hundred members each
/// with a type of two, over 131 072, where base compiled 2000 of them.
#[test]
fn components_of_at_the_top_of_types_is_counted_as_it_is_copied() {
    let members: Vec<String> = (0..1000)
        .map(|i| format!("m{i} INTEGER OPTIONAL"))
        .collect();
    let mut types = format!("W ::= SEQUENCE {{ {} }}\n", members.join(", "));

    for i in 0..70 {
        types += &format!("T{i} ::= SEQUENCE {{ COMPONENTS OF W }}\n");
    }

    assert!(compile(&module(&types)).is_ok());

    let mut types = String::from("A0 ::= SEQUENCE { m0 INTEGER }\n");

    for i in 1..363 {
        types += &format!(
            "A{i} ::= SEQUENCE {{ COMPONENTS OF A{}, m{i} INTEGER }}\n",
            i - 1
        );
    }

    assert!(compile(&module(&types)).is_ok());

    let members: Vec<String> = (0..100)
        .map(|i| format!("m{i} SEQUENCE {{ a INTEGER, b BOOLEAN }} OPTIONAL"))
        .collect();
    let mut types = format!("W ::= SEQUENCE {{ {} }}\n", members.join(", "));

    for i in 0..700 {
        types += &format!("T{i} ::= SEQUENCE {{ COMPONENTS OF W, z{i} NULL }}\n");
    }

    compile(&module(&types)).unwrap();
}

/// COMPONENTS OF takes in a sequence type into a SEQUENCE and a set type
/// into a SET (X.680 25.5, 27.2), also through a dummy parameter: one of
/// an INTEGER, a CHOICE, or a SET into a SEQUENCE compiled in silence.
#[test]
fn components_of_takes_in_a_type_of_its_kind() {
    for (types, kind, what) in [
        (
            "I ::= INTEGER\nS ::= SEQUENCE { COMPONENTS OF I }",
            "SEQUENCE",
            "an INTEGER",
        ),
        (
            "C ::= CHOICE { a NULL, b BOOLEAN }\nS ::= SEQUENCE { COMPONENTS OF C }",
            "SEQUENCE",
            "a CHOICE",
        ),
        (
            "T ::= SET { a NULL }\nS ::= SEQUENCE { COMPONENTS OF T }",
            "SEQUENCE",
            "a SET",
        ),
        (
            "T ::= SEQUENCE { a NULL }\nS ::= SET { COMPONENTS OF T }",
            "SET",
            "a SEQUENCE",
        ),
        (
            "T ::= SEQUENCE OF NULL\nS ::= SEQUENCE { x NULL, COMPONENTS OF T }",
            "SEQUENCE",
            "a SEQUENCE OF",
        ),
        (
            "P {T} ::= SEQUENCE { COMPONENTS OF T, z NULL }\nI ::= INTEGER\nS ::= P {I}",
            "SEQUENCE",
            "an INTEGER",
        ),
    ] {
        // Of a dummy parameter in a module of IMPLICIT TAGS, of which what
        // is taken in is tagged where it is taken in.
        let error = match types.starts_with("P {T}") {
            true => {
                compile(&Input::String(format!(
                    "Foo DEFINITIONS IMPLICIT TAGS ::= BEGIN\n{types}\nEND\n"
                )))
                .unwrap_err()
                .message
            }
            false => error_of(types),
        };
        let clause = match kind {
            "SET" => "X.680 27.2",
            _ => "X.680 25.5",
        };

        assert!(
            error.contains(&format!(
                "takes in {what}, where COMPONENTS OF in a {kind} takes in a {} type ({clause})",
                kind.to_lowercase()
            )),
            "{types}: {error}"
        );
    }
}

/// The root of a sequence type is also what is after its second extension
/// marker (X.680 25.5: "Only the RootComponentTypeList of the Type ... is
/// included"), which was left out.
#[test]
fn components_of_takes_in_the_root_after_the_second_marker() {
    let compiled = compile(&module(
        "T ::= SEQUENCE { a NULL, ..., b NULL, ..., c NULL }\nS ::= SEQUENCE { COMPONENTS OF T }",
    ))
    .unwrap()
    .to_string();
    let s = &compiled[compiled.find("\"S\"").unwrap()..];

    assert!(
        s.contains("\"a\"") && s.contains("\"c\"") && !s.contains("\"b\""),
        "{s}"
    );
}

/// A type written in place as the actual parameter of a dummy that
/// `COMPONENTS OF` takes in is taken in as a type by name is, and one of
/// another kind is the error of it (X.680 25.5): each was `Type 'SEQUENCE'
/// not found`, or `Type 'INTEGER' not found`.
#[test]
fn components_of_a_dummy_given_a_type_in_place_takes_it_in() {
    let module = |types: &str| {
        Input::String(format!(
            "Foo DEFINITIONS IMPLICIT TAGS ::= BEGIN\nP {{T}} ::= SEQUENCE {{ COMPONENTS OF T, z \
             NULL }}\nQ {{T}} ::= SET {{ m SET {{ COMPONENTS OF T }} }}\n\
             P0 {{T}} ::= SEQUENCE {{ a T }}\nR {{T}} ::= SEQUENCE {{ COMPONENTS OF P0 {{T}}, z \
             NULL }}\n{types}\nEND\n"
        ))
    };
    let input = module(
        "S ::= P {SEQUENCE { a INTEGER, b BOOLEAN }}\nU ::= Q {SET { a INTEGER }}\nV ::= R {INTEGER}",
    );

    assert_eq!(compiled_members(&input, "Foo", "S"), "a b z");
    assert_eq!(compiled_members(&input, "Foo", "U"), "m{a}");
    assert_eq!(compiled_members(&input, "Foo", "V"), "a z");

    for (types, what) in [
        ("S ::= P {INTEGER}", "an INTEGER"),
        ("S ::= P {SET { a INTEGER }}", "a SET"),
        ("S ::= P {CHOICE { a INTEGER }}", "a CHOICE"),
    ] {
        let error = compile(&module(types)).unwrap_err().message;

        assert!(
            error.contains(&format!(
                "takes in {what}, where COMPONENTS OF in a SEQUENCE takes in a sequence type \
                 (X.680 25.5)"
            )),
            "{types}: {error}"
        );
    }
}

/// `EXTENSIBILITY IMPLIED` "is equivalent to the textual insertion of an
/// extension marker ("...") in the definition of each type in the module
/// for which it is permitted" (X.680 13.4): of the module a type is
/// written in, whatever the order of the files and whatever module takes
/// its members in; and of an ENUMERATED too, which permits one (20.1), and
/// of the element of a SEQUENCE OF. The members taken into a module of
/// another kind were extensible in one order of the files alone, and an
/// ENUMERATED and the element of a SEQUENCE OF never.
#[test]
fn extensibility_implied_is_of_the_module_a_type_is_written_in() {
    use asnkitrt::container::Checks;
    use asnkitrt::runtime::{Options, Specification};
    use asnkitrt::types::Codec;
    use asnkitrt::value::Value;

    let uper = |text: &str, module: &str, name: &str, value: &Value| {
        let asni = asnkit_compiler::compile_to_asni(&Input::String(text.to_string()))
            .unwrap_or_else(|error| panic!("{error}"));
        let spec =
            Specification::from_asni(&asni, &Checks::default(), Options::new(Codec::Uper)).unwrap();

        spec.encode_in(module, name, value).unwrap()
    };
    let map = |members: Vec<(&str, Value<'static>)>| {
        Value::Map(
            members
                .into_iter()
                .map(|(name, value)| (name.to_string().into(), value))
                .collect(),
        )
    };
    let m1 = "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nIMPORTS W FROM M2;\n\
              A ::= SEQUENCE { COMPONENTS OF W, z BOOLEAN }\nEND\n";
    let m2 = "M2 DEFINITIONS AUTOMATIC TAGS EXTENSIBILITY IMPLIED ::= BEGIN\n\
              W ::= SEQUENCE { c SEQUENCE { p BOOLEAN }, e ENUMERATED { a, b } }\nEND\n";
    let value = map(vec![
        ("c", map(vec![("p", Value::Boolean(true))])),
        ("e", Value::Text("b".into())),
        ("z", Value::Boolean(true)),
    ]);

    // A is not extensible; c and e are: 0 1, 0 1, then 1.
    for text in [format!("{m1}{m2}"), format!("{m2}{m1}")] {
        assert_eq!(uper(&text, "M1", "A", &value), [0x58], "{text}");
    }

    let text = "M DEFINITIONS AUTOMATIC TAGS EXTENSIBILITY IMPLIED ::= BEGIN\n\
                E ::= ENUMERATED { a, b }\nS ::= SEQUENCE OF SEQUENCE { p BOOLEAN }\nEND\n";

    assert_eq!(uper(text, "M", "E", &Value::Text("b".into())), [0x40]);
    assert_eq!(
        uper(
            text,
            "M",
            "S",
            &Value::List(vec![map(vec![("p", Value::Boolean(true))])])
        ),
        [0x01, 0x40]
    );
}

/// The errors of `COMPONENTS OF` a dummy parameter name the dummy as the
/// type is written, and what it is given, with the type and its place, as
/// other errors do: they named the kind of a type written in place as if
/// it were the name of a type, `COMPONENTS OF 'CHOICE'`, or the type given,
/// and gave no place (A14 of review 7).
#[test]
fn errors_of_components_of_a_dummy_name_it_and_have_a_place() {
    for (types, expected) in [
        (
            "P{T} ::= SEQUENCE { COMPONENTS OF T, z NULL }\nE ::= P{CHOICE { a INTEGER }}",
            "COMPONENTS OF 'T' in module 'Foo' (given a CHOICE) takes in a CHOICE, where \
             COMPONENTS OF in a SEQUENCE takes in a sequence type (X.680 25.5), in type 'E', \
             at line 3, column 1.",
        ),
        (
            "W ::= CHOICE { a INTEGER }\nP{T} ::= SEQUENCE { COMPONENTS OF T, z NULL }\nE ::= P{W}",
            "COMPONENTS OF 'T' in module 'Foo' (given 'W') takes in a CHOICE, where COMPONENTS \
             OF in a SEQUENCE takes in a sequence type (X.680 25.5), in type 'E', at line 4, \
             column 1.",
        ),
    ] {
        assert_eq!(error_of(types), expected, "{types}");
    }
}
