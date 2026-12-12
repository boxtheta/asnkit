// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The effective constraints a compiled specification has: the root of
//! the range, the size and the permitted alphabet of each type, as X.680
//! 50 and 51 and X.691 10.3 say, followed by an extension marker if it is
//! extensible.

use asnkit_compiler::{Input, compile, compile_to_asni_with_warnings};
use serde_json::{Value, json};

/// The size, the range and the permitted alphabet of a type of module
/// `Foo`, in the compact form, which are `null` if it has none of its
/// own.
fn constraints_of(definitions: &str, name: &str) -> (Value, Value, Value) {
    let text = format!("Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{definitions}\nEND\n");
    let compiled = compile(&Input::String(text)).unwrap();
    let types = compiled[1][1][2].as_array().unwrap();
    let type_ = types
        .iter()
        .skip(1)
        .find(|assignment| assignment[1] == name)
        .map(|assignment| &assignment[2])
        .unwrap();
    // The fields before the type fields (see docs/file_formats.md).
    let first = match type_[0].as_i64().unwrap() {
        10..=12 => 2,
        18 | 19 => 3,
        kind => panic!("A type of kind {kind}."),
    };
    let field = |index: usize| type_.get(first + index).cloned().unwrap_or(Value::Null);

    (field(1), field(2), field(3))
}

fn range_of(definitions: &str, name: &str) -> Value {
    let (size, range, alphabet) = constraints_of(definitions, name);

    assert_eq!((size, alphabet), (Value::Null, Value::Null));

    range
}

fn size_of(definitions: &str, name: &str) -> Value {
    constraints_of(definitions, name).0
}

fn alphabet_of(definitions: &str, name: &str) -> Value {
    constraints_of(definitions, name).2
}

const MARKER: [i64; 1] = [8];

#[test]
fn a_union_has_the_values_of_each() {
    let spec = "A ::= INTEGER (1..2 | 4..5)\n\
                B ::= INTEGER (1 | 3 | 2)\n\
                C ::= INTEGER (1..5 UNION 3..9)";

    assert_eq!(range_of(spec, "A"), json!([0, [6, 1, 2], [6, 4, 5]]));
    // Values next to each other are a range.
    assert_eq!(range_of(spec, "B"), json!([0, [6, 1, 3]]));
    assert_eq!(range_of(spec, "C"), json!([0, [6, 1, 9]]));
}

#[test]
fn an_intersection_has_the_values_of_all() {
    let spec = "A ::= INTEGER ((1..20) ^ (5..30))\n\
                B ::= IA5String (SIZE (1..4) INTERSECTION FROM (\"ABCD\"))";

    assert_eq!(range_of(spec, "A"), json!([0, [6, 5, 20]]));
    assert_eq!(size_of(spec, "B"), json!([0, [6, 1, 4]]));
    assert_eq!(alphabet_of(spec, "B"), json!([0, [6, "A", "D"]]));
}

#[test]
fn what_follows_except_is_left_out() {
    // X.691 10.3.21.
    let spec = "A ::= INTEGER (1..10 EXCEPT 5)\n\
                B ::= INTEGER (ALL EXCEPT 5)";

    assert_eq!(range_of(spec, "A"), json!([0, [6, 1, 10]]));
    assert_eq!(range_of(spec, "B"), Value::Null);
}

#[test]
fn a_constraint_applied_after_another_is_applied_to_its_root() {
    // X.680 50.11: the result is extensible if the last one is.
    let spec = "A ::= INTEGER (1..32)(1..16)\n\
                N ::= INTEGER (1..32, ..., 33..128)\n\
                O ::= N (1..16)\n\
                P ::= N (1..16, ...)";

    assert_eq!(range_of(spec, "A"), json!([0, [6, 1, 16]]));
    assert_eq!(range_of(spec, "N"), json!([0, [6, 1, 32], MARKER]));
    assert_eq!(range_of(spec, "O"), json!([0, [6, 1, 16]]));
    assert_eq!(range_of(spec, "P"), json!([0, [6, 1, 16], MARKER]));
}

#[test]
fn a_general_constraint_leaves_the_constraints_as_they_are() {
    // X.680 50.11 NOTE: a contents constraint does not take away that
    // the size is extensible, which a pattern constraint does.
    let spec = "S ::= IA5String (SIZE (1..4, ...))\n\
                C ::= OCTET STRING (SIZE (1..4, ...))\n\
                D ::= C (CONTAINING INTEGER)\n\
                P ::= S (PATTERN \"a*\")";

    assert_eq!(size_of(spec, "D"), Value::Null);
    assert_eq!(size_of(spec, "P"), json!([0, [6, 1, 4]]));
}

#[test]
fn a_contained_subtype_gives_the_root_of_its_type() {
    // X.680 51.3.3.
    let spec = "N ::= INTEGER (1..32, ..., 33..128)\n\
                A ::= INTEGER (N)\n\
                B ::= INTEGER (N | 40..50)";

    assert_eq!(range_of(spec, "A"), json!([0, [6, 1, 32]]));
    assert_eq!(range_of(spec, "B"), json!([0, [6, 1, 32], [6, 40, 50]]));
}

#[test]
fn an_extension_marker_makes_each_constraint_extensible() {
    // X.691 B.2.3.8.
    let spec = "A ::= IA5String (SIZE (1..4), ...)\n\
                B ::= IA5String (SIZE (1..4) ^ FROM (\"ab\"), ...)";

    assert_eq!(size_of(spec, "A"), json!([0, [6, 1, 4], MARKER]));
    assert_eq!(size_of(spec, "B"), json!([0, [6, 1, 4], MARKER]));
    // An extensible permitted alphabet is not visible (X.691 10.3.11).
    assert_eq!(alphabet_of(spec, "B"), Value::Null);
}

#[test]
fn an_extensible_permitted_alphabet_is_none() {
    // X.691 10.3.20 NOTE 2.
    let spec = "A ::= IA5String (SIZE (1..4))(FROM (\"ABCD\", ...))\n\
                B ::= IA5String (A)\n\
                U ::= IA5String (FROM (\"AB\"))\n\
                V ::= U (FROM (\"A\", ...))";

    assert_eq!(size_of(spec, "A"), json!([0, [6, 1, 4]]));
    assert_eq!(alphabet_of(spec, "A"), Value::Null);
    assert_eq!(size_of(spec, "B"), json!([0, [6, 1, 4]]));
    assert_eq!(alphabet_of(spec, "B"), Value::Null);
    // The permitted alphabet of the type it refers to, which it takes.
    assert_eq!(alphabet_of(spec, "U"), json!([0, [6, "A", "B"]]));
    assert_eq!(alphabet_of(spec, "V"), Value::Null);
}

#[test]
fn a_union_with_a_part_that_is_not_visible_is_not_visible() {
    // X.691 10.3.17 and 10.3.21.
    let spec = "A ::= IA5String (SIZE (1..4) | \"abcdefgh\")\n\
                B ::= IA5String (SIZE (1..4) ^ \"abc\")";

    assert_eq!(size_of(spec, "A"), Value::Null);
    assert_eq!(size_of(spec, "B"), json!([0, [6, 1, 4]]));
}

#[test]
fn a_size_is_not_less_than_zero() {
    // X.680 51.5.3.
    let spec = "A ::= OCTET STRING (SIZE (MIN..4))\n\
                B ::= SEQUENCE (SIZE (0<..2)) OF INTEGER";

    assert_eq!(size_of(spec, "A"), json!([0, [6, 0, 4]]));
    assert_eq!(size_of(spec, "B"), json!([0, [6, 1, 2]]));
}

#[test]
fn bounds_given_by_name() {
    let spec = "maxLen INTEGER ::= 9\n\
                A ::= OCTET STRING (SIZE (1..maxLen))\n\
                B ::= INTEGER { low(2), high(8) } (low..high)\n\
                C ::= INTEGER (MIN..maxLen)";

    assert_eq!(size_of(spec, "A"), json!([0, [6, 1, 9]]));
    assert_eq!(range_of(spec, "B"), json!([0, [6, 2, 8]]));
    assert_eq!(range_of(spec, "C"), json!([0, [6, [20], 9]]));
}

#[test]
fn constraints_of_a_parameterized_type() {
    let spec = "P { INTEGER: n } ::= INTEGER (0..n)\n\
                Q ::= P { 7 }\n\
                R { T } ::= SEQUENCE (SIZE (1..4)) OF T\n\
                S ::= R { INTEGER (0..3) }";

    assert_eq!(range_of(spec, "Q"), json!([0, [6, 0, 7]]));
    assert_eq!(size_of(spec, "S"), json!([0, [6, 1, 4]]));
}

#[test]
fn a_permitted_alphabet_as_ranges() {
    let spec = "A ::= IA5String (FROM (\"A\"..\"C\" | \"x\"))\n\
                B ::= IA5String (FROM (\"cab\"))";

    assert_eq!(
        alphabet_of(spec, "A"),
        json!([0, [6, "A", "C"], [6, "x", "x"]])
    );
    assert_eq!(alphabet_of(spec, "B"), json!([0, [6, "a", "c"]]));

    // Characters are not surrogates, and none is greater than U+10FFFF.
    let spec = "C ::= UTF8String (FROM (\"a\"..MAX))\n\
                D ::= UTF8String (FROM (\"\u{D7FF}\"..<\"\u{E001}\"))";

    assert_eq!(
        alphabet_of(spec, "C"),
        json!([0, [6, "a", "\u{D7FF}"], [6, "\u{E000}", "\u{10FFFF}"]])
    );
    assert_eq!(
        alphabet_of(spec, "D"),
        json!([0, [6, "\u{D7FF}", "\u{D7FF}"], [6, "\u{E000}", "\u{E000}"]])
    );
}

#[test]
fn a_bound_can_be_of_any_size() {
    let spec = "A ::= INTEGER (0..1361129467683753853853498429727072845824)\n\
                B ::= INTEGER (-1361129467683753853853498429727072845824<..<0)\n\
                C ::= INTEGER (170141183460469231731687303715884105727..MAX)\n\
                D ::= INTEGER (MIN..10)";

    let text = |name| range_of(spec, name).to_string();

    assert_eq!(
        text("A"),
        "[0,[6,0,1361129467683753853853498429727072845824]]"
    );
    assert_eq!(
        text("B"),
        "[0,[6,-1361129467683753853853498429727072845823,-1]]"
    );
    // The greatest i128 is a bound, not MAX.
    assert_eq!(
        text("C"),
        "[0,[6,170141183460469231731687303715884105727,[21]]]"
    );
    assert_eq!(text("D"), "[0,[6,[20],10]]");
}

/// The `WITH COMPONENTS` of a type of `Foo`, in the compact form.
fn with_components_of(definitions: &str, name: &str) -> Value {
    let text = format!("Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{definitions}\nEND\n");
    let compiled = compile(&Input::String(text)).unwrap();
    let types = compiled[1][1][2].as_array().unwrap();
    let type_ = types
        .iter()
        .skip(1)
        .find(|assignment| assignment[1] == name)
        .map(|assignment| &assignment[2])
        .unwrap();

    type_.get(6).cloned().unwrap_or(Value::Null)
}

#[test]
fn a_character_string_is_constrained_as_its_associated_type() {
    // X.680 44.5, 51.8; G.2.8. Its data-value-descriptor is always
    // absent, and is not written; a SIZE counts characters of its
    // character abstract syntax (51.5.4), which no codec sees, and is not
    // written either.
    let spec = "A ::= CHARACTER STRING (WITH COMPONENTS {\n\
                    identification (WITH COMPONENTS { fixed PRESENT }) })\n\
                B ::= CHARACTER STRING (WITH COMPONENTS { ..., identification (WITH COMPONENTS \
                { ..., syntax ABSENT }), string-value (SIZE (1..4)) })\n\
                C ::= CHARACTER STRING (SIZE (1..4))\n\
                D ::= A";
    let absent = |name: &str| json!([34, name, "ABSENT"]);

    assert_eq!(
        with_components_of(spec, "A"),
        json!([
            0,
            [
                0,
                [
                    34,
                    "identification",
                    null,
                    null,
                    null,
                    null,
                    [
                        0,
                        [
                            0,
                            [34, "fixed", "PRESENT"],
                            absent("syntaxes"),
                            absent("syntax"),
                            absent("presentation-context-id"),
                            absent("context-negotiation"),
                            absent("transfer-syntax")
                        ]
                    ]
                ]
            ]
        ])
    );
    assert_eq!(
        with_components_of(spec, "B"),
        json!([
            0,
            [
                0,
                [
                    34,
                    "identification",
                    null,
                    null,
                    null,
                    null,
                    [0, [0, absent("syntax")]]
                ],
                [34, "string-value", null, [0, [6, 1, 4]]]
            ]
        ])
    );
    assert_eq!(size_of(spec, "C"), Value::Null);
    assert_eq!(with_components_of(spec, "C"), Value::Null);
    assert_eq!(with_components_of(spec, "D"), Value::Null);

    // An extensible inner type constraint applied to one that fixes the
    // identification leaves it as it is (X.680 50.11, X.691 10.3.20): of
    // a reference, as that of the type it refers to, which it takes; in
    // one type, as it.
    let spec = format!(
        "{spec}\nE ::= A (WITH COMPONENTS {{ ..., string-value (SIZE (0..3)) }}, ...)\n\
         F ::= CHARACTER STRING (WITH COMPONENTS {{ identification (WITH COMPONENTS {{ fixed \
         PRESENT }}) }}) (WITH COMPONENTS {{ ..., string-value (SIZE (1)) }}, ...)"
    );

    assert_eq!(with_components_of(&spec, "E"), Value::Null);
    assert_eq!(
        with_components_of(&spec, "F"),
        with_components_of(&spec, "A")
    );
}

#[test]
fn syntaxes_constrained_to_values_is_refused() {
    // PER and OER leave out the identification of a CHARACTER STRING of
    // which the syntaxes are one value, or which is fixed (X.691 31.1 a,
    // X.696 28.1 a), which a compiled specification can not tell of values
    // the parser does not read, in braces in a constraint.
    let text = |constraint: &str| {
        format!(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nid-as OBJECT IDENTIFIER ::= {{ 1 2 }}\n\
             A ::= CHARACTER STRING (WITH COMPONENTS {{ identification {constraint} }})\nEND\n"
        )
    };

    for constraint in [
        "(WITH COMPONENTS { syntaxes ({ abstract { 1 2 }, transfer { 1 3 } }) })",
        "(WITH COMPONENTS { syntaxes (WITH COMPONENTS { abstract ({ 1 2 }), transfer ({ 1 3 }) \
         }) })",
        "(WITH COMPONENTS { syntaxes (WITH COMPONENTS { abstract (id-as), transfer (id-as) }) })",
        "(fixed : NULL)",
        "(syntaxes : { abstract { 1 2 }, transfer { 1 3 } })",
    ] {
        let error = compile(&Input::String(text(constraint))).unwrap_err();

        assert_eq!(
            error.message,
            "The identification of a CHARACTER STRING is constrained to a single value of \
             syntaxes, or to a value of fixed or of syntaxes, which asnkit does not support, a \
             limit of asnkit: PER and OER then write the string-value alone (X.691 31.1 a, X.696 \
             28.1 a), and asnkit would write the identification too. Write identification (WITH \
             COMPONENTS { fixed PRESENT }) for fixed : NULL; a syntaxes of one value can only be \
             left unconstrained, and PER and OER then write it, in type 'A', at line 3, column 1.",
            "{constraint}"
        );
    }

    // What leaves the general case, in which PER and OER write the
    // identification either way, compiles; the values in braces, which
    // the parser does not read, and those of an OBJECT IDENTIFIER are
    // not checked, which is told.
    for constraint in [
        "(WITH COMPONENTS { syntaxes (WITH COMPONENTS { abstract ({ 1 2 }) }) })",
        "(WITH COMPONENTS { syntaxes (WITH COMPONENTS { abstract (id-as) }) })",
        "(WITH COMPONENTS { ..., syntax ({ 1 2 3 }) })",
        "(syntax : { 1 2 3 })",
        "(transfer-syntax : { 1 2 })",
        "(WITH COMPONENTS { syntaxes ({ abstract { 1 2 }, transfer { 1 3 } }) }, ...)",
    ] {
        let compiled =
            compile_to_asni_with_warnings(&Input::String(text(constraint)), &Default::default())
                .unwrap_or_else(|error| panic!("{constraint}: {error}"));

        assert_eq!(compiled.warnings.len(), 1, "{constraint}");
        assert_eq!(compiled.warnings[0].kind, "NotRead", "{constraint}");
    }
}

/// A value that is a named number of its own type, as `v T ::= six`, is
/// that number (X.680 19.6), and not the value of another assignment of
/// the same name, which it was taken for.
#[test]
fn a_named_number_by_reference_is_the_number() {
    let spec = "T ::= INTEGER { six(6) }\nv T ::= six\nsix INTEGER ::= 99\nA ::= INTEGER (v)";

    assert_eq!(range_of(spec, "A"), json!([0, 6]));
}

/// The single values of a restricted character string type of `Foo`, in
/// the compact form, `null` if it has none of its own.
fn single_values_of(definitions: &str, name: &str) -> Value {
    let text = format!("Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{definitions}\nEND\n");
    let compiled = compile(&Input::String(text)).unwrap();
    let types = compiled[1][1][2].as_array().unwrap();
    let type_ = types
        .iter()
        .skip(1)
        .find(|assignment| assignment[1] == name)
        .map(|assignment| &assignment[2])
        .unwrap();
    // The last of the type fields (see docs/file_formats.md).
    let at = match type_[0].as_i64().unwrap() {
        10 | 11 => 13,
        kind => panic!("A type of kind {kind}."),
    };

    type_.get(at).cloned().unwrap_or(Value::Null)
}

#[test]
fn the_single_values_of_a_string_are_its_values() {
    // Not visible to PER (X.691 10.3.17), and kept for the schemas, in
    // order, each once, in quotes or by reference.
    let spec = "A ::= UTF8String (\"example.doc\")\n\
                B ::= IA5String (\"b\" | \"a\" | \"b\")\n\
                v UTF8String ::= \"hi\"\n\
                w UTF8String ::= v\n\
                C ::= UTF8String (w | \"x\")\n\
                D ::= UTF8String (SIZE (1..8))";

    assert_eq!(single_values_of(spec, "A"), json!([0, "example.doc"]));
    assert_eq!(single_values_of(spec, "B"), json!([0, "a", "b"]));
    assert_eq!(single_values_of(spec, "C"), json!([0, "hi", "x"]));
    assert_eq!(single_values_of(spec, "D"), Value::Null);
}

#[test]
fn the_single_values_are_those_the_whole_constraint_permits() {
    // Each is held to the size and the permitted alphabet of the part it
    // is in, and to the constraints applied before it (X.680 50.11).
    let spec = "A ::= IA5String ((\"a\" | \"bb\" | \"ccc\") ^ SIZE (1..2))\n\
                B ::= IA5String ((\"ab\" | \"cd\") INTERSECTION FROM (\"abc\"))\n\
                C ::= IA5String ((\"a\" | \"bb\") ^ SIZE (1) | (\"cc\" ^ SIZE (2)))\n\
                D ::= IA5String (SIZE (1..2)) (\"a\" | \"abc\")\n\
                E ::= IA5String ((\"a\" | \"b\" | \"c\") EXCEPT \"b\")\n\
                F ::= IA5String ((\"a\" | \"bb\") EXCEPT SIZE (2))\n\
                G ::= IA5String (ALL EXCEPT \"a\")\n\
                H ::= IA5String (\"a\" | SIZE (3))";

    assert_eq!(single_values_of(spec, "A"), json!([0, "a", "bb"]));
    assert_eq!(size_of(spec, "A"), json!([0, [6, 1, 2]]));
    assert_eq!(single_values_of(spec, "B"), json!([0, "ab"]));
    // Not "bb", which the size of its own part does not permit.
    assert_eq!(single_values_of(spec, "C"), json!([0, "a", "cc"]));
    assert_eq!(single_values_of(spec, "D"), json!([0, "a"]));
    assert_eq!(single_values_of(spec, "E"), json!([0, "a", "c"]));
    assert_eq!(single_values_of(spec, "F"), json!([0, "a"]));
    // Of more values than single values, none are written.
    assert_eq!(single_values_of(spec, "G"), Value::Null);
    assert_eq!(single_values_of(spec, "H"), Value::Null);
}

#[test]
fn single_values_that_can_not_be_told_apart_are_kept() {
    // A PATTERN is not read: the values it is intersected with are all
    // kept, as those of a type are never fewer than it permits.
    let spec = "A ::= IA5String ((\"a\" | \"b\") ^ PATTERN \"a\")\n\
                B ::= IA5String (PATTERN \"a\")\n\
                C ::= IA5String (\"a\" | \"b\") (PATTERN \"a\")";

    assert_eq!(single_values_of(spec, "A"), json!([0, "a", "b"]));
    assert_eq!(single_values_of(spec, "B"), Value::Null);
    assert_eq!(single_values_of(spec, "C"), json!([0, "a", "b"]));
}

#[test]
fn single_values_of_an_extensible_constraint_are_extensible() {
    // X.691 B.2.3.8: so is an intersection with a size or an alphabet
    // that is, of which a value of the additions may be one of them.
    let spec = "A ::= UTF8String (\"a\" | \"b\", ...)\n\
                B ::= IA5String ((\"a\" | \"bbbb\") ^ SIZE (1..3, ...))\n\
                C ::= IA5String ((\"a\" | \"b\") ^ FROM (\"a\", ...))\n\
                D ::= UTF8String (\"a\" ^ \"b\", ...)";

    assert_eq!(single_values_of(spec, "A"), json!([0, "a", "b", MARKER]));
    assert_eq!(single_values_of(spec, "B"), json!([0, "a", MARKER]));
    assert_eq!(single_values_of(spec, "C"), json!([0, "a", MARKER]));
    // A root with no value that is extensible permits what is not in it.
    assert_eq!(single_values_of(spec, "D"), json!([0, MARKER]));
}

#[test]
fn a_reference_has_the_single_values_of_its_type() {
    // Those of its own if they are others (X.680 50.11), and the root of
    // a contained subtype (51.3.3).
    let spec = "T ::= UTF8String (\"a\" | \"b\")\n\
                U ::= T (SIZE (1..3))\n\
                V ::= T (SIZE (1))\n\
                W ::= T (\"a\")\n\
                X ::= T (\"a\", ...)\n\
                N ::= UTF8String (\"a\", ..., \"z\")\n\
                Y ::= UTF8String (N | \"c\")";

    assert_eq!(single_values_of(spec, "U"), Value::Null);
    assert_eq!(single_values_of(spec, "V"), Value::Null);
    assert_eq!(single_values_of(spec, "W"), json!([0, "a"]));
    assert_eq!(single_values_of(spec, "X"), json!([0, "a", MARKER]));
    assert_eq!(single_values_of(spec, "Y"), json!([0, "a", "c"]));
}

#[test]
fn single_values_in_with_components_are_those_of_the_component() {
    let spec = "S ::= SEQUENCE { a UTF8String } (WITH COMPONENTS { a (\"x\" | \"y\") })";

    // A ComponentConstraint, of its name, its presence and its constraint
    // fields, of which single_values is the last.
    assert_eq!(
        with_components_of(spec, "S"),
        json!([
            0,
            [
                0,
                [
                    34,
                    "a",
                    null,
                    null,
                    null,
                    null,
                    null,
                    null,
                    null,
                    [0, "x", "y"]
                ]
            ]
        ])
    );
}

/// The `with_component` of a `ReferencedType`, as `with_components_of()`.
fn with_component_of(definitions: &str, name: &str) -> Value {
    let text = format!("Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{definitions}\nEND\n");
    let compiled = compile(&Input::String(text)).unwrap();
    let types = compiled[1][1][2].as_array().unwrap();
    let type_ = types
        .iter()
        .skip(1)
        .find(|assignment| assignment[1] == name)
        .map(|assignment| &assignment[2])
        .unwrap();

    assert_eq!(type_[0], 11);

    type_.get(7).cloned().unwrap_or(Value::Null)
}

/// Those of a component or of the elements are those its type permits
/// too, as at the top (X.680 50.11).
#[test]
fn single_values_in_with_component_are_those_the_type_permits() {
    let spec = "X ::= IA5String (SIZE (1))\n\
                L ::= SEQUENCE OF X\n\
                M ::= L (WITH COMPONENT (\"a\" | \"zz\"))\n\
                S ::= SEQUENCE { s X } (WITH COMPONENTS { s (\"b\" | \"yy\") })";

    // An ElementConstraint, of its constraint fields, of which
    // single_values is the last.
    assert_eq!(
        with_component_of(spec, "M"),
        json!([0, [35, null, null, null, null, null, null, [0, "a"]]])
    );
    assert_eq!(
        with_components_of(spec, "S"),
        json!([
            0,
            [
                0,
                [34, "s", null, null, null, null, null, null, null, [0, "b"]]
            ]
        ])
    );
}

/// The single values of a union of many are worked out once each, not
/// once for each of the others: 50 000 of them took minutes.
#[test]
fn many_single_values_are_worked_out_at_once() {
    let values: Vec<String> = (0..50_000).map(|at| format!("\"v{at}\"")).collect();
    let spec = format!(
        "A ::= IA5String ({})\nB ::= A (SIZE (2))",
        values.join(" | ")
    );
    let started = std::time::Instant::now();

    assert_eq!(single_values_of(&spec, "B").as_array().unwrap().len(), 11);
    // Under a second when built for release, and a few in a debug build;
    // the bound is loose, to tell only a cost that grows as the square.
    assert!(started.elapsed() < std::time::Duration::from_secs(60));
}

#[test]
fn a_file_with_single_values_is_of_version_2_2() {
    let asni = |definitions: &str| {
        asnkit_compiler::compile_to_asni(&Input::String(format!(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{definitions}\nEND\n"
        )))
        .unwrap()
    };

    // The lowest minor version that has all the file holds.
    assert_eq!(asni("A ::= UTF8String (SIZE (1))")[4..6], [2, 0]);
    assert_eq!(asni("A ::= UTF8String (\"x\")")[4..6], [2, 2]);
    assert_eq!(
        asni("S ::= SEQUENCE { a UTF8String } (WITH COMPONENTS { a (\"x\") })")[4..6],
        [2, 2]
    );
    // A REAL with values, of the type or through references, across
    // modules, as the values are those the compiler works out since 2.2.
    assert_eq!(asni("A ::= REAL")[4..6], [2, 0]);
    assert_eq!(asni("A ::= INTEGER (1..2)\nB ::= A (1)")[4..6], [2, 0]);
    assert_eq!(asni("A ::= REAL (0..1)")[4..6], [2, 2]);
    assert_eq!(
        asni("A ::= REAL\nB ::= A\nS ::= SEQUENCE { b B (1) }")[4..6],
        [2, 2]
    );
    assert_eq!(
        asnkit_compiler::compile_to_asni(&Input::String(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nIMPORTS A FROM Bar;\nB ::= A (1)\nEND\n\
             Bar DEFINITIONS ::= BEGIN\nA ::= REAL\nEND\n"
                .to_string()
        ))
        .unwrap()[4..6],
        [2, 2]
    );
}

/// The values of a REAL in `real_values`, the field after `single_values`,
/// as `constraints_of()` finds those.
fn real_values_of(definitions: &str, name: &str) -> Value {
    let text = format!("Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{definitions}\nEND\n");
    let compiled = compile(&Input::String(text)).unwrap();
    let types = compiled[1][1][2].as_array().unwrap();
    let type_ = types
        .iter()
        .skip(1)
        .find(|assignment| assignment[1] == name)
        .map(|assignment| &assignment[2])
        .unwrap();
    let first = match type_[0].as_i64().unwrap() {
        10..=12 => 2,
        kind => panic!("A type of kind {kind}."),
    };

    type_.get(first + 12).cloned().unwrap_or(Value::Null)
}

/// The values of a REAL, as ranges and single values in the order of
/// X.680 51.4.2 NOTE, MIN and MAX at the ends, which are MINUS-INFINITY
/// and NOT-A-NUMBER (51.4.4), with minus zero less than plus zero, and
/// an UnsupportedValue if they may be more than the REAL permits.
#[test]
fn the_values_of_a_real() {
    let spec = "A ::= REAL (0..10)\n\
                B ::= REAL (0<..MAX)\n\
                C ::= REAL (MIN..<0)\n\
                D ::= REAL (-0)\n\
                E ::= REAL (-1..1 | 0.5..3 | 3<..4 | PLUS-INFINITY)\n\
                F ::= REAL (0..10, ...)\n\
                G ::= REAL (0..10) (5..20)\n\
                H ::= A (1..3)\n\
                I ::= A\n\
                J ::= REAL (0..10 EXCEPT (5 | 7..8))\n\
                K ::= REAL (ALL EXCEPT NOT-A-NUMBER)\n\
                L ::= REAL (MINUS-INFINITY..-0 | 0..PLUS-INFINITY)\n\
                M ::= REAL (WITH COMPONENTS { ..., base (10) } | -0)\n\
                N ::= REAL (v..w)\n\
                O ::= REAL ({ mantissa 1, base 10, exponent 2 } | 1)\n\
                P ::= REAL (0..10 EXCEPT { mantissa 1, base 10, exponent 0 })\n\
                Q ::= REAL (-0<..<0, ...)\n\
                R ::= REAL (0..10 EXCEPT (0 | PLUS-INFINITY))\n\
                S ::= REAL (0.1..1)\n\
                T ::= REAL (0.1<..<0.1000000000000000001)\n\
                U ::= REAL (CONSTRAINED BY {})\n\
                V ::= REAL (0..10 EXCEPT (5 ^ INCLUDES U))\n\
                W ::= REAL (0..10) (CONSTRAINED BY {})\n\
                X ::= REAL (0 | WITH COMPONENTS { ..., base (10) }) (0, ...)\n\
                Y ::= A (5, ...)\n\
                Z ::= REAL (MIN..MAX) (0, ...)\n\
                XA ::= X\n\
                XB ::= X (0..1, ...)\n\
                XC ::= REAL (0..10, ...) (5, ...)\n\
                v REAL ::= { mantissa 3, base 2, exponent -1 }\n\
                w REAL ::= 2.5";
    let excluded = |value: Value| json!([32, value]);
    let unsupported = json!([31]);

    assert_eq!(real_values_of(spec, "A"), json!([0, [6, 0, 10]]));
    assert_eq!(
        real_values_of(spec, "B"),
        json!([0, [6, excluded(json!(0)), [21]]])
    );
    assert_eq!(real_values_of(spec, "C"), json!([0, [6, [20], -0.0]]));
    assert_eq!(real_values_of(spec, "D"), json!([0, -0.0]));
    // Overlapping and touching spans are one.
    assert_eq!(real_values_of(spec, "E"), json!([0, [6, -1, 4], [26]]));
    assert_eq!(real_values_of(spec, "F"), json!([0, [6, 0, 10], MARKER]));
    assert_eq!(real_values_of(spec, "G"), json!([0, [6, 5, 10]]));
    assert_eq!(real_values_of(spec, "H"), json!([0, [6, 1, 3]]));
    // That of the type referred to, which is not written again.
    assert_eq!(real_values_of(spec, "I"), Value::Null);
    // A number other than a zero is not left out, as that of base 2 of
    // the same value is not (X.680 21.3, 21.8); a range is.
    assert_eq!(
        real_values_of(spec, "J"),
        json!([
            0,
            [6, 0, excluded(json!(7))],
            [6, excluded(json!(8)), 10],
            unsupported
        ])
    );
    assert_eq!(real_values_of(spec, "K"), json!([0, [6, [20], [26]]]));
    // Minus zero and plus zero have no value between them.
    assert_eq!(real_values_of(spec, "L"), json!([0, [6, [20], [26]]]));
    // The numbers but the zeros of the WITH COMPONENTS, which may permit
    // fewer, and minus zero.
    assert_eq!(
        real_values_of(spec, "M"),
        json!([
            0,
            [6, excluded(json!([27])), -0.0],
            [6, excluded(json!(0)), excluded(json!([26]))],
            unsupported
        ])
    );
    assert_eq!(real_values_of(spec, "N"), json!([0, [6, 1.5, 2.5]]));
    // A value in braces, which is not read, is any value: none is written.
    assert_eq!(real_values_of(spec, "O"), Value::Null);
    assert_eq!(
        real_values_of(spec, "P"),
        json!([0, [6, 0, 10], unsupported])
    );
    // A root with no value, which is extensible.
    assert_eq!(real_values_of(spec, "Q"), json!([0, MARKER]));
    // The zeros and the special values are left out.
    assert_eq!(
        real_values_of(spec, "R"),
        json!([0, [6, excluded(json!(0)), 10]])
    );
    // An end a binary64 does not hold is its nearest one, kept.
    assert_eq!(
        real_values_of(spec, "S"),
        json!([0, [6, 0.1, 1], unsupported])
    );
    assert_eq!(real_values_of(spec, "T"), json!([0, 0.1, unsupported]));
    // What is not known is never left out.
    assert_eq!(real_values_of(spec, "U"), Value::Null);
    assert_eq!(
        real_values_of(spec, "V"),
        json!([0, [6, 0, 10], unsupported])
    );
    assert_eq!(
        real_values_of(spec, "W"),
        json!([0, [6, 0, 10], unsupported])
    );

    // Of one that is extensible, the values it may have at all follow
    // the extension marker: those of the root of the type its last
    // constraint is applied to (X.680 50.11), if they are not all values.
    assert_eq!(
        real_values_of(spec, "X"),
        json!([
            0,
            0,
            unsupported,
            MARKER,
            [6, excluded(json!([27])), excluded(json!(-0.0))],
            [6, 0, excluded(json!([26]))],
            unsupported
        ])
    );
    assert_eq!(real_values_of(spec, "Y"), json!([0, 5, MARKER, [6, 0, 10]]));
    assert_eq!(real_values_of(spec, "Z"), json!([0, 0, MARKER]));
    assert_eq!(real_values_of(spec, "XA"), Value::Null);
    // Those of the root of the type it is applied to, of which the
    // extension marker and the additions are left out (X.680 50.11,
    // I.4.2.3).
    assert_eq!(
        real_values_of(spec, "XB"),
        json!([0, 0, unsupported, MARKER, 0, unsupported])
    );
    assert_eq!(
        real_values_of(spec, "XC"),
        json!([0, 5, MARKER, [6, 0, 10]])
    );

    // The restricted_to of a REAL is as it is written, as before 2.2.
    assert_eq!(
        range_of(spec, "E"),
        json!([0, [6, -1, 1], [6, 0.5, 3], [6, excluded(json!(3)), 4], [26]])
    );
    assert_eq!(range_of(spec, "G"), json!([0, [6, 0, 10], [6, 5, 20]]));
    assert_eq!(range_of(spec, "J"), json!([0, [6, 0, 10]]));
}

/// A REAL with no value is refused, as an INTEGER is.
#[test]
fn a_real_with_no_value_is_refused() {
    for spec in [
        "A ::= REAL (5..1)",
        "A ::= REAL (0..1) (2..3)",
        "A ::= REAL (-0<..<0)",
    ] {
        let text = format!("Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{spec}\nEND\n");
        let error = compile(&Input::String(text)).unwrap_err().to_string();

        assert!(error.contains("permits no value"), "{spec}: {error}");
    }
}
