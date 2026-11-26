// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The tags of members taken in by `COMPONENTS OF`, of a module and of
//! another, and of a dummy parameter, held to the DER that X.680 and X.690
//! give them, whatever the order of the files.
//!
//! X.680 31.2.7 makes a tag explicit or implicit by "the value of
//! TagDefault for the module", the module the tag is written in. 25.3
//! selects automatic tagging for a "ComponentTypeLists" of which "none of
//! the occurrences of NamedType ... is a textually tagged type", and 25.4
//! decides it "prior to the COMPONENTS OF transformation", so that "the
//! application of automatic tags is suppressed by tags textually present
//! in the ComponentTypeLists, but not by tags present in the Type
//! following COMPONENTS OF" (25.4 NOTE); it is applied after it (25.8), and
//! "each occurrence of ComponentType in it is duplicated by the application
//! of 25.5 prior to the possible application of automatic tagging to the
//! referencing sequence type" (25.10 NOTE 3). Automatic tagging is
//! implicit but of a choice type, an open type or a DummyReference (25.10
//! NOTE 1, 31.2.7 c).

use asnkit_compiler::{Input, compile, compile_to_asni};
use asnkitrt::container::Checks;
use asnkitrt::runtime::{Options, Specification};
use asnkitrt::types::Codec;
use asnkitrt::value::Value;

fn der(files: &[&str], module: &str, name: &str, value: &Value) -> Vec<u8> {
    let input = Input::String(files.join("\n"));
    let asni = compile_to_asni(&input).unwrap_or_else(|error| panic!("{error}"));
    let spec =
        Specification::from_asni(&asni, &Checks::default(), Options::new(Codec::Der)).unwrap();

    spec.encode_in(module, name, value).unwrap()
}

fn map(members: &[(&str, Value<'static>)]) -> Value<'static> {
    Value::Map(
        members
            .iter()
            .map(|(name, value)| (name.to_string().into(), value.clone()))
            .collect(),
    )
}

/// A member with a tag of its own, written in a module of IMPLICIT TAGS,
/// is tagged implicitly in a type of a module of EXPLICIT TAGS that takes
/// it in, as in its own (31.2.7), in either order of the modules: it was
/// tagged explicitly, as the taking module tags.
#[test]
fn a_member_taken_in_is_tagged_as_in_its_own_module() {
    let m1 = "M1 DEFINITIONS EXPLICIT TAGS ::= BEGIN\nIMPORTS W FROM M2;\n\
              S ::= SEQUENCE { COMPONENTS OF W, z [6] NULL }\nEND";
    let m2 = "M2 DEFINITIONS IMPLICIT TAGS ::= BEGIN\nEXPORTS W;\n\
              W ::= SEQUENCE { a [5] BOOLEAN }\nEND";
    let value = map(&[("a", Value::Boolean(true)), ("z", Value::Null)]);

    // [5] IMPLICIT BOOLEAN TRUE, then [6] EXPLICIT NULL.
    for files in [[m1, m2], [m2, m1]] {
        assert_eq!(
            der(&files, "M1", "S", &value),
            [0x30, 0x07, 0x85, 0x01, 0xff, 0xa6, 0x02, 0x05, 0x00]
        );
    }
}

/// A type of a module of AUTOMATIC TAGS that takes in the members of a
/// type of another such module gives all its members automatic tags,
/// those taken in too, whatever the order of the modules: of the order in
/// which the other module came first, what was taken in had tags already,
/// which were taken for written ones, and none was given.
#[test]
fn automatic_tags_are_given_to_what_is_taken_in_in_either_order() {
    let m1 = "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nIMPORTS W FROM M2;\n\
              S ::= SEQUENCE { COMPONENTS OF W, z NULL }\nEND";
    let m2 = "M2 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nEXPORTS W;\n\
              W ::= SEQUENCE { a INTEGER, b BOOLEAN }\nEND";
    let value = map(&[
        ("a", Value::Integer(1)),
        ("b", Value::Boolean(true)),
        ("z", Value::Null),
    ]);

    // [0] 1, [1] TRUE, [2] NULL, all implicit.
    for files in [[m1, m2], [m2, m1]] {
        assert_eq!(
            der(&files, "M1", "S", &value),
            [0x30, 0x08, 0x80, 0x01, 0x01, 0x81, 0x01, 0xff, 0x82, 0x00]
        );
    }

    // A tag written in the list suppresses them (25.3), and what is taken
    // in is as it is written in its type, untagged (25.10 NOTE 3).
    let m1 = "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nIMPORTS W FROM M2;\n\
              S ::= SEQUENCE { COMPONENTS OF W, z [5] NULL }\nEND";

    for files in [[m1, m2], [m2, m1]] {
        assert_eq!(
            der(&files, "M1", "S", &value),
            [0x30, 0x08, 0x02, 0x01, 0x01, 0x01, 0x01, 0xff, 0x85, 0x00]
        );
    }
}

/// `COMPONENTS OF` a dummy parameter in a module of AUTOMATIC TAGS, which
/// was an error in every case: it compiles where the type is never given
/// actual parameters, and is tagged as written out where it is, also with
/// a tag written in the list, and of a member of a dummy type, which is
/// tagged explicitly (31.2.7 c).
#[test]
fn components_of_a_dummy_parameter_is_tagged_automatically() {
    let module = |types: &str| {
        format!(
            "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nA ::= SEQUENCE {{ a INTEGER, b BOOLEAN }}\n{types}\nEND"
        )
    };

    compile(&Input::String(module(
        "P {T} ::= SEQUENCE { COMPONENTS OF T, z NULL }",
    )))
    .unwrap();

    let ab = [("a", Value::Integer(1)), ("b", Value::Boolean(true))];

    for (types, value, expected) in [
        (
            "P {T} ::= SEQUENCE { COMPONENTS OF T, z NULL }\nS ::= P {A}",
            map(&[ab[0].clone(), ab[1].clone(), ("z", Value::Null)]),
            vec![0x30, 0x08, 0x80, 0x01, 0x01, 0x81, 0x01, 0xff, 0x82, 0x00],
        ),
        (
            "P {T} ::= SEQUENCE { COMPONENTS OF T, z [5] NULL }\nS ::= P {A}",
            map(&[ab[0].clone(), ab[1].clone(), ("z", Value::Null)]),
            vec![0x30, 0x08, 0x02, 0x01, 0x01, 0x01, 0x01, 0xff, 0x85, 0x00],
        ),
        (
            // u, of the dummy type U, [2] EXPLICIT INTEGER 2.
            "P {T, U} ::= SEQUENCE { COMPONENTS OF T, u U }\nS ::= P {A, INTEGER}",
            map(&[ab[0].clone(), ab[1].clone(), ("u", Value::Integer(2))]),
            vec![
                0x30, 0x0b, 0x80, 0x01, 0x01, 0x81, 0x01, 0xff, 0xa2, 0x03, 0x02, 0x01, 0x02,
            ],
        ),
    ] {
        assert_eq!(
            der(&[&module(types)], "M", "S", &value),
            expected,
            "{types}"
        );
    }
}
