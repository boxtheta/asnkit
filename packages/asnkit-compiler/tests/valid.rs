// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The modules of `tests/valid/`, of many forms of values of each type,
//! that a review of the compiler found valid. Each compiles, but those
//! that the 2021 text of X.680 makes invalid after all, which are an
//! error that says why, and those of forms the compiler does not read
//! yet, which are refused, each a fault of the compiler that is told
//! here, so that one that is mended is moved to those that compile.

use asnkit_compiler::{CompileOptions, Input, compile_to_asni_with_warnings};
use std::fs;
use std::path::Path;

/// Cases that X.680 (02/2021) makes invalid, with what their error says.
const INVALID: [(&str, &str); 5] = [
    // GeneralizedTime has no range (51.4.2, Table 11).
    (
        "gt-range",
        "has a range of values, which a constraint of GeneralizedTime can not have",
    ),
    // UTCTime has no SIZE (51.5.2, Table 11).
    (
        "times2",
        "has SIZE, which a constraint of UTCTime can not have",
    ),
    // `d T (SIZE (2))` given INTEGER for T is SIZE of an INTEGER (51.5.2).
    (
        "param-dummy-shadow",
        "has SIZE, which a constraint of INTEGER can not have",
    ),
    // `o I2 DEFAULT 9`, where I2 is INTEGER (0..7), has a default that
    // is not a value of its type (25.12).
    (
        "parameterized",
        "is 9, which the constraints of its type, 'I2' (INTEGER), do not permit",
    ),
    // A value of a CHOICE is `a : 5` (29.11), and `a 5` is of X.208.
    ("choice-old", "'c C ::= a >!<5': Expected :"),
];

/// Cases that are valid, of forms the compiler does not read yet, with
/// what their error says. Each is a fault of the compiler.
const NOT_READ_YET: [(&str, &str); 12] = [
    // The property settings of TIME (X.680 51.10).
    ("times", "'TT ::= TIME (SETTINGS >!<\"Basic=Date\")'"),
    // RELATIVE-OID (X.680 33).
    ("oid", "Type 'RELATIVE-OID' not found"),
    ("reloid-nest", "Type 'RELATIVE-OID' not found"),
    // A type of more than one tag, as `[0] [1] INTEGER` (X.680 31.1.5).
    ("tags-auto", "'X ::= [0] >!<[1] [2] INTEGER (0..5)'"),
    // A selection type, as `a < C` (X.680 30).
    ("selection-any", "'S ::= >!<a < C'"),
    // EMBEDDED PDV alone (X.680 36), which is read only with a
    // constraint.
    ("misc-types", "'CS ::= >!<CHARACTER STRING': Expected {"),
    ("misc2", "'T ::= >!<SEQUENCE { a ANY,"),
    // A type and a value of another module by its name, as `M2.Color`
    // and `M2.five` (X.680 14.6).
    ("import-values", "e M2>!<.Color DEFAULT M2.five"),
    (
        "ext-valref",
        "'T ::= SEQUENCE { >!<a INTEGER DEFAULT M2.five",
    ),
    // INSTANCE OF (X.681 Annex C).
    ("type-identifier", "'I ::= INSTANCE OF >!<TYPE-IDENTIFIER'"),
    // An empty value in braces in a constraint (X.680 22.9, 51.2).
    (
        "constraints-misc",
        "'S ::= BIT STRING { x(0) } ({ x } >!<| { })'",
    ),
    // A module a name is imported from that is not given: what is
    // imported is not known, which is no fault of the module itself.
    (
        "import-missing",
        "Module 'M1' cannot import type 'Color' from missing module 'Gone'",
    ),
];

/// The cases of the files of `tests/valid/`, by name, as modules.
fn cases() -> Vec<(String, String)> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/valid");
    let mut files: Vec<_> = fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "cases"))
        .collect();
    let mut cases = Vec::new();

    files.sort();

    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        let mut current: Option<(String, Vec<&str>)> = None;

        for line in text.lines().chain(["### "]) {
            if let Some(name) = line.strip_prefix("### ") {
                if let Some((name, lines)) = current.take() {
                    cases.push((name, lines.join("\n")));
                }

                current = Some((name.trim().to_string(), Vec::new()));
            } else if let Some((_, lines)) = current.as_mut() {
                lines.push(line);
            }
        }
    }

    cases
        .into_iter()
        .map(|(name, body)| {
            let module = match body.contains("DEFINITIONS") {
                true => body,
                false => {
                    let tags = match name.as_str() {
                        name if name.ends_with("-auto") => "AUTOMATIC TAGS",
                        name if name.ends_with("-impl") => "IMPLICIT TAGS",
                        _ => "",
                    };

                    format!("M DEFINITIONS {tags} ::= BEGIN\n{body}\nEND\n")
                }
            };

            (name, module)
        })
        .collect()
}

#[test]
fn the_valid_modules_compile() {
    let cases = cases();
    let refused: Vec<(&str, &str)> = INVALID.iter().chain(&NOT_READ_YET).copied().collect();

    assert_eq!(cases.len(), 85);

    for (name, _) in &refused {
        assert!(cases.iter().any(|(case, _)| case == name), "{name}");
    }

    for (name, module) in &cases {
        let compiled = compile_to_asni_with_warnings(
            &Input::String(module.clone()),
            &CompileOptions::default(),
        );

        match refused.iter().find(|(case, _)| case == name) {
            Some((_, expected)) => {
                let error = compiled.expect_err(name);

                assert!(
                    error.message.contains(expected),
                    "{name}: {}",
                    error.message
                );
            }
            None => {
                let compiled = compiled.unwrap_or_else(|error| panic!("{name}: {}", error.message));

                // The runtime for Rust loads what is compiled: it has no
                // node that only a syntax tree may hold.
                if let Err(error) = asnkitrt::runtime::Specification::from_asni(
                    &compiled.asni,
                    &asnkitrt::container::Checks::default(),
                    asnkitrt::runtime::Options::new(asnkitrt::types::Codec::Der),
                ) {
                    panic!("{name}: {error}");
                }
            }
        }
    }
}
