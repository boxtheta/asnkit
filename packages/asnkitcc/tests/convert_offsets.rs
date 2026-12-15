// Copyright (c) 2025 BoxTheta
// SPDX-License-Identifier: Apache-2.0

//! An error of `convert` tells where it is in the data in the unit of the
//! codec: bits for PER and UPER, which are of bits, and bytes for the
//! others.

use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

const SPECIFICATION: &str = "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN \
    Question ::= SEQUENCE { id INTEGER, question UTF8String } END";

/// What `convert` says of `input` of the codec `from`.
fn error_of(folder: &Path, from: &str, input: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_asnkitcc"))
        .current_dir(folder)
        .args(["convert", "-t", "Question", "--from", from, "--to", "jer"])
        .args(if from == "jer" {
            &[][..]
        } else {
            &["--input-hex"][..]
        })
        .arg("q.asni")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success(), "{from} {input}");
    String::from_utf8(output.stderr).unwrap().trim().to_string()
}

fn compiled() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("q.asn"), SPECIFICATION).unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_asnkitcc"))
        .current_dir(folder.path())
        .args(["compile", "-o", "q.asni", "q.asn"])
        .status()
        .unwrap();
    assert!(status.success());
    folder
}

#[test]
fn an_offset_is_in_bits_for_per_and_uper_and_in_bytes_else() {
    let folder = compiled();
    let folder = folder.path();

    // The data of OER, PER and UPER ends in the octets of the question,
    // after id, 01 01, and its length, 09: at byte 3, bit 24. BER and DER
    // find that the SEQUENCE is longer than the data first, at its length.
    for (from, input, expected) in [
        (
            "ber",
            "300e0201010c0949",
            "Question: Expected more contents bytes than there are. (at byte 2)",
        ),
        (
            "der",
            "300e0201010c0949",
            "Question: Expected more contents bytes than there are. (at byte 2)",
        ),
        (
            "oer",
            "0101094973",
            "Question.question: out of data (at byte 3)",
        ),
        (
            "per",
            "0101094973",
            "Question.question: out of data (at bit 24)",
        ),
        (
            "uper",
            "0101094973",
            "Question.question: out of data (at bit 24)",
        ),
        (
            "jer",
            "{\"id\":1,\"question\":5}",
            "Question.question: Expected a JSON string. (at byte 19)",
        ),
    ] {
        assert_eq!(
            error_of(folder, from, input),
            format!("error: decoding: {expected}"),
            "{from}"
        );
    }
}
