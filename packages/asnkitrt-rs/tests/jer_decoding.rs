// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

//! What JER decodes of JSON given as the types of
//! `tests/files/jer_decoding.asn`, and what it rejects, held to what
//! `tests/files/jer_decoding.json` says, which was worked out of X.697
//! and not taken from a runtime.

#![cfg(feature = "jer")]

mod common;

use std::fs;
use std::path::PathBuf;

use asnkitrt::Error;
use asnkitrt::container::Checks;
use asnkitrt::runtime::{Options, Specification};
use asnkitrt::types::Codec;
use asnkitrt::value::Value;
use common::{same, value_of};
use serde_json::Value as Json;

fn files() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/files")
}

fn cases() -> Json {
    serde_json::from_slice(&fs::read(files().join("jer_decoding.json")).unwrap()).unwrap()
}

fn spec(lenient: bool) -> Specification {
    let data = fs::read(files().join("jer_decoding.asni")).unwrap();
    let mut options = Options::new(Codec::Jer);

    options.lenient = lenient;

    Specification::from_asni(&data, &Checks::default(), options).unwrap()
}

fn lenient(case: &Json) -> bool {
    case["lenient"].as_bool().unwrap_or(false)
}

#[test]
fn what_is_jer_is_decoded() {
    for case in cases()["decodes"].as_array().unwrap() {
        let spec = spec(lenient(case));
        let type_ = case["type"].as_str().unwrap();
        let jer = case["jer"].as_str().unwrap();
        let decoded = spec
            .decode(type_, jer.as_bytes())
            .unwrap_or_else(|error| panic!("{case}: {error}"));

        assert!(
            same(&decoded, &value_of(&spec, type_, &case["value"])),
            "{case}: {decoded:?}"
        );

        // Which tells the sign of a zero too.
        if let Some(reencoded) = case["reencoded"].as_str() {
            assert_eq!(
                String::from_utf8(spec.encode(type_, &decoded).unwrap()).unwrap(),
                reencoded,
                "{case}"
            );
        }
    }
}

/// Each error tells where it is, in the value and in the data, and what
/// is wrong.
#[test]
fn what_is_not_jer_is_an_error_where_it_is() {
    for case in cases()["errors"].as_array().unwrap() {
        let spec = spec(lenient(case));
        let type_ = case["type"].as_str().unwrap();
        let jer = case["jer"].as_str().unwrap();
        let error = spec.decode(type_, jer.as_bytes()).unwrap_err();
        let Error::Decode(what, offset, found) = &error else {
            panic!("{case}: {error:?}");
        };
        let location = case["location"].as_str().unwrap();
        let message = case["message"].as_str().unwrap();

        assert_eq!(found.to_string(), location, "{case}");
        assert_eq!(*what, message, "{case}");
        assert_eq!(Some(*offset as u64), case["offset"].as_u64(), "{case}");
        assert_eq!(
            error.to_string(),
            format!("{location}: {message}"),
            "{case}"
        );
    }
}

/// What JER writes of a REAL is as it was: the special values, of a type
/// that has them, are the strings of X.697 23.2, and the digits those of
/// `repr()` of Python.
#[test]
fn a_real_is_written_as_it_was() {
    let spec = spec(false);
    let r = |value| Value::Map(vec![("r".into(), value)]);

    for (value, written) in [
        (f64::INFINITY, r#"{"r":"INF"}"#),
        (f64::NEG_INFINITY, r#"{"r":"-INF"}"#),
        (f64::NAN, r#"{"r":"NaN"}"#),
        (-0.0, r#"{"r":"-0"}"#),
        (0.0, r#"{"r":0.0}"#),
        (0.1, r#"{"r":0.1}"#),
        (40.0, r#"{"r":40.0}"#),
        (5e-324, r#"{"r":5e-324}"#),
        (1.5e16, r#"{"r":1.5e+16}"#),
        (1e-7, r#"{"r":1e-07}"#),
        (f64::MAX, r#"{"r":1.7976931348623157e+308}"#),
    ] {
        assert_eq!(
            String::from_utf8(spec.encode("R", &r(Value::Real(value))).unwrap()).unwrap(),
            written
        );
    }
}

#[test]
fn a_real_given_as_an_integer_is_written_as_one() {
    let spec = spec(false);
    let r = |value| Value::Map(vec![("r".into(), value)]);

    assert_eq!(
        spec.encode("R", &r(Value::Integer(40))).unwrap(),
        br#"{"r":40}"#
    );
    assert_eq!(
        spec.encode("R", &r(Value::Real(40.0))).unwrap(),
        br#"{"r":40.0}"#
    );
    assert_eq!(
        spec.decode("R", br#"{"r":40}"#).unwrap(),
        r(Value::Real(40.0))
    );
}

/// An integer a float holds only to the nearest one is written as it is,
/// and one it does not hold is not a REAL here.
#[test]
fn a_real_given_as_a_large_integer() {
    let spec = spec(false);
    let r = |value| Value::Map(vec![("r".into(), value)]);
    // The value of an integer, as S decodes it.
    let big = |text: &str| {
        let json = format!(r#"{{"a":{text}}}"#);
        let Value::Map(members) = spec.decode("S", json.as_bytes()).unwrap() else {
            panic!("{text}");
        };
        let Some((_, Value::BigInteger(bytes))) = members.into_iter().next() else {
            panic!("{text}");
        };

        r(Value::BigInteger(bytes))
    };
    // 2**1024 - 2**970 - 1, nearer the largest float than 2**1024, and
    // 2**1024 - 2**970, as near both.
    let largest = "179769313486231580793728971405303415079934132710037826936173778980444968292764750946649017977587207096330286416692887910946555547851940402630657488671505820681908902000708383676273854845817711531764475730270069855571366959622842914819860834936475292719074168444365510704342711559699508093042880177904174497791";
    let too_large = "179769313486231580793728971405303415079934132710037826936173778980444968292764750946649017977587207096330286416692887910946555547851940402630657488671505820681908902000708383676273854845817711531764475730270069855571366959622842914819860834936475292719074168444365510704342711559699508093042880177904174497792";

    assert_eq!(
        spec.encode("R", &r(Value::Integer((1 << 60) + 1))).unwrap(),
        br#"{"r":1152921504606846977}"#
    );
    assert_eq!(
        String::from_utf8(spec.encode("R", &big(largest)).unwrap()).unwrap(),
        format!(r#"{{"r":{largest}}}"#)
    );

    for text in [too_large, &format!("-{too_large}")] {
        assert_eq!(
            spec.encode("R", &big(text)).unwrap_err().to_string(),
            "R.r: The integer is too large for a REAL."
        );
    }
}
