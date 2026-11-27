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
//! referencing sequence type" (25.10 NOTE 3), and so "the tags of a, b,
//! and c within T need not be the same as the tags of a, b, and c within
//! W if W has been defined in an automatic tagging environment", W being
//! the type that takes in the members of T: once "25.8 is satisfied, the
//! tags of the components are completely determined" (25.10 NOTE 2), and
//! what is taken in keeps them, but where the list that takes it in is
//! tagged automatically. Automatic tagging is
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
    // in has the tags it has in its type, given there by automatic tagging
    // (25.10 NOTE 2, NOTE 3): [0] 1, [1] TRUE, [5] NULL.
    let m1 = "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nIMPORTS W FROM M2;\n\
              S ::= SEQUENCE { COMPONENTS OF W, z [5] NULL }\nEND";

    for files in [[m1, m2], [m2, m1]] {
        assert_eq!(
            der(&files, "M1", "S", &value),
            [0x30, 0x08, 0x80, 0x01, 0x01, 0x81, 0x01, 0xff, 0x85, 0x00]
        );
    }
}

/// `COMPONENTS OF` a dummy parameter in a module of AUTOMATIC TAGS, which
/// was an error in every case: it compiles where the type is never given
/// actual parameters, and is tagged as written out where it is, also with
/// a tag written in the list, which keeps the automatic tags of what is
/// taken in, given in its own type, and of a member of a dummy type, which
/// is tagged explicitly (31.2.7 c).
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
            vec![0x30, 0x08, 0x80, 0x01, 0x01, 0x81, 0x01, 0xff, 0x85, 0x00],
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

/// The members taken in from a type of a module of AUTOMATIC TAGS keep the
/// tags automatic tagging gave them there, in a type of a module of
/// EXPLICIT TAGS, in either order of the modules: they were untagged, or
/// tagged in one order alone. X.680 25.10 NOTE 3: "the tags of a, b, and c
/// within T need not be the same as the tags of a, b, and c within W if W
/// has been defined in an automatic tagging environment", W ::= SEQUENCE {
/// x Wx, COMPONENTS OF T, y Wy } being the type that takes them in; and
/// NOTE 2: "Once 25.8 is satisfied, the tags of the components are
/// completely determined".
#[test]
fn automatic_tags_of_what_is_taken_in_are_kept_where_none_are_given() {
    let m1 = "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
              W ::= SEQUENCE { a INTEGER, b BOOLEAN }\nEND";
    let m2 = "M2 DEFINITIONS EXPLICIT TAGS ::= BEGIN\nIMPORTS W FROM M1;\n\
              A ::= SEQUENCE { x NULL, COMPONENTS OF W, y NULL }\nEND";
    let value = map(&[
        ("x", Value::Null),
        ("a", Value::Integer(1)),
        ("b", Value::Boolean(true)),
        ("y", Value::Null),
    ]);

    // NULL, [0] IMPLICIT 1, [1] IMPLICIT TRUE, NULL.
    for files in [[m1, m2], [m2, m1]] {
        assert_eq!(
            der(&files, "M2", "A", &value),
            [
                0x30, 0x0a, 0x05, 0x00, 0x80, 0x01, 0x01, 0x81, 0x01, 0xff, 0x05, 0x00
            ]
        );
    }

    // Through a third module of EXPLICIT TAGS, in every order, and of a
    // CHOICE, tagged explicitly (25.10 NOTE 1): [0] 1, [1] { [0] TRUE }.
    let m1 = "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
              W ::= SEQUENCE { a INTEGER, c CHOICE { t BOOLEAN, u NULL } }\nEND";
    let m2 = "M2 DEFINITIONS EXPLICIT TAGS ::= BEGIN\nIMPORTS W FROM M1;\n\
              A ::= SEQUENCE { COMPONENTS OF W }\nEND";
    let m3 = "M3 DEFINITIONS IMPLICIT TAGS ::= BEGIN\nIMPORTS A FROM M2;\n\
              B ::= SEQUENCE { COMPONENTS OF A }\nEND";
    let value = map(&[
        ("a", Value::Integer(1)),
        (
            "c",
            Value::Choice("t".into(), Box::new(Value::Boolean(true))),
        ),
    ]);

    for files in [
        [m1, m2, m3],
        [m1, m3, m2],
        [m2, m1, m3],
        [m2, m3, m1],
        [m3, m1, m2],
        [m3, m2, m1],
    ] {
        assert_eq!(
            der(&files, "M3", "B", &value),
            [0x30, 0x08, 0x80, 0x01, 0x01, 0xa1, 0x03, 0x80, 0x01, 0xff],
            "{files:?}"
        );
    }

    // Of a parameterized type, of which a member of a dummy type is tagged
    // explicitly (31.2.7 c): [0] EXPLICIT TRUE, [1] IMPLICIT 5.
    let m1 = "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
              P {T} ::= SEQUENCE { a T, b INTEGER }\nEND";
    let m2 = "M2 DEFINITIONS EXPLICIT TAGS ::= BEGIN\nIMPORTS P FROM M1;\n\
              A ::= SEQUENCE { COMPONENTS OF P {BOOLEAN} }\nEND";
    let value = map(&[("a", Value::Boolean(true)), ("b", Value::Integer(5))]);

    for files in [[m1, m2], [m2, m1]] {
        assert_eq!(
            der(&files, "M2", "A", &value),
            [0x30, 0x08, 0xa0, 0x03, 0x01, 0x01, 0xff, 0x81, 0x01, 0x05]
        );
    }
}

/// Of a type of a module of AUTOMATIC TAGS of which a member is OPTIONAL,
/// taken in by a type of a module of EXPLICIT TAGS: the automatic tags it
/// keeps tell the members apart (25.6.1), where untagged they were both
/// INTEGER and a value with the first left out did not decode.
#[test]
fn automatic_tags_taken_in_keep_members_apart() {
    let m1 = "M1 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
              T ::= SEQUENCE { a INTEGER OPTIONAL, b INTEGER }\nEND";
    let m2 = "M2 DEFINITIONS EXPLICIT TAGS ::= BEGIN\nIMPORTS T FROM M1;\n\
              W ::= SEQUENCE { COMPONENTS OF T }\nEND";
    let value = map(&[("b", Value::Integer(5))]);

    for files in [[m1, m2], [m2, m1]] {
        let input = Input::String(files.join("\n"));
        let asni = compile_to_asni(&input).unwrap();
        let spec =
            Specification::from_asni(&asni, &Checks::default(), Options::new(Codec::Der)).unwrap();
        let encoded = spec.encode_in("M2", "W", &value).unwrap();

        assert_eq!(encoded, [0x30, 0x03, 0x81, 0x01, 0x05]);
        assert_eq!(spec.decode_in("M2", "W", &encoded).unwrap(), value);
    }
}

/// Automatic tagging numbers the root members first, those after the
/// second extension marker too, and the additions after them: "tag value
/// zero for the first ComponentType in the RootComponentTypeList, one for
/// the second, and so on", and the first addition "one greater than the
/// largest ClassNumber in the RootComponentTypeList" (X.680 25.10 c, d).
/// `c` was [2], after the addition `b`, and `b` [1].
#[test]
fn automatic_tags_number_the_root_before_the_additions() {
    let module = "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
                  A ::= SEQUENCE { a INTEGER, ..., b BOOLEAN, ..., c NULL }\nEND";
    let value = map(&[
        ("a", Value::Integer(1)),
        ("b", Value::Boolean(true)),
        ("c", Value::Null),
    ]);

    // [0] 1, [2] TRUE, [1] NULL, in the order of their appearance in the
    // definition (X.690 8.9.2).
    assert_eq!(
        der(&[module], "M", "A", &value),
        [0x30, 0x08, 0x80, 0x01, 0x01, 0x82, 0x01, 0xff, 0x81, 0x00]
    );
}

/// BER and DER write and read the root members after the second extension
/// marker after the additions, "in the order of their appearance in the
/// definition" (X.690 8.9.2), where they were before them; and a reader
/// of a version without the additions skips them up to the root member
/// after them, of which the tags are distinct from theirs (X.680 25.7).
#[test]
fn ber_has_the_members_in_the_order_they_are_defined_in() {
    let module = "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
                  A ::= SEQUENCE { a BOOLEAN, ..., b BOOLEAN, ..., c BOOLEAN }\n\
                  B ::= SEQUENCE { a BOOLEAN, ..., ..., c BOOLEAN }\nEND";
    let asni = compile_to_asni(&Input::String(module.to_string())).unwrap();
    let encoded = [
        0x30, 0x09, 0x80, 0x01, 0xff, 0x82, 0x01, 0x00, 0x81, 0x01, 0xff,
    ];

    for codec in [Codec::Ber, Codec::Der] {
        let spec =
            Specification::from_asni(&asni, &Checks::default(), Options::new(codec)).unwrap();
        let value = map(&[
            ("a", Value::Boolean(true)),
            ("b", Value::Boolean(false)),
            ("c", Value::Boolean(true)),
        ]);

        assert_eq!(spec.encode_in("M", "A", &value).unwrap(), encoded);
        assert_eq!(spec.decode_in("M", "A", &encoded).unwrap(), value);
        assert_eq!(
            spec.decode_in("M", "B", &encoded).unwrap(),
            map(&[("a", Value::Boolean(true)), ("c", Value::Boolean(true))])
        );
    }
}

/// A type written in place as an actual parameter, in a module of
/// AUTOMATIC TAGS, has its lists tagged automatically: "When the
/// ComponentTypeLists production occurs within the definition of a module
/// for which automatic tagging is selected ..., and none of the
/// occurrences of NamedType ... is a textually tagged type ..., then the
/// automatic tagging transformation is selected" (X.680 25.3). Its members
/// were untagged; they are tagged as the module they are written in has
/// them, whatever the module of the parameterized type.
#[test]
fn a_type_given_in_place_as_an_actual_parameter_is_tagged_where_it_is_written() {
    let module = |tags: &str, types: &str| {
        format!("M DEFINITIONS {tags} TAGS ::= BEGIN\nP {{T}} ::= SEQUENCE {{ m T }}\n{types}\nEND")
    };
    let e = || map(&[("e", Value::Integer(5))]);

    // m [0] EXPLICIT (a dummy, 31.2.7 c) { e [0] IMPLICIT 5 }.
    for (types, name, value) in [
        ("Y ::= P {SEQUENCE { e INTEGER }}", "Y", map(&[("m", e())])),
        (
            "Y ::= SEQUENCE { y P {SEQUENCE { e INTEGER }} }",
            "Y",
            map(&[("y", map(&[("m", e())]))]),
        ),
    ] {
        let encoded = der(&[&module("AUTOMATIC", types)], "M", name, &value);

        assert!(
            encoded.ends_with(&[0xa0, 0x05, 0x30, 0x03, 0x80, 0x01, 0x05]),
            "{types}: {encoded:02x?}"
        );
    }

    // Of SEQUENCE OF and CHOICE: m [0] { { e [0] 5 } }, m [0] { e [0] 5 }.
    assert_eq!(
        der(
            &[&module(
                "AUTOMATIC",
                "Y ::= P {SEQUENCE OF SEQUENCE { e INTEGER }}"
            )],
            "M",
            "Y",
            &map(&[("m", Value::List(vec![e()]))])
        ),
        [
            0x30, 0x09, 0xa0, 0x07, 0x30, 0x05, 0x30, 0x03, 0x80, 0x01, 0x05
        ]
    );
    assert_eq!(
        der(
            &[&module(
                "AUTOMATIC",
                "Y ::= P {CHOICE { e INTEGER, f NULL }}"
            )],
            "M",
            "Y",
            &map(&[("m", Value::Choice("e".into(), Box::new(Value::Integer(5))))])
        ),
        [0x30, 0x05, 0xa0, 0x03, 0x80, 0x01, 0x05]
    );

    // Given in a module of EXPLICIT TAGS to a type of one of AUTOMATIC
    // TAGS, it is not tagged: { e 5 }.
    let m1 = "M1 DEFINITIONS EXPLICIT TAGS ::= BEGIN\nIMPORTS P FROM M2;\n\
              Y ::= P {SEQUENCE { e INTEGER }}\nEND";
    let m2 = "M2 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nP {T} ::= SEQUENCE { m T }\nEND";

    for files in [[m1, m2], [m2, m1]] {
        assert_eq!(
            der(&files, "M1", "Y", &map(&[("m", e())])),
            [0x30, 0x07, 0xa0, 0x05, 0x30, 0x03, 0x02, 0x01, 0x05]
        );
    }
}

/// A tagged type as an actual parameter, as `P{[2] INTEGER}`, which is a
/// Type (X.683 9.1: "ActualParameter ::= Type | Value | ..."; X.680 31.1),
/// was a syntax error. Its tag is implicit or explicit as the module it is
/// written in has it (X.680 31.2.7).
#[test]
fn a_tagged_type_is_an_actual_parameter() {
    let module = |tags: &str| {
        format!(
            "M DEFINITIONS {tags} TAGS ::= BEGIN\nP {{T}} ::= SEQUENCE {{ m T }}\n\
             Y ::= P {{[2] INTEGER}}\nZ ::= P {{[APPLICATION 3] EXPLICIT BOOLEAN}}\nEND"
        )
    };
    let value = map(&[("m", Value::Integer(5))]);

    assert_eq!(
        der(&[&module("IMPLICIT")], "M", "Y", &value),
        [0x30, 0x03, 0x82, 0x01, 0x05]
    );
    assert_eq!(
        der(&[&module("EXPLICIT")], "M", "Y", &value),
        [0x30, 0x05, 0xa2, 0x03, 0x02, 0x01, 0x05]
    );
    assert_eq!(
        der(
            &[&module("IMPLICIT")],
            "M",
            "Z",
            &map(&[("m", Value::Boolean(true))])
        ),
        [0x30, 0x05, 0x63, 0x03, 0x01, 0x01, 0xff]
    );

    // Given for a dummy with a tag of its own where it is used, written or
    // automatic, it is a type of two tags, which asnkit does not read, as
    // `[1] [2] INTEGER`: an error, where the tag of the dummy was lost.
    for (tags, member) in [("IMPLICIT", "m [1] T"), ("AUTOMATIC", "m T")] {
        let text = format!(
            "M DEFINITIONS {tags} TAGS ::= BEGIN\nP {{T}} ::= SEQUENCE {{ {member} }}\n\
             Y ::= P {{[2] INTEGER}}\nEND"
        );
        let error = compile(&Input::String(text)).unwrap_err();

        assert!(
            error.message.contains(
                "is given a tagged type for its dummy parameter 'T', which has a tag where it is \
                 used"
            ),
            "{error}"
        );
    }
}
