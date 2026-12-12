// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

//! What JER decodes and encodes of the types of
//! `tests/files/jer_instructions.asn`, which have JER encoding
//! instructions, and what it rejects, held to what
//! `tests/files/jer_instructions.json` says, which was worked out of X.697
//! and not taken from a runtime.

#![cfg(feature = "jer")]

mod common;

use std::fs;
use std::path::PathBuf;

use asnkitrt::Error;
use asnkitrt::container::Checks;
use asnkitrt::runtime::{Options, Specification};
use asnkitrt::types::Codec;
use common::{same, value_of};
use serde_json::Value as Json;

fn files() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/files")
}

fn cases() -> Json {
    serde_json::from_slice(&fs::read(files().join("jer_instructions.json")).unwrap()).unwrap()
}

fn spec(lenient: bool) -> Specification {
    let data = fs::read(files().join("jer_instructions.asni")).unwrap();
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

/// What is not a value of the type as JER writes it is an error where it
/// is.
#[test]
fn what_jer_does_not_write_is_an_error_where_it_is() {
    for case in cases()["encode_errors"].as_array().unwrap() {
        let spec = spec(false);
        let type_ = case["type"].as_str().unwrap();
        let value = value_of(&spec, type_, &case["value"]);
        let error = spec.encode(type_, &value).unwrap_err();
        let Error::Encode(what, found) = &error else {
            panic!("{case}: {error:?}");
        };

        assert_eq!(
            found.to_string(),
            case["location"].as_str().unwrap(),
            "{case}"
        );
        assert_eq!(*what, case["message"].as_str().unwrap(), "{case}");
    }
}

/// The file is of version 3.0, as it has JER encoding instructions.
#[test]
fn the_file_is_of_version_3() {
    let data = fs::read(files().join("jer_instructions.asni")).unwrap();

    assert_eq!(&data[4..6], &[3, 0]);
}
