// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

//! Defaults of members in every codec, held to what
//! `tests/files/defaults.json` says each makes of the types of
//! `tests/files/defaults.asn`, which was worked out of the standards and
//! not taken from a runtime: a member left out has its default when
//! decoded, and a value equal to its default is left out when encoded
//! (X.690 11.5, X.691 19.5, X.696 16.3).

mod common;

use std::fs;
use std::path::PathBuf;

use asnkitrt::Error;
use asnkitrt::container::Checks;
use asnkitrt::runtime::{Options, Specification};
use asnkitrt::types::Codec;
use common::{hex, same, value_of};
use serde_json::Value as Json;

const CODECS: [(&str, Codec); 7] = [
    ("ber", Codec::Ber),
    ("der", Codec::Der),
    ("oer", Codec::Oer),
    ("per", Codec::Per),
    ("uper", Codec::Uper),
    ("jer", Codec::Jer),
    ("xer", Codec::Xer),
];

fn files() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/files")
}

fn cases() -> Json {
    serde_json::from_slice(&fs::read(files().join("defaults.json")).unwrap()).unwrap()
}

fn spec(codec: Codec) -> Specification {
    let data = fs::read(files().join("defaults.asni")).unwrap();

    Specification::from_asni(&data, &Checks::default(), Options::new(codec)).unwrap()
}

fn codec_named(name: &str) -> Codec {
    CODECS.iter().find(|(n, _)| *n == name).unwrap().1
}

/// The bytes of an encoding as a case has them: hexadecimal for the
/// binary codecs, the text for the others.
fn encoding_of(name: &str, written: &str) -> Vec<u8> {
    match name {
        "jer" | "xer" => written.as_bytes().to_vec(),
        _ => hex(written),
    }
}

/// A codec that is not built in is not tried.
fn unsupported<T>(result: &Result<T, Error>) -> bool {
    matches!(result, Err(Error::Unsupported(..)))
}

#[test]
fn values_are_encoded_and_decoded_as_the_standards_say() {
    let mut tried = 0;

    for (name, codec) in CODECS {
        let spec = spec(codec);

        for case in cases()["cases"].as_array().unwrap() {
            let Some(written) = case[name].as_str() else {
                continue;
            };
            let type_ = case["type"].as_str().unwrap();
            let value = value_of(&spec, type_, &case["value"]);
            let what = format!("{name} {type_} {}", case["value"]);
            let encoded = spec.encode(type_, &value);

            if unsupported(&encoded) {
                continue;
            }

            let expected = encoding_of(name, written);

            assert_eq!(
                encoded.unwrap_or_else(|error| panic!("{what}: {error}")),
                expected,
                "{what}"
            );

            let decoded = spec
                .decode(type_, &expected)
                .unwrap_or_else(|error| panic!("{what}: {error}"));
            let wanted = match case.get("decoded") {
                Some(decoded) => value_of(&spec, type_, decoded),
                None => value.clone(),
            };

            assert!(same(&decoded, &wanted), "{what}: {decoded:?}");
            tried += 1;
        }
    }

    assert!(tried > 0, "{tried}");
}

#[test]
fn encodings_of_others_are_decoded() {
    for case in cases()["decodes"].as_array().into_iter().flatten() {
        let name = case["codec"].as_str().unwrap();
        let type_ = case["type"].as_str().unwrap();
        let spec = spec(codec_named(name));
        let encoded = encoding_of(name, case["encoded"].as_str().unwrap());
        let decoded = spec
            .decode(type_, &encoded)
            .unwrap_or_else(|error| panic!("{case}: {error}"));

        assert!(
            same(&decoded, &value_of(&spec, type_, &case["value"])),
            "{case}: {decoded:?}"
        );
    }
}

#[test]
fn what_is_wrong_is_an_error() {
    for case in cases()["errors"].as_array().into_iter().flatten() {
        let name = case["codec"].as_str().unwrap();
        let type_ = case["type"].as_str().unwrap();
        let spec = spec(codec_named(name));
        let encoded = encoding_of(name, case["encoded"].as_str().unwrap());

        assert!(spec.decode(type_, &encoded).is_err(), "{case}");
    }
}
