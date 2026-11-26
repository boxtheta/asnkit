// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The limits of the compiler in reading information objects, which a
//! specification made to be slow meets: each is told, as a warning of
//! the kind `LimitReached` that names the limit, what meets it and what
//! is therefore not checked, and what meets it is not resolved in the
//! view. Nothing is cut short in silence.

use asnkit_compiler::information::InformationObjects;
use asnkit_compiler::{
    CompileOptions, Input, Warning, compile, compile_to_asni_with_warnings, information_objects,
};

fn module(body: &str) -> Input {
    Input::String(format!(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{body}\nEND\n"
    ))
}

/// The warnings and the view of `input`, on a stack large enough for a
/// build with no optimization.
fn compiled(input: Input) -> (Vec<Warning>, InformationObjects) {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let warnings = compile_to_asni_with_warnings(&input, &CompileOptions::default())
                .unwrap()
                .warnings;

            (warnings, information_objects(&input).unwrap())
        })
        .unwrap()
        .join()
        .unwrap()
}

/// The messages of the warnings of kind `LimitReached`, without their
/// places.
fn limits(warnings: &[Warning]) -> Vec<String> {
    warnings
        .iter()
        .filter(|warning| warning.kind == "LimitReached")
        .map(|warning| {
            warning
                .message
                .split(", at line")
                .next()
                .unwrap()
                .to_string()
        })
        .collect()
}

/// Objects with the same UNIQUE value, compared in pairs for more steps
/// than the compiler takes: each pair follows a chain of 2000 type
/// references on each side. The set is not checked, which is told, and
/// is not resolved; a real duplicate after it is not found, and that is
/// told too, where nothing was.
#[test]
fn the_steps_of_comparing_objects_are_told_when_spent() {
    let chain: String = (0..2000)
        .map(|at| format!("R{at} ::= R{}\n", at + 1))
        .collect();
    let objects = 100;
    let body: String = (0..objects)
        .map(|at| format!("T{at} ::= R0\no{at} C ::= {{ &id 1, &T T{at} }}\n"))
        .collect();
    let all: Vec<String> = (0..objects).map(|at| format!("o{at}")).collect();
    let input = module(&format!(
        "C ::= CLASS {{ &id INTEGER UNIQUE, &T }}\n{chain}R2000 ::= INTEGER\n{body}\
         Big C ::= {{ {} }}\n\
         d1 C ::= {{ &id 7, &T INTEGER }}\nd2 C ::= {{ &id 7, &T BOOLEAN }}\nDup C ::= {{ d1 | d2 }}",
        all.join(" | ")
    ));
    let (warnings, view) = compiled(input);

    assert_eq!(
        limits(&warnings),
        [
            "Object set 'Big' in module 'M' meets a limit of the compiler: objects with the same \
             value of a UNIQUE field are compared for 16777216 steps at most, in all; the values \
             of its UNIQUE fields are not all checked",
            "Object set 'Dup' in module 'M' meets a limit of the compiler: objects with the same \
             value of a UNIQUE field are compared for 16777216 steps at most, in all; the values \
             of its UNIQUE fields are not all checked",
        ]
    );

    for name in ["Big", "Dup"] {
        let set = view.object_set("M", name).unwrap();

        assert!(!set.is_resolved(), "{name}");
        assert!(
            set.unresolved[0].reason.contains("16777216 steps"),
            "{name}"
        );
    }

    assert_eq!(view.comparison_steps(), 1 << 24);
}

/// Two types compared deeper than the compiler follows: INTEGER and
/// BOOLEAN, 70 levels down. They are not told apart, which is told, and
/// the set is not resolved, where that the comparison was cut short was
/// told nowhere.
#[test]
fn types_compared_too_deep_are_told() {
    let nest = |name: &str, last: &str| -> String {
        (0..70)
            .map(|at| format!("{name}{at} ::= SEQUENCE {{ a {name}{} }}\n", at + 1))
            .collect::<String>()
            + &format!("{name}70 ::= {last}\n")
    };
    let input = module(&format!(
        "C ::= CLASS {{ &id INTEGER UNIQUE, &T }}\n{}{}\
         x C ::= {{ &id 1, &T A0 }}\ny C ::= {{ &id 1, &T B0 }}\nS C ::= {{ x | y }}",
        nest("A", "INTEGER"),
        nest("B", "BOOLEAN")
    ));
    let (warnings, view) = compiled(input);

    assert_eq!(
        limits(&warnings),
        [
            "Object set 'S' in module 'M' meets a limit of the compiler: objects in objects, and \
             types that are compared, are followed 64 levels deep at most; objects of it with \
             the same value of field '&id' are not told apart, as what is in them is deeper"
        ]
    );
    assert!(!view.object_set("M", "S").unwrap().is_resolved());
    assert_eq!(view.object_set("M", "S").unwrap().objects.len(), 2);
}

/// Objects in objects deeper than the compiler follows, named one in the
/// next: those of the last are not followed, which is told, and a set
/// with a real duplicate down there is not checked for it.
#[test]
fn objects_in_objects_too_deep_are_told() {
    let chain = |name: &str, first: usize| -> String {
        let mut text = format!("{name}0 C ::= {{ &id {first} }}\n");

        for at in 1..=63 {
            text.push_str(&format!(
                "{name}{at} C ::= {{ &id {at}, &o {name}{} }}\n",
                at - 1
            ));
        }

        text
    };
    let input = module(&format!(
        "C ::= CLASS {{ &id INTEGER, &o C OPTIONAL }}\nU ::= CLASS {{ &id INTEGER UNIQUE, &o C }}\n\
         {}{}u1 U ::= {{ &id 1, &o o63 }}\nu2 U ::= {{ &id 1, &o p63 }}\nSet U ::= {{ u1 | u2 }}",
        chain("o", 0),
        chain("p", 99)
    ));
    let (warnings, view) = compiled(input);

    assert_eq!(
        limits(&warnings),
        ["u1", "u2"].map(|name| format!(
            "Object '{name}' in module 'M' meets a limit of the compiler: objects in objects, \
             and types that are compared, are followed 64 levels deep at most; it has objects in \
             it more than 64 levels deep, which are not followed and not checked"
        ))
    );
    assert!(!view.object("M", "u1").unwrap().is_resolved());
    assert!(view.object("M", "o63").unwrap().is_resolved());
    assert!(!view.object_set("M", "Set").unwrap().is_resolved());
}

/// What is nested deeper than the parser reads, in an object, is not
/// read, which is told, where the setting was skipped as one the
/// compiler does not read.
#[test]
fn what_is_nested_too_deep_to_read_is_told() {
    let deep = "SEQUENCE { a ".repeat(70) + "INTEGER" + &" }".repeat(70);
    let input = module(&format!(
        "OP ::= CLASS {{ &code INTEGER, &Arg OPTIONAL }} WITH SYNTAX {{ CODE &code [ARG &Arg] }}\n\
         o6 OP ::= {{ CODE 6 ARG {deep} }}\no7 OP ::= {{ &code 7, &Arg {deep} }}"
    ));
    let (warnings, view) = compiled(input);

    assert_eq!(
        limits(&warnings),
        ["o6", "o7"].map(|name| format!(
            "Object '{name}' in module 'M' meets a limit of the compiler: types, values and \
             objects are read nested 64 levels deep at most; it, or what is in it, is nested more \
             than 64 levels deep, and is not read or checked"
        ))
    );

    for name in ["o6", "o7"] {
        let object = view.object("M", name).unwrap();

        assert_eq!(object.unresolved.len(), 1, "{name}");
        assert_eq!(
            object.unresolved[0].reason,
            "it is nested too deep to be read"
        );
    }
}

/// A limit met many times is told for the first five, and how many more
/// there are.
#[test]
fn a_limit_met_many_times_is_told_five_times_and_counted() {
    let chain = |first: usize| -> String {
        let mut text = format!("o0x{first} C ::= {{ &id 0 }}\n");

        for at in 1..=64 {
            text.push_str(&format!(
                "o{at}x{first} C ::= {{ &id {at}, &o o{}x{first} }}\n",
                at - 1
            ));
        }

        text
    };
    let chains: String = (0..8).map(chain).collect();
    let input = module(&format!(
        "C ::= CLASS {{ &id INTEGER, &o C OPTIONAL }}\n{chains}"
    ));
    let (warnings, _) = compiled(input);
    let told = limits(&warnings);

    assert_eq!(told.len(), 6, "{told:?}");
    assert_eq!(
        told[5],
        "3 more objects and object sets meet a limit of the compiler, which are not told: \
         objects in objects, and types that are compared, are followed 64 levels deep at most."
    );
}

/// The type of a field behind many references, and a value behind many:
/// each is followed to its end, where past 32 the text was taken for a
/// value of the field, in silence, and the value was not resolved.
#[test]
fn references_are_followed_however_many_there_are() {
    let types: String = (1..=100)
        .map(|at| format!("T{at} ::= T{}\n", at - 1))
        .collect();
    let values: String = (1..=100)
        .map(|at| format!("v{at} INTEGER ::= v{}\n", at - 1))
        .collect();
    let input = module(&format!(
        "T0 ::= INTEGER (0..5)\n{types}v0 INTEGER ::= 3\n{values}\
         C ::= CLASS {{ &id T100 UNIQUE, &n INTEGER OPTIONAL }}\n\
         b C ::= {{ &id 1, &n v100 }}"
    ));
    let (warnings, view) = compiled(input.clone());

    assert!(warnings.is_empty(), "{warnings:?}");

    // A value that is not of the type at the end, and one defined by
    // itself, which is no value, are refused.
    for (more, expected) in [
        (
            "a C ::= { &id \"text\" }",
            "Setting '&id' of object 'a' in module 'M' is \"text\", which is not a value of \
             'T100' (INTEGER)",
        ),
        (
            "c C ::= { &id 2, &n w }\nw INTEGER ::= x\nx INTEGER ::= w",
            "Value 'w' in module 'M' is defined by itself, through 'x', and is not a value",
        ),
    ] {
        let Input::String(text) = &input else {
            unreachable!()
        };
        let input = Input::String(text.replace("\nEND\n", &format!("\n{more}\nEND\n")));
        let error = std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || compile(&input).unwrap_err().message)
            .unwrap()
            .join()
            .unwrap();

        assert_eq!(error.split(", at line").next().unwrap(), expected);
    }

    let b = view.object("M", "b").unwrap();

    assert!(b.is_resolved(), "{:?}", b.unresolved);
    assert_eq!(
        view.setting(b, "&n"),
        Some(&asnkit_compiler::information::Setting::Value(
            asnkit_compiler::information::SettingValue::Integer(3)
        ))
    );
}

/// A setting skipped, with more words of the syntax after its start than
/// the places tried as its end: the object is not read, which is told,
/// and not taken for one that does not follow its syntax. With fewer,
/// it is read.
#[test]
fn the_places_tried_as_the_end_of_a_setting_are_told_when_spent() {
    let object = |words: usize| {
        let input = module(&format!(
            "C ::= CLASS {{ &T, &id INTEGER }} WITH SYNTAX {{ TYPE &T OF &id }}\n\
             a C ::= {{ TYPE EMBEDDED PDV {}OF 2 }}",
            "OF ".repeat(words)
        ));

        compiled(input)
    };
    let (warnings, view) = object(10);
    let kinds: Vec<&str> = warnings.iter().map(|w| w.kind.as_str()).collect();

    // Read, but for the setting, which the compiler does not read.
    assert_eq!(kinds, ["NotRead"], "{warnings:?}");
    assert!(view.object("M", "a").unwrap().given("&id").is_some());

    let (warnings, view) = object(20);

    assert_eq!(
        limits(&warnings),
        [
            "Object 'a' in module 'M' meets a limit of the compiler: a setting in a form the \
             compiler does not read is tried to end at 16 places at most, in an object; it has a \
             setting in a form the compiler does not read, which may end at more places than 16, \
             and it is not read or checked"
        ]
    );
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(!view.object("M", "a").unwrap().is_resolved());
}
