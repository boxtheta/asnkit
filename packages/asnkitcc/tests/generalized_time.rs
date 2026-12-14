// Copyright (c) 2025 BoxTheta
// SPDX-License-Identifier: Apache-2.0

//! A GeneralizedTime read from the form DER, PER and UPER have is in UTC,
//! and stays so when it is written in another codec.

use asnkitrt::{
    container::Checks,
    runtime::{Options, Specification},
    types::Codec,
    value::{Date, DateTime, Time, Value},
};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

fn run(folder: &Path, args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_asnkitcc"))
        .current_dir(folder)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

fn stdout(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn the_z_of_a_restricted_generalized_time_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    fs::write(
        folder.join("t.asn"),
        "T DEFINITIONS ::= BEGIN G ::= GeneralizedTime END",
    )
    .unwrap();
    stdout(run(folder, &["compile", "-o", "t.asni", "t.asn"], b""));
    let asni = fs::read(folder.join("t.asni")).unwrap();

    // As it was, and not a local time.
    let value = Value::DateTime(DateTime {
        date: Date {
            year: 2026,
            month: 10,
            day: 26,
        },
        time: Time {
            hour: 15,
            minute: 49,
            second: 44,
            microsecond: 0,
            offset: Some(0),
        },
    });
    for codec in [Codec::Der, Codec::Per, Codec::Uper, Codec::Oer] {
        let spec =
            Specification::from_asni(&asni, &Checks::default(), Options::new(codec)).unwrap();
        let encoded = spec.encode("G", &value).unwrap();
        assert_eq!(spec.decode("G", &encoded).unwrap(), value, "{codec:?}");
    }

    let der = "180f32303236313032363135343934345a";
    for (to, expected) in [
        ("gser", "\"20261026154944Z\""),
        ("jer", "\"20261026154944Z\""),
        ("xer", "<G>20261026154944Z</G>"),
    ] {
        let output = stdout(run(
            folder,
            &[
                "convert",
                "-t",
                "G",
                "--from",
                "der",
                "--input-hex",
                "--to",
                to,
                "t.asni",
            ],
            der.as_bytes(),
        ));
        assert!(output.contains(expected), "{to}: {output}");
    }
}

#[test]
fn the_seconds_of_a_time_are_written_in_the_text_codecs() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    fs::write(
        folder.join("m.asn"),
        "M DEFINITIONS IMPLICIT TAGS ::= BEGIN \
         V ::= CHOICE { t [2] GeneralizedTime, u [3] UTCTime, ... } END",
    )
    .unwrap();

    // The seconds are written when they are 00 too.
    for (input, xer, gser) in [
        (
            "{\"t\":\"20261213035100Z\"}",
            "<V><t>20261213035100Z</t></V>",
            "t : \"20261213035100Z\"",
        ),
        (
            "{\"u\":\"261213035100Z\"}",
            "<V><u>261213035100Z</u></V>",
            "u : \"261213035100Z\"",
        ),
    ] {
        let convert = |to: &str, input: &str| {
            stdout(run(
                folder,
                &["convert", "-t", "V", "--from", "jer", "--to", to, "m.asn"],
                input.as_bytes(),
            ))
        };

        assert_eq!(convert("jer", input).trim(), input);
        assert!(convert("xer", input).contains(xer), "{input}");
        assert!(convert("gser", input).contains(gser), "{input}");
    }

    // The short form is still read, to the same time.
    let decode = |input: &str| {
        stdout(run(
            folder,
            &[
                "convert",
                "-t",
                "V",
                "--from",
                "jer",
                "--to",
                "der",
                "--output-hex",
                "m.asn",
            ],
            input.as_bytes(),
        ))
    };

    assert_eq!(
        decode("{\"t\":\"202612130351Z\"}").trim(),
        "820f32303236313231333033353130305a"
    );
    assert_eq!(
        decode("{\"t\":\"20261213035100Z\"}").trim(),
        "820f32303236313231333033353130305a"
    );
}
