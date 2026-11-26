// Copyright (c) 2025 BoxTheta
// SPDX-License-Identifier: Apache-2.0

//! `asnkitcc` tells what is likely to cause trouble in a specification
//! on standard error, and still writes what it makes, but refuses a type
//! defined by itself alone.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run(folder: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_asnkitcc"))
        .current_dir(folder)
        .args(args)
        .env("PATH", "")
        .output()
        .unwrap()
}

#[test]
fn a_warning_is_told_and_the_file_written() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    fs::write(
        folder.join("list.asn"),
        "Foo DEFINITIONS ::= BEGIN\nList ::= SEQUENCE { tail List OPTIONAL }\nEND\n",
    )
    .unwrap();

    let output = run(folder, &["compile", "list.asn"]);

    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "warning: Type 'List' in module 'Foo' refers to itself, in 'list.asn' at line 2, \
         column 1: its values nest as deep as the data has them, and asnkit decodes no more \
         than 128 levels of nesting.\n"
    );
    assert!(folder.join("list.asni").exists());
}

#[test]
fn a_type_defined_by_itself_is_an_error() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    fs::write(
        folder.join("alias.asn"),
        "Foo DEFINITIONS ::= BEGIN\nA ::= B\nB ::= [0] A\nEND\n",
    )
    .unwrap();

    let output = run(folder, &["compile", "alias.asn"]);

    assert!(!output.status.success());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "error: Type 'A' in module 'Foo' is defined by itself, through 'B', in 'alias.asn' at \
         line 2, column 1.\n"
    );
    assert!(!folder.join("alias.asni").exists());
}

/// The commands that compile ASN.1 files print the warnings of the
/// compiler, where `convert`, and `schema` without `--any-defined-by`,
/// left them out. `--quiet` leaves out the warnings of what is valid
/// ASN.1 that the compiler does not read, and prints the others, and
/// errors.
#[test]
fn quiet_leaves_out_what_is_not_read_and_tells_the_rest() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    fs::write(
        folder.join("objects.asn"),
        "Foo DEFINITIONS ::= BEGIN\n\
         C ::= CLASS { &id INTEGER UNIQUE }\n\
         a C ::= { &id 1 }\nS C ::= { a EXCEPT a }\n\
         w C ::= { &id 2, &id 3 }\n\
         T ::= INTEGER\n\
         END\n",
    )
    .unwrap();

    let not_read = "warning: Object set 'S' in module 'Foo' is not read: it has EXCEPT, ALL \
                    EXCEPT, ^, INTERSECTION, objects of objects or a set given actual parameters, \
                    which are not supported; those members are not followed, and its UNIQUE \
                    fields are checked among its other objects only, in 'objects.asn' at line 4, \
                    column 1.\n";
    let wrong = "warning: Object 'w' in module 'Foo' gives field '&id' twice, in 'objects.asn' \
                 at line 5, column 1.\n";

    fs::write(folder.join("none.toml"), "").unwrap();
    fs::write(folder.join("five.json"), "5").unwrap();

    for command in [
        vec!["compile", "objects.asn"],
        vec![
            "schema",
            "--any-defined-by",
            "none.toml",
            "-o",
            "objects.schema.json",
            "objects.asn",
        ],
        vec!["schema", "-o", "plain.schema.json", "objects.asn"],
        vec![
            "convert",
            "-t",
            "Foo.T",
            "-i",
            "five.json",
            "-o",
            "five.der",
            "objects.asn",
        ],
    ] {
        let output = run(folder, &command);

        assert!(output.status.success(), "{command:?}");
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            format!("{wrong}{not_read}"),
            "{command:?}"
        );

        let mut quiet = command.clone();

        quiet.insert(1, "--quiet");

        let output = run(folder, &quiet);

        assert!(output.status.success(), "{quiet:?}");
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            wrong,
            "{quiet:?}"
        );
    }

    // Errors are still told.
    fs::write(
        folder.join("alias.asn"),
        "Foo DEFINITIONS ::= BEGIN\nA ::= B\nB ::= [0] A\nEND\n",
    )
    .unwrap();

    let output = run(folder, &["compile", "--quiet", "alias.asn"]);

    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .starts_with("error: ")
    );

    assert_eq!(fs::read(folder.join("five.der")).unwrap(), [2, 1, 5]);

    // parse compiles nothing, prints no warnings, and does not take it.
    let output = run(folder, &["parse", "--quiet", "objects.asn"]);

    assert!(!output.status.success());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "error: --quiet is for compile, generate, schema and convert.\n"
    );
}
