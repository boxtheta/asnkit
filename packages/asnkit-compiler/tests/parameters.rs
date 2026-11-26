// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! A parameterized type given its actual parameters (X.683 8, 9) is what
//! it is with them: a dummy type is the type given, and a dummy value the
//! value given, in its constraints and in the defaults of its members.

use asnkit_compiler::{Input, compile};
use serde_json::{Value, json};

fn module(body: &str) -> Input {
    Input::String(format!(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{body}\nEND\n"
    ))
}

/// The members of the compiled type `name`, in the compact form of the
/// nodes (`[1, [0, [2, module, [0, [3, name, type], ...]]]]`): each
/// `[4, name, type, optional, default]`.
fn members(body: &str, name: &str) -> Vec<Value> {
    let nodes = compile(&module(body)).unwrap();
    let types = nodes[1][1][2].as_array().unwrap();
    let found = types[1..]
        .iter()
        .find(|node| node[1] == name)
        .unwrap_or_else(|| panic!("no {name} in {nodes}"));

    found[2][1].as_array().unwrap()[1..].to_vec()
}

/// A dummy value in a default, of a member or of a member of an extension
/// addition group, is the value given, where it was its name, which the
/// runtime for Rust refused the file for: given as a number, by
/// reference, or as TRUE, which is read as a type.
#[test]
fn a_dummy_value_in_a_default_is_the_value_given() {
    let types = "R {INTEGER:dflt} ::= SEQUENCE { a INTEGER DEFAULT dflt, ..., \
                 [[ c INTEGER DEFAULT dflt ]] }\n\
                 U {T, T:v} ::= SEQUENCE { a T DEFAULT v }\nfive INTEGER ::= 5\n";
    let r = members(&format!("{types}I3 ::= R {{5}}"), "I3");

    assert_eq!(r[0][4], json!(5), "{r:?}");
    assert_eq!(r[2][1][1][4], json!(5), "{r:?}");

    for (given, expected) in [("BOOLEAN, TRUE", json!(true)), ("INTEGER, five", json!(5))] {
        let u = members(&format!("{types}I4 ::= U {{{given}}}"), "I4");

        assert_eq!(u[0][4], expected, "{given}: {u:?}");
    }
}

/// A dummy parameter of the name of a type or a value of the module is
/// the parameter, and not that type or value: the default of `Q` was
/// TRUE, of the value `v` of the module, and that of `X` 5.
#[test]
fn a_dummy_parameter_is_not_what_the_module_names_so() {
    let q = members(
        "P {INTEGER: v} ::= SEQUENCE { a INTEGER DEFAULT v }\nv BOOLEAN ::= TRUE\nQ ::= P {5}",
        "Q",
    );

    assert_eq!(q[0][4], json!(5), "{q:?}");

    let x = members(
        "T ::= BOOLEAN\nv INTEGER ::= 5\nP {T, T:v} ::= SEQUENCE { a T DEFAULT v }\n\
         X ::= P {INTEGER, 3}",
        "X",
    );

    assert_eq!(x[0][4], json!(3), "{x:?}");
}

/// Whether a compiled specification, in the compact form of the nodes,
/// has a node of a kind that only a syntax tree may hold: an object (47),
/// a field of one (48), an object left as its text (49) or an object set
/// (50), which a runtime does not load.
fn has_tree_node(node: &Value) -> bool {
    match node {
        Value::Array(items) => match items.first() {
            // A list: what is in it.
            Some(Value::Number(kind)) if kind.as_u64() == Some(0) => {
                items[1..].iter().any(has_tree_node)
            }
            Some(Value::Number(kind)) => {
                matches!(kind.as_u64(), Some(47..=50)) || items[1..].iter().any(has_tree_node)
            }
            _ => items.iter().any(has_tree_node),
        },
        _ => false,
    }
}

/// An actual value in braces is read by its governor, the type given for
/// it where that is a dummy, as a default written so is (X.683 8.3, 9.2),
/// where it was left as the text of an object, which the runtime for Rust
/// refused the whole file for. What is not of the type is an error, and
/// what is not read is told, and compiled as a default no runtime uses.
#[test]
fn a_value_in_braces_given_for_a_dummy_value_is_read_by_its_governor() {
    let q = "Q {T, T:d} ::= SEQUENCE { a T DEFAULT d }\nR ::= SEQUENCE { i INTEGER }\n\
             P {INTEGER:n, R:r} ::= SEQUENCE { a R DEFAULT r, b INTEGER DEFAULT n }\n";

    for (given, written) in [
        (
            "OBJECT IDENTIFIER, { 1 2 }",
            "OBJECT IDENTIFIER DEFAULT { 1 2 }",
        ),
        (
            "REAL, { mantissa 1, base 2, exponent 0 }",
            "REAL DEFAULT { mantissa 1, base 2, exponent 0 }",
        ),
        ("R, { i 1 }", "R DEFAULT { i 1 }"),
        (
            "SEQUENCE OF INTEGER, { 1, 2 }",
            "SEQUENCE OF INTEGER DEFAULT { 1, 2 }",
        ),
        (
            "BIT STRING { x(1) }, { x }",
            "BIT STRING { x(1) } DEFAULT { x }",
        ),
    ] {
        let body = format!("{q}X ::= Q {{{given}}}\nW ::= SEQUENCE {{ a {written} }}");

        // The default, where the tag differs: of a dummy type, it is
        // explicit (X.680 31.2.7).
        assert_eq!(
            members(&body, "X")[0][4],
            members(&body, "W")[0][4],
            "{given}"
        );
    }

    let body = format!("{q}V ::= P {{3, {{ i 4 }}}}\nOther ::= INTEGER");
    let v = members(&body, "V");

    assert_eq!(v[0][4], json!([30, [0, [29, "i", 4]]]), "{v:?}");
    assert_eq!(v[1][4], json!(3), "{v:?}");

    // The runtime for Rust loads the file, and uses the other types.
    let asni = asnkit_compiler::compile_to_asni(&module(&body)).unwrap();
    let spec = asnkitrt::runtime::Specification::from_asni(
        &asni,
        &asnkitrt::container::Checks::default(),
        asnkitrt::runtime::Options::new(asnkitrt::types::Codec::Der),
    )
    .unwrap();

    assert_eq!(
        spec.encode("Other", &asnkitrt::value::Value::Integer(5))
            .unwrap(),
        [2, 1, 5]
    );

    // Not of the type, which is its governor.
    for given in ["INTEGER, { 1 2 }", "OCTET STRING, { a 1 }", "REAL, { 1 2 }"] {
        let error = compile(&module(&format!("{q}X ::= Q {{{given}}}"))).unwrap_err();

        assert!(
            error
                .message
                .starts_with("Actual parameter 2 of 'Q' in type 'X' in module 'M' is {"),
            "{given}: {error}"
        );
    }

    // Not read: told, and no node of a syntax tree is compiled.
    for given in [
        "OBJECT IDENTIFIER, { 1 , }",
        "INTEGER, { a | b }",
        "INTEGER, { &a 1 }",
    ] {
        let input = module(&format!("{q}X ::= Q {{{given}}}"));
        let compiled = asnkit_compiler::compile_to_asni_with_warnings(
            &input,
            &asnkit_compiler::CompileOptions::default(),
        )
        .unwrap();

        assert!(
            compiled
                .warnings
                .iter()
                .any(|warning| warning.kind == asnkit_compiler::NOT_READ
                    && (warning
                        .message
                        .starts_with("The default of 'X.a' in module 'M'")
                        || warning
                            .message
                            .starts_with("Actual parameter 2 of 'Q' in type 'X' in module 'M'"))),
            "{given}: {:?}",
            compiled.warnings
        );
        assert!(!has_tree_node(&compile(&input).unwrap()), "{given}");
        asnkitrt::runtime::Specification::from_asni(
            &compiled.asni,
            &asnkitrt::container::Checks::default(),
            asnkitrt::runtime::Options::new(asnkitrt::types::Codec::Der),
        )
        .unwrap_or_else(|error| panic!("{given}: {error}"));
    }
}

/// A value of a CHOICE, as `a : 1`, a special value of a REAL, as
/// `PLUS-INFINITY`, and a SEQUENCE OF of values in braces given for a
/// dummy value are read by its governor, as a default written so is: the
/// first was not read, and the second taken for a type, each told as
/// information from objects or a name given actual parameters, which
/// neither is (X.683 9.2).
#[test]
fn values_of_every_form_given_for_dummy_values_are_read_by_their_governor() {
    let q = "Q {T, T:d} ::= SEQUENCE { a T DEFAULT d }\nS ::= SEQUENCE { i INTEGER }\n";

    for (given, written) in [
        (
            "CHOICE { x INTEGER, y BOOLEAN }, x : 1",
            "CHOICE { x INTEGER, y BOOLEAN } DEFAULT x : 1",
        ),
        ("REAL, PLUS-INFINITY", "REAL DEFAULT PLUS-INFINITY"),
        ("REAL, MINUS-INFINITY", "REAL DEFAULT MINUS-INFINITY"),
        (
            "SEQUENCE OF S, { { i 1 }, { i 2 } }",
            "SEQUENCE OF S DEFAULT { { i 1 }, { i 2 } }",
        ),
    ] {
        let body = format!("{q}X ::= Q {{{given}}}\nW ::= SEQUENCE {{ a {written} }}");
        let compiled =
            asnkit_compiler::compile_to_asni_with_warnings(&module(&body), &Default::default())
                .unwrap();

        assert!(
            compiled.warnings.is_empty(),
            "{given}: {:?}",
            compiled.warnings
        );
        assert_eq!(
            members(&body, "X")[0][4],
            members(&body, "W")[0][4],
            "{given}"
        );
    }

    let error = compile(&module(&format!(
        "{q}X ::= Q {{CHOICE {{ x INTEGER }}, z : 1}}"
    )))
    .unwrap_err();

    assert!(
        error.message.starts_with(
            "Actual parameter 2 of 'Q' in type 'X' in module 'M' is z : 1, which names 'z'"
        ),
        "{error}"
    );
}

/// A value given for a dummy value is written in each default it is in,
/// which is what a compiled specification has, and has a limit, of the
/// parts of the values so written in all the types given actual
/// parameters: 6000 members `DEFAULT d` given 6000 integers for `d` ran
/// out of memory. Fewer compile, and more is an error that names the
/// limit, which is met as the values are written, before more is.
#[test]
fn values_given_for_dummy_values_in_many_defaults_have_a_limit() {
    let instance = |members: usize, items: usize| {
        let defaults: Vec<String> = (0..members)
            .map(|at| format!("m{at} T DEFAULT d"))
            .collect();

        module(&format!(
            "P {{T, T:d}} ::= SEQUENCE {{ {} }}\nX ::= P {{SEQUENCE OF INTEGER, {{ {} }}}}",
            defaults.join(", "),
            vec!["1"; items].join(", ")
        ))
    };

    // 2048 parts of 1024 values each, 2 097 152 in all.
    assert!(compile(&instance(2048, 1023)).is_ok());

    let Err(error) = compile(&instance(2049, 1023)) else {
        panic!("2049 defaults of 1024 parts each compiled");
    };

    assert!(
        error.message.starts_with(
            "The types given actual parameters put more than 2097152 parts of values, integers \
             and values in braces with what is in them, in the place of dummy values in defaults"
        ),
        "{error}"
    );
}

/// A name is looked up in the module where it is written: an actual
/// parameter where the type is given it, through a parameterized type
/// that gives it to another, as a member or as what `COMPONENTS OF` takes
/// in, and a member given actual parameters, taken in from another module,
/// in that module. Each was looked up in the module of the parameterized
/// type, or of the type that takes it in, in silence.
#[test]
fn a_name_is_looked_up_where_it_is_written() {
    use asnkitrt::container::Checks;
    use asnkitrt::runtime::{Options, Specification};
    use asnkitrt::types::Codec;
    use asnkitrt::value::Value;

    let m1 = "M1 DEFINITIONS IMPLICIT TAGS ::= BEGIN\nIMPORTS PT, PM, B FROM M2;\n\
              A ::= SEQUENCE { a INTEGER }\nP {T} ::= SEQUENCE { mine T }\nL ::= BOOLEAN\n\
              S ::= PT {A}\nSM ::= PM {A}\nSB ::= SEQUENCE { COMPONENTS OF B, z NULL }\nEND";
    let m2 = "M2 DEFINITIONS IMPLICIT TAGS ::= BEGIN\nEXPORTS PT, PM, B;\n\
              Q {U} ::= SEQUENCE { COMPONENTS OF U, y NULL }\nPT {T} ::= Q {T}\n\
              R {U} ::= SEQUENCE { m U }\nPM {T} ::= R {T}\nA ::= SEQUENCE { wrong NULL }\n\
              P {T} ::= SEQUENCE { theirs T }\nL ::= INTEGER\n\
              B ::= SEQUENCE { p P {L} OPTIONAL }\nEND";
    let map = |members: Vec<(&str, Value<'static>)>| {
        Value::Map(
            members
                .into_iter()
                .map(|(name, value)| (name.to_string().into(), value))
                .collect(),
        )
    };
    let a = map(vec![("a", Value::Integer(1))]);

    for files in [[m1, m2], [m2, m1]] {
        let asni = asnkit_compiler::compile_to_asni(&Input::String(files.join("\n"))).unwrap();
        let spec =
            Specification::from_asni(&asni, &Checks::default(), Options::new(Codec::Der)).unwrap();

        // a INTEGER 1 and y NULL.
        assert_eq!(
            spec.encode_in(
                "M1",
                "S",
                &map(vec![("a", Value::Integer(1)), ("y", Value::Null)])
            )
            .unwrap(),
            [0x30, 0x05, 0x02, 0x01, 0x01, 0x05, 0x00]
        );
        // m, the A of M1, of a 1.
        assert_eq!(
            spec.encode_in("M1", "SM", &map(vec![("m", a.clone())]))
                .unwrap(),
            [0x30, 0x05, 0x30, 0x03, 0x02, 0x01, 0x01]
        );
        // p, the P {L} of M2, of an INTEGER 5, and z NULL.
        assert_eq!(
            spec.encode_in(
                "M1",
                "SB",
                &map(vec![
                    ("p", map(vec![("theirs", Value::Integer(5))])),
                    ("z", Value::Null)
                ])
            )
            .unwrap(),
            [0x30, 0x07, 0x30, 0x03, 0x02, 0x01, 0x05, 0x05, 0x00]
        );
    }
}

/// At the top of a type, `D ::= P {L}` across modules has the `L` where it
/// is written, and a value given as an actual parameter from another
/// module is the value of that module, which a default given it has.
#[test]
fn an_actual_parameter_from_another_module_is_of_that_module() {
    use asnkitrt::container::Checks;
    use asnkitrt::runtime::{Options, Specification};
    use asnkitrt::types::Codec;
    use asnkitrt::value::Value;

    let m1 = "M1 DEFINITIONS IMPLICIT TAGS ::= BEGIN\nIMPORTS P, PV FROM M2;\nL ::= BOOLEAN\n\
              v INTEGER ::= 5\nD ::= P {L}\nE ::= PV {v}\nEND";
    let m2 = "M2 DEFINITIONS IMPLICIT TAGS ::= BEGIN\nEXPORTS P, PV;\n\
              P {T} ::= SEQUENCE { t T }\nL ::= INTEGER\nv INTEGER ::= 111\n\
              PV {INTEGER:x} ::= SEQUENCE { t INTEGER DEFAULT x }\nEND";

    for files in [[m1, m2], [m2, m1]] {
        let asni = asnkit_compiler::compile_to_asni(&Input::String(files.join("\n"))).unwrap();
        let spec =
            Specification::from_asni(&asni, &Checks::default(), Options::new(Codec::Der)).unwrap();
        let t = |value: Value<'static>| Value::Map(vec![("t".into(), value)]);

        // t, the L of M1, a BOOLEAN.
        assert_eq!(
            spec.encode_in("M1", "D", &t(Value::Boolean(true))).unwrap(),
            [0x30, 0x03, 0x01, 0x01, 0xff]
        );
        // t of the default 5, the v of M1, is left out (X.690 11.5).
        assert_eq!(
            spec.encode_in("M1", "E", &t(Value::Integer(5))).unwrap(),
            [0x30, 0x00]
        );
    }
}
