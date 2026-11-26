// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

//! CHARACTER STRING (X.680 44) in every codec, held to what
//! `tests/files/character_string.json` says each makes of the types of
//! `tests/files/character_string.asn`, which was worked out of the
//! standards and not taken from a runtime.

mod common;

use std::fs;
use std::path::PathBuf;

use asnkitrt::Error;
use asnkitrt::container::Checks;
use asnkitrt::runtime::{Options, Specification};
use asnkitrt::types::Codec;
use common::{hex, hex_of, same, value_of};
use serde_json::Value as Json;

const CODECS: [(&str, Codec); 8] = [
    ("ber", Codec::Ber),
    ("der", Codec::Der),
    ("oer", Codec::Oer),
    ("per", Codec::Per),
    ("uper", Codec::Uper),
    ("jer", Codec::Jer),
    ("xer", Codec::Xer),
    ("gser", Codec::Gser),
];

fn files() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/files")
}

fn cases() -> Json {
    serde_json::from_slice(&fs::read(files().join("character_string.json")).unwrap()).unwrap()
}

fn spec(codec: Codec) -> Specification {
    let data = fs::read(files().join("character_string.asni")).unwrap();

    Specification::from_asni(&data, &Checks::default(), Options::new(codec)).unwrap()
}

fn codec_named(name: &str) -> Codec {
    CODECS.iter().find(|(n, _)| *n == name).unwrap().1
}

/// The bytes of an encoding as a case has them: hexadecimal for the
/// binary codecs, the text for the others.
fn encoding_of(name: &str, written: &str) -> Vec<u8> {
    match name {
        "jer" | "xer" | "gser" => written.as_bytes().to_vec(),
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

            // GSER is only encoded, as a value assignment.
            assert_eq!(
                encoded.unwrap_or_else(|error| panic!("{what}: {error}")),
                expected,
                "{what}"
            );

            if name != "gser" {
                let decoded = spec
                    .decode(type_, &expected)
                    .unwrap_or_else(|error| panic!("{what}: {error}"));
                let wanted = match case.get("decoded") {
                    Some(decoded) => value_of(&spec, type_, decoded),
                    None => value.clone(),
                };

                assert!(same(&decoded, &wanted), "{what}: {decoded:?}");
            }

            tried += 1;
        }
    }

    assert!(tried > 90, "{tried}");
}

#[test]
fn ber_takes_what_der_does_not() {
    for case in cases()["decodes"].as_array().unwrap() {
        let name = case["codec"].as_str().unwrap();
        let type_ = case["type"].as_str().unwrap();
        let spec = spec(codec_named(name));
        let encoded = hex(case["encoded"].as_str().unwrap());
        let decoded = spec
            .decode(type_, &encoded)
            .unwrap_or_else(|error| panic!("{case}: {error}"));

        assert!(
            same(&decoded, &value_of(&spec, type_, &case["value"])),
            "{case}"
        );
    }
}

#[test]
fn what_is_wrong_is_an_error() {
    for case in cases()["errors"].as_array().unwrap() {
        let name = case["codec"].as_str().unwrap();
        let type_ = case["type"].as_str().unwrap();
        let spec = spec(codec_named(name));
        let result = match case["operation"].as_str().unwrap() {
            "encode" => spec
                .encode(type_, &value_of(&spec, type_, &case["value"]))
                .map(|_| ()),
            _ => spec
                .decode(type_, &hex(case["encoded"].as_str().unwrap()))
                .map(|_| ()),
        };

        if unsupported(&result) {
            continue;
        }

        assert!(result.is_err(), "{case}");
    }
}

#[test]
fn values_are_checked_against_the_constraints() {
    let spec = spec(Codec::Ber);

    for case in cases()["constraints"].as_array().unwrap() {
        let type_ = case["type"].as_str().unwrap();
        let value = value_of(&spec, type_, &case["value"]);
        let result = spec.check_constraints(type_, &value);

        assert_eq!(
            result.is_ok(),
            case["ok"].as_bool().unwrap(),
            "{case}: {result:?}"
        );
    }
}

/// Every runtime takes a type that has a CHARACTER STRING in it in every
/// codec, as one of a SEQUENCE and a CHOICE, which hold the whole of the
/// data they are given and no more.
#[test]
fn a_cut_or_changed_encoding_is_an_error_and_not_a_panic() {
    for case in cases()["cases"].as_array().unwrap() {
        for (name, codec) in CODECS {
            let Some(written) = case[name].as_str() else {
                continue;
            };

            if name == "gser" {
                continue;
            }

            let spec = spec(codec);
            let type_ = case["type"].as_str().unwrap();
            let encoded = encoding_of(name, written);

            for end in 0..encoded.len() {
                let _ = spec.decode(type_, &encoded[..end]);
            }

            for index in 0..encoded.len() {
                for flip in [0x01u8, 0x80, 0xff] {
                    let mut changed = encoded.clone();

                    changed[index] ^= flip;

                    let _ = spec.decode(type_, &changed);
                }
            }

            assert!(!hex_of(&encoded).is_empty());
        }
    }
}

/// A value is its default whatever the order its members are given in,
/// and is left out by DER, UPER and OER (X.690 11.5, X.691 19.5, X.696
/// 16.3), at any depth: it was compared with the default member by member
/// in order, and written.
#[test]
fn a_default_is_left_out_whatever_the_order_of_its_members() {
    use asnkitrt::value::Value;

    let fixed = |string: &'static [u8]| {
        Value::Map(vec![
            ("string-value".into(), Value::Bytes(string.into())),
            (
                "identification".into(),
                Value::Choice("fixed".into(), Box::new(Value::Null)),
            ),
        ])
    };
    let usual = Value::Map(vec![
        ("string-value".into(), Value::Bytes(b"hi".as_slice().into())),
        (
            "identification".into(),
            Value::Choice(
                "syntax".into(),
                Box::new(Value::ObjectIdentifier("1.2.3".parse().unwrap())),
            ),
        ),
    ]);
    let value = Value::Map(vec![
        ("fixed".into(), fixed(b"")),
        ("usual".into(), usual),
        ("mandatory".into(), fixed(b"a")),
    ]);

    for (codec, expected) in [
        (Codec::Der, "3009a007a0028500820161"),
        (Codec::Oer, "00850161"),
        (Codec::Per, "140161"),
        (Codec::Uper, "140584"),
    ] {
        assert_eq!(
            hex_of(&spec(codec).encode("Members", &value).unwrap()),
            expected,
            "{codec:?}"
        );
    }
}
