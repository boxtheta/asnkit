// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

//! Extension additions of 64 and more in PER and UPER, held to what
//! `tests/files/per_extensions.json` says each makes of the types of
//! `tests/files/per_extensions.asn`, which was worked out of X.691 and
//! not taken from a runtime.

mod common;

use std::fs;
use std::path::PathBuf;

use asnkitrt::Error;
use asnkitrt::container::Checks;
use asnkitrt::runtime::{Options, Specification};
use asnkitrt::types::Codec;
use common::{hex, same, value_of};
use serde_json::Value as Json;

const CODECS: [(&str, Codec); 2] = [("per", Codec::Per), ("uper", Codec::Uper)];

fn files() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/files")
}

fn cases() -> Json {
    serde_json::from_slice(&fs::read(files().join("per_extensions.json")).unwrap()).unwrap()
}

fn spec(codec: Codec) -> Specification {
    let data = fs::read(files().join("per_extensions.asni")).unwrap();

    Specification::from_asni(&data, &Checks::default(), Options::new(codec)).unwrap()
}

fn codec_named(name: &str) -> Codec {
    CODECS.iter().find(|(n, _)| *n == name).unwrap().1
}

#[test]
fn values_are_encoded_and_decoded_as_the_standard_says() {
    let mut tried = 0;

    for (name, codec) in CODECS {
        let spec = spec(codec);

        for case in cases()["cases"].as_array().unwrap() {
            let type_ = case["type"].as_str().unwrap();
            let value = value_of(&spec, type_, &case["value"]);
            let what = format!("{name} {type_} {}", case["value"]);
            let expected = hex(case[name].as_str().unwrap());
            let encoded = spec
                .encode(type_, &value)
                .unwrap_or_else(|error| panic!("{what}: {error}"));

            assert_eq!(encoded, expected, "{what}");

            let decoded = spec
                .decode(type_, &expected)
                .unwrap_or_else(|error| panic!("{what}: {error}"));

            assert!(same(&decoded, &value), "{what}: {decoded:?}");

            tried += 1;
        }
    }

    assert_eq!(tried, 2 * cases()["cases"].as_array().unwrap().len());
}

#[test]
fn additions_of_a_later_version_are_skipped() {
    for case in cases()["decodes"].as_array().unwrap() {
        let type_ = case["type"].as_str().unwrap();
        let spec = spec(codec_named(case["codec"].as_str().unwrap()));
        let encoded = hex(case["encoded"].as_str().unwrap());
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
    for case in cases()["errors"].as_array().unwrap() {
        let type_ = case["type"].as_str().unwrap();
        let spec = spec(codec_named(case["codec"].as_str().unwrap()));

        match case["operation"].as_str().unwrap() {
            "encode" => {
                let result = spec.encode(type_, &value_of(&spec, type_, &case["value"]));

                assert!(
                    matches!(result, Err(Error::Encode(..))),
                    "{case}: {result:?}"
                );
            }
            _ => {
                let encoded = hex(case["encoded"].as_str().unwrap());
                let result = spec.decode(type_, &encoded);

                assert!(
                    matches!(result, Err(Error::Decode(..))),
                    "{case}: {result:?}"
                );
            }
        }
    }
}

#[test]
fn the_messages_tell_what_is_not_supported() {
    for (name, codec) in CODECS {
        let spec = spec(codec);
        let too_many = if name == "per" { "e08080" } else { "f01000" };
        let value = value_of(
            &spec,
            "Seq128",
            &serde_json::json!({"a": true, "e127": true}),
        );

        for error in [
            spec.encode("Seq128", &value).unwrap_err(),
            spec.decode("Seq128", &hex(too_many)).unwrap_err(),
        ] {
            assert!(
                error
                    .to_string()
                    .contains("Normally small length number >127 is not yet supported."),
                "{name}: {error}"
            );
        }

        let error = spec.decode("Choice70", &hex("c000")).unwrap_err();

        assert!(
            error
                .to_string()
                .contains("Expected a normally small number of a byte or more."),
            "{name}: {error}"
        );
    }
}

#[test]
fn a_cut_or_changed_encoding_is_an_error_and_not_a_panic() {
    for (name, codec) in CODECS {
        let spec = spec(codec);

        for case in cases()["cases"].as_array().unwrap() {
            let type_ = case["type"].as_str().unwrap();
            let encoded = hex(case[name].as_str().unwrap());

            for end in 0..encoded.len() {
                assert!(
                    spec.decode(type_, &encoded[..end]).is_err(),
                    "{name} {type_} cut at {end}"
                );
            }

            for index in 0..encoded.len() {
                for flip in [0x01u8, 0x80, 0xff] {
                    let mut changed = encoded.clone();

                    changed[index] ^= flip;

                    let _ = spec.decode(type_, &changed);
                }
            }
        }
    }
}
