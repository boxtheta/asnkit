// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

//! What XER decodes of XML given as the types of
//! `tests/files/xer_decoding.asn`, and what it rejects, held to what
//! `tests/files/xer_decoding.json` says, which was worked out of X.693
//! and X.680 and not taken from a runtime.

#![cfg(feature = "xer")]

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
    serde_json::from_slice(&fs::read(files().join("xer_decoding.json")).unwrap()).unwrap()
}

fn spec(lenient: bool) -> Specification {
    let data = fs::read(files().join("xer_decoding.asni")).unwrap();
    let mut options = Options::new(Codec::Xer);

    options.lenient = lenient;

    Specification::from_asni(&data, &Checks::default(), options).unwrap()
}

fn lenient(case: &Json) -> bool {
    case["lenient"].as_bool().unwrap_or(false)
}

#[test]
fn what_is_xer_is_decoded() {
    for case in cases()["decodes"].as_array().unwrap() {
        let spec = spec(lenient(case));
        let type_ = case["type"].as_str().unwrap();
        let xer = case["xer"].as_str().unwrap();
        let decoded = spec
            .decode(type_, xer.as_bytes())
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
fn what_is_not_xer_is_an_error_where_it_is() {
    for case in cases()["errors"].as_array().unwrap() {
        let spec = spec(lenient(case));
        let type_ = case["type"].as_str().unwrap();
        let xer = case["xer"].as_str().unwrap();
        let error = spec.decode(type_, xer.as_bytes()).unwrap_err();
        let Error::Decode(what, offset, found) = &error else {
            panic!("{case}: {error:?}");
        };

        assert_eq!(
            found.to_string(),
            case["location"].as_str().unwrap(),
            "{case}"
        );

        assert_eq!(*what, case["message"].as_str().unwrap(), "{case}");
        assert_eq!(Some(*offset as u64), case["offset"].as_u64(), "{case}");
    }
}

#[test]
fn reals_a_float_does_not_hold_are_errors() {
    let spec = spec(false);

    for (xer, message) in [
        (
            "<R><r>1E400</r></R>",
            "The number is too large for a REAL, a float of 64 bits here.",
        ),
        (
            "<R><r>1E-400</r></R>",
            "The number is not 0 and too close to 0 for a REAL, a float of 64 bits here.",
        ),
    ] {
        assert_eq!(
            spec.decode("R", xer.as_bytes()).unwrap_err().to_string(),
            format!("R.r: {message}")
        );
    }
}

/// What XER writes of a REAL is as it was: the special values are empty
/// elements (X.693 8.3.8), and the digits those of `repr()` of Python.
#[test]
fn a_real_is_written_as_it_was() {
    let spec = spec(false);
    let r = |value| Value::Map(vec![("r".into(), Value::Real(value))]);

    for (value, written) in [
        (f64::INFINITY, "<R><r><PLUS-INFINITY /></r></R>"),
        (f64::NEG_INFINITY, "<R><r><MINUS-INFINITY /></r></R>"),
        (f64::NAN, "<R><r><NOT-A-NUMBER /></r></R>"),
        (-0.0, "<R><r>-0</r></R>"),
        (0.0, "<R><r>0</r></R>"),
        (0.1, "<R><r>0.1E0</r></R>"),
        (40.0, "<R><r>4.0E1</r></R>"),
        (5e-324, "<R><r>5.0E-324</r></R>"),
        (1.5e16, "<R><r>1.5E16</r></R>"),
        (1e-7, "<R><r>1.0E-7</r></R>"),
        (f64::MAX, "<R><r>1.7976931348623157E308</r></R>"),
    ] {
        assert_eq!(
            String::from_utf8(spec.encode("R", &r(value)).unwrap()).unwrap(),
            written
        );
    }
}

/// The additions before the root members after them (X.680 25.20).
#[test]
fn members_of_a_sequence_are_written_in_their_order() {
    let spec = spec(false);
    let value = Value::Map(vec![
        ("a".into(), Value::Integer(1)),
        ("b".into(), Value::Integer(2)),
        ("c".into(), Value::Integer(3)),
    ]);

    assert_eq!(
        spec.encode("M", &value).unwrap(),
        b"<M><a>1</a><b>2</b><c>3</c></M>"
    );
}
