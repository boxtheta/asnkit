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
