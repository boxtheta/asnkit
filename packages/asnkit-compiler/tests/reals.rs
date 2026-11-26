// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! Real numbers as written (X.680 12.9), which a REAL holds exactly
//! (21.5 NOTE 3), and asnkit as the double of IEEE 754 nearest them,
//! ties to even. Every one compiles, but for those of no finite double
//! and those not zero of which the double is zero, which are errors that
//! name the limit. A `LimitReached` tells those that ask for a precision
//! a double does not have: of more than 17 significant digits, or a whole
//! number written without an exponent, that are not their double.
//!
//! The table is that of the fifth review of the branch `object-fields`, a
//! choice made for the owner, who can change any row.

use asnkit_compiler::{CompileOptions, Input, LIMIT_REACHED, compile_to_asni_with_warnings};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Outcome {
    /// Compiles with no warning.
    Ok,
    /// Compiles with a `LimitReached` that names it.
    Warn,
    /// Is an error that names the limit.
    Error,
}

use Outcome::{Error, Ok, Warn};

/// Each number, and what becomes of it as a value, a default and the
/// bound of a constraint of a REAL.
const NUMBERS: &[(&str, Outcome)] = &[
    ("0.1", Ok),
    ("3.14159265358979323846", Warn),
    ("1.0e-10", Ok),
    ("6.02214076e23", Ok),
    ("1e400", Error),
    ("1.0e400", Error),
    ("0.5", Ok),
    ("0.25", Ok),
    ("1.5", Ok),
    ("2.5e3", Ok),
    ("1.10", Ok),
    ("1.100000000000000000000", Ok),
    ("0.1000", Ok),
    ("0.30000000000000000000", Ok),
    ("123456789.125000", Ok),
    ("9007199254740992", Ok),
    ("9007199254740993", Warn),
    ("9007199254740994", Ok),
    ("18446744073709551616", Ok),
    ("18446744073709551615", Warn),
    ("123456789012345678901234567890", Warn),
    ("1e22", Ok),
    ("1e23", Ok),
    ("1.7976931348623157e308", Ok),
    ("1.7976931348623158e308", Ok),
    ("1.797693134862315708145274237317043567981e308", Warn),
    ("2.2250738585072014e-308", Ok),
    ("4.9e-324", Ok),
    ("5e-324", Ok),
    ("4.94065645841246544e-324", Warn),
    ("1e-320", Ok),
    ("0.3", Ok),
    ("0.2", Ok),
    ("0.7", Ok),
    ("1.1", Ok),
    ("2.2", Ok),
    ("3.3", Ok),
    ("0.1e1", Ok),
    ("100.0", Ok),
    ("1.0", Ok),
    ("10", Ok),
    ("-0.1", Ok),
    ("-3.14159", Ok),
    ("2.718281828459045", Ok),
    ("2.7182818284590452353602874713527", Warn),
    ("1.4142135623730951", Ok),
    ("1.41421356237309504880", Warn),
    ("0.333333333333333", Ok),
    ("0.3333333333333333", Ok),
    ("0.33333333333333333", Ok),
    ("0.333333333333333333333", Warn),
    ("3.141592653589793", Ok),
    ("3.1415926535897932", Ok),
    ("3.14159265358979", Ok),
    ("299792458", Ok),
    ("6.62607015e-34", Ok),
    ("1.602176634e-19", Ok),
    ("0.000001", Ok),
    ("1e-7", Ok),
    ("123.456", Ok),
    ("99.99", Ok),
    ("0.01", Ok),
    ("1e10", Ok),
    ("1E10", Ok),
    ("1.5E+3", Ok),
    ("4.35", Ok),
    ("2.675", Ok),
    ("0.30000000000000004", Ok),
    ("0.1e-1", Ok),
    ("72057594037927936", Ok),
    ("72057594037927937", Warn),
    ("1e16", Ok),
    ("10000000000000001", Warn),
    ("0.0", Ok),
    ("-0.0", Ok),
    ("0e0", Ok),
    ("0.00", Ok),
    ("0.00e1", Ok),
    ("0", Ok),
    ("0.10000000000000001", Ok),
    (
        "0.1000000000000000055511151231257827021181583404541015625",
        Ok,
    ),
    ("4.9E-324", Ok),
    ("9007199254740993.0", Warn),
    ("0.69999999999999996", Ok),
    ("3.1415926535897931", Ok),
    ("1.5e-400", Error),
];

fn module(body: &str) -> Input {
    Input::String(format!("M DEFINITIONS ::= BEGIN\n{body}\nEND\n"))
}

fn outcome(body: &str, number: &str) -> Outcome {
    // A range of a REAL is told as checked by no runtime, which is not
    // what is looked at here.
    let compiled =
        compile_to_asni_with_warnings(&module(body), &CompileOptions::default()).map(|mut c| {
            c.warnings
                .retain(|warning| !warning.message.contains("which no runtime checks"));
            c
        });

    match compiled {
        Err(error) => {
            assert!(
                error.message.contains(number) && error.message.contains("a limit of asnkit"),
                "{body}: {}",
                error.message
            );

            Error
        }
        Result::Ok(compiled) if compiled.warnings.is_empty() => Ok,
        Result::Ok(compiled) => {
            assert_eq!(
                compiled.warnings.len(),
                1,
                "{body}: {:?}",
                compiled.warnings
            );
            assert_eq!(compiled.warnings[0].kind, LIMIT_REACHED, "{body}");
            assert!(
                compiled.warnings[0]
                    .message
                    .contains(&format!("'{}'", number.trim_start_matches('-'))),
                "{body}: {}",
                compiled.warnings[0].message
            );

            Warn
        }
    }
}

#[test]
fn each_real_number_is_held_as_its_table_says() {
    let mut wrong = Vec::new();

    for (number, expected) in NUMBERS {
        for body in [
            format!("r REAL ::= {number}"),
            format!("S ::= SEQUENCE {{ a REAL DEFAULT {number} }}"),
            format!("R ::= REAL (MIN..{number})"),
        ] {
            let got = outcome(&body, number);

            if got != *expected {
                wrong.push(format!("{body}: {got:?}, not {expected:?}"));
            }
        }
    }

    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_warning_tells_the_number_the_double_and_where() {
    let compiled = compile_to_asni_with_warnings(
        &module("r REAL ::= 3.14159265358979323846"),
        &CompileOptions::default(),
    )
    .unwrap();

    assert_eq!(
        compiled.warnings[0].message,
        "The real number '3.14159265358979323846' is held as 3.141592653589793e0, the double \
         of IEEE 754 nearest it, which has fewer digits than it is written with: asnkit holds a \
         REAL as such a double, a limit of asnkit, at line 2, column 12."
    );

    let compiled = compile_to_asni_with_warnings(
        &module("S ::= SEQUENCE { a REAL DEFAULT 9007199254740993 }"),
        &CompileOptions::default(),
    )
    .unwrap();

    assert_eq!(
        compiled.warnings[0].message,
        "The number '9007199254740993', a value of a REAL in module 'M', is held as \
         9.007199254740992e15, the double of IEEE 754 nearest it, which is not it: asnkit holds \
         a REAL as such a double, a limit of asnkit."
    );
}

#[test]
fn the_warnings_are_counted_and_the_first_are_told() {
    // Each number once, however often it is written; of more than five,
    // the first five, and how many more.
    let values: Vec<String> = (1..=8)
        .map(|digit| format!("v{digit} REAL ::= 0.1234567890123456789{digit}"))
        .collect();
    let compiled =
        compile_to_asni_with_warnings(&module(&values.join("\n")), &CompileOptions::default())
            .unwrap();

    assert_eq!(compiled.warnings.len(), 6, "{:?}", compiled.warnings);
    assert!(compiled.warnings.iter().all(|w| w.kind == LIMIT_REACHED));
    assert!(
        compiled.warnings[5]
            .message
            .starts_with("3 more real numbers are held as doubles that have fewer digits"),
        "{}",
        compiled.warnings[5].message
    );

    let compiled = compile_to_asni_with_warnings(
        &module(
            "S ::= SEQUENCE { a REAL DEFAULT 9007199254740993, b REAL DEFAULT 9007199254740993 }",
        ),
        &CompileOptions::default(),
    )
    .unwrap();

    assert_eq!(compiled.warnings.len(), 1, "{:?}", compiled.warnings);
}

/// The double a default of a REAL is held as in the compiled
/// specification of `S ::= SEQUENCE { a REAL DEFAULT literal }`.
fn held_default(literal: &str) -> serde_json::Value {
    let compiled = asnkit_compiler::compile(&module(&format!(
        "S ::= SEQUENCE {{ a REAL DEFAULT {literal} }}"
    )))
    .unwrap_or_else(|error| panic!("{}", error.message));

    fn member(node: &serde_json::Value) -> Option<serde_json::Value> {
        let items = node.as_array()?;

        if items.first() == Some(&serde_json::json!(4))
            && items.get(1) == Some(&serde_json::json!("a"))
        {
            return Some(items.get(4).cloned().unwrap_or_default());
        }

        items.iter().find_map(member)
    }

    member(&compiled).unwrap()
}

/// The exponent is taken exactly, whatever its size and however many
/// zeros come before the digits: `0.` and a million zeros and `1e1000001`
/// is 1, which the parser of Rust's floats, of which the exponent stops
/// growing at 65536, took for one so small that its double is zero.
#[test]
fn an_exponent_of_any_size_is_taken_exactly() {
    let zeros = "0".repeat(1_000_000);

    assert_eq!(
        held_default(&format!("0.{zeros}1e1000001")),
        serde_json::json!(1.0)
    );
    assert_eq!(
        held_default(&format!("1{zeros}e-1000000")),
        serde_json::json!(1.0)
    );
    assert_eq!(
        held_default(&format!("0.{zeros}25e1000001")),
        serde_json::json!(2.5)
    );
}

/// A number of more significant digits than any double has, 767, is not
/// exactly one (`source.rs` tests that its digits are not multiplied
/// out), and the warning tells the beginning and the end of it, not a million
/// digits.
#[test]
fn a_long_number_is_told_in_a_bounded_message_without_arithmetic() {
    let digits = "3".repeat(1_000_000);
    let compiled = compile_to_asni_with_warnings(
        &module(&format!("r REAL ::= 1.{digits}")),
        &CompileOptions::default(),
    )
    .unwrap();
    let message = &compiled.warnings[0].message;

    assert!(message.len() < 400, "{} bytes", message.len());
    assert!(
        message.starts_with("The real number '1.33333333333333333333")
            && message
                .contains("...33333333' (of 1000002 characters) is held as 1.3333333333333333e0"),
        "{message}"
    );
}
