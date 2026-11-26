// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! A constraint that the compiler takes and that no runtime enforces is
//! told as a warning, and never left in silence.

use asnkit_compiler::{
    CompileOptions, Input, LIMIT_REACHED, Warning, compile_to_asni_with_warnings,
};

/// A module of `body`, one assignment on each line from the second.
fn module(body: &str) -> Input {
    Input::String(format!(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{body}\nEND\n"
    ))
}

fn warnings_of(body: &str) -> Vec<Warning> {
    compile_to_asni_with_warnings(&module(body), &CompileOptions::default())
        .unwrap_or_else(|error| panic!("{body}: {error}"))
        .warnings
}

/// The SIZE of a CHARACTER STRING counts the characters of its character
/// abstract syntax (X.680 51.5.4), which asnkit does not know: a limit
/// of asnkit, told as such, which `--quiet` does not hide.
#[test]
fn the_size_of_a_character_string_is_told_as_not_enforced() {
    for (body, path) in [
        ("T ::= CHARACTER STRING (SIZE (1..10))", "T"),
        ("T ::= SEQUENCE { s CHARACTER STRING (SIZE (4)) }", "T.s"),
        (
            "C ::= CHARACTER STRING\nT ::= C (SIZE (1..10) ^ SIZE (2..3))",
            "T",
        ),
    ] {
        let warnings = warnings_of(body);

        assert_eq!(warnings.len(), 1, "{body}: {warnings:?}");
        assert_eq!(warnings[0].kind, LIMIT_REACHED, "{body}");
        assert!(
            warnings[0].message.starts_with(&format!(
                "The constraint of '{path}' in module 'M' is not enforced: the SIZE of a \
                 CHARACTER STRING counts the characters of its character abstract syntax (X.680 \
                 51.5.4), which asnkit does not know; no runtime checks it, at line"
            )),
            "{body}: {}",
            warnings[0].message
        );
    }

    // That of its string-value is a SIZE of an OCTET STRING, in octets.
    assert!(
        warnings_of("T ::= CHARACTER STRING (WITH COMPONENTS { ..., string-value (SIZE (1..3)) })")
            .is_empty()
    );
}
