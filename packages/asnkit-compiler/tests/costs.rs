// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! What the view of the information objects costs, in memory and in
//! time, on inputs made to cost much: each is bounded by the size of the
//! input, or by the work it tells it does, and not by the product of two
//! sizes.

use asnkit_compiler::information::{InformationObjects, Setting, SettingValue};
use asnkit_compiler::{CompileOptions, Input, compile_to_asni_with_warnings, information_objects};
use std::time::Instant;

/// A class of `fields` value fields with a DEFAULT, a UNIQUE `&id` and
/// a type field, and `objects` objects that give only `&id` and `&T`:
/// with the same `&id` and types the compiler can not tell apart if
/// `same`, so that each pair is compared, or each its own `&id`.
fn defaults(objects: usize, fields: usize, same: bool) -> Input {
    let mut text = String::from(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nC ::= CLASS { &id INTEGER UNIQUE, &T",
    );

    for at in 0..fields {
        text.push_str(&format!(", &f{at} INTEGER DEFAULT 1"));
    }

    text.push_str(" }\n");

    for at in 0..objects {
        let id = if same { 1 } else { at };

        text.push_str(&format!(
            "o{at} C ::= {{ &id {id}, &T INTEGER (0..{at}) }}\n"
        ));
    }

    let all: Vec<String> = (0..objects).map(|at| format!("o{at}")).collect();

    text.push_str(&format!("S C ::= {{ {} }}\nEND\n", all.join(" | ")));

    Input::String(text)
}

fn view(input: &Input) -> InformationObjects {
    information_objects(input).unwrap()
}

/// The settings the view holds in all: those of the objects, and the
/// defaults of the classes.
fn settings_held(view: &InformationObjects) -> usize {
    let given: usize = view
        .objects
        .iter()
        .map(|object| object.settings.len())
        .sum();
    let defaults = view
        .classes
        .iter()
        .flat_map(|class| &class.fields)
        .filter(|field| field.default.is_some())
        .count();

    given + defaults
}

/// The default of a field is held once, by its class, and each object
/// says which it takes by giving none: 300 objects of a class of 300
/// defaults hold 600 settings and 300 defaults, where each object held
/// a copy of each default, 90 000 settings, and 2000 objects of 2000
/// took all the memory.
#[test]
fn a_default_is_held_once_by_its_class() {
    let (objects, fields) = (300, 300);
    let view = view(&defaults(objects, fields, false));

    assert_eq!(settings_held(&view), 2 * objects + fields);

    let o7 = view.object("M", "o7").unwrap();

    assert!(o7.is_resolved(), "{:?}", o7.unresolved);
    assert_eq!(o7.settings.len(), 2);
    assert!(view.takes_default(o7, "&f5"));
    assert!(!view.takes_default(o7, "&id"));
    assert_eq!(
        view.setting(o7, "&f5"),
        Some(&Setting::Value(SettingValue::Integer(1)))
    );
    assert_eq!(o7.given("&f5"), None);
    assert_eq!(view.settings(o7).count(), fields + 2);
    assert_eq!(
        view.settings(o7)
            .filter(|setting| setting.from_default)
            .count(),
        fields
    );
}

/// An object of 20 000 settings: each looked up among the fields of its
/// class by name, and compared with those before it to tell one given
/// twice, which took time that grew with the square of their number.
#[test]
fn an_object_of_many_settings_is_read_in_time_that_grows_with_them() {
    let time = |fields: usize| {
        let names: Vec<String> = (0..fields)
            .map(|at| format!("&f{at} INTEGER OPTIONAL"))
            .collect();
        let settings: Vec<String> = (0..fields).map(|at| format!("&f{at} {at}")).collect();
        let input = Input::String(format!(
            "M DEFINITIONS ::= BEGIN\nC ::= CLASS {{ {} }}\no C ::= {{ {} }}\nEND\n",
            names.join(", "),
            settings.join(", ")
        ));

        // The fastest of three runs, so that other work on the machine
        // does not count.
        (0..3)
            .map(|_| {
                let started = Instant::now();
                let compiled = compile_to_asni_with_warnings(&input, &CompileOptions::default());

                assert!(compiled.unwrap().warnings.is_empty());

                started.elapsed()
            })
            .min()
            .unwrap()
    };
    let (small, large) = (time(5000), time(20_000));

    // Four times the settings in four times the time, or a little more,
    // and not sixteen.
    assert!(
        large < small * 9,
        "{small:?} for 5000 settings, {large:?} for 20 000"
    );
}

/// Fields of a type behind a long way of references, with an object that
/// gives each: the way was followed for each value read, and compared
/// with the types passed at each step, which took time that grew with
/// the number of fields and the square of the length of the way, 34
/// seconds for 200 fields behind 8000 references. Each type on the way
/// is followed once.
#[test]
fn the_type_of_many_fields_behind_many_references_is_followed_once() {
    let time = |fields: usize, references: usize| {
        let mut text = String::from("M DEFINITIONS ::= BEGIN\nT0 ::= INTEGER\n");

        for at in 1..=references {
            text.push_str(&format!("T{at} ::= T{}\n", at - 1));
        }

        let names: Vec<String> = (0..fields)
            .map(|at| format!("&f{at} T{references}"))
            .collect();
        let settings: Vec<String> = (0..fields).map(|at| format!("&f{at} {at}")).collect();
        let input = Input::String(format!(
            "{text}C ::= CLASS {{ {} }}\no C ::= {{ {} }}\nEND\n",
            names.join(", "),
            settings.join(", ")
        ));

        // The fastest of three runs, so that other work on the machine
        // does not count.
        (0..3)
            .map(|_| {
                let started = Instant::now();
                let compiled = compile_to_asni_with_warnings(&input, &CompileOptions::default());

                assert!(compiled.unwrap().warnings.is_empty());

                started.elapsed()
            })
            .min()
            .unwrap()
    };
    let (few, many) = (time(50, 1000), time(800, 1000));

    // Sixteen times the fields in about the same time, and not sixteen
    // times as much.
    assert!(
        many < few * 4,
        "{few:?} for 50 fields, {many:?} for 800, behind 1000 references"
    );
}

/// Numbers by reference through a long way of values that each name the
/// next, in named numbers, items of enumerations, bounds, sizes, tags and
/// defaults: the way was followed again for each of them, which took time
/// that grew with their number and the length of the way, 53 seconds for
/// 800 types behind 8000 values, and a bound or a tag was refused where
/// the way was longer than 64 or more than one value. Each value on the
/// way is followed once.
#[test]
fn numbers_by_reference_through_many_values_are_each_followed_once() {
    let time = |uses: usize, values: usize| {
        let mut text = String::from("M DEFINITIONS ::= BEGIN\n");

        for at in 0..values {
            text.push_str(&format!("v{at} INTEGER ::= v{}\n", at + 1));
        }

        text.push_str(&format!("v{values} INTEGER ::= 3\n"));

        for at in 0..uses {
            let v = at * values / uses;

            text.push_str(&format!(
                "N{at} ::= INTEGER {{ a(v{v}), b(9) }}\nE{at} ::= ENUMERATED {{ a(v{v}), b(9) }}\n\
                 S{at} ::= SEQUENCE {{ a INTEGER DEFAULT v{v}, t [v{v}] INTEGER, \
                 c INTEGER (0..v{v}), d IA5String (SIZE (v{v})) }}\n"
            ));
        }

        let input = Input::String(format!("{text}END\n"));

        // The fastest of three runs, so that other work on the machine
        // does not count.
        (0..3)
            .map(|_| {
                let started = Instant::now();
                let compiled = compile_to_asni_with_warnings(&input, &CompileOptions::default());

                assert!(compiled.unwrap().warnings.is_empty());

                started.elapsed()
            })
            .min()
            .unwrap()
    };
    let (few, many) = (time(25, 2000), time(400, 2000));

    // Sixteen times the uses in a little more time, and not sixteen times
    // as much.
    assert!(
        many < few * 6,
        "{few:?} for 25 uses, {many:?} for 400, behind 2000 values"
    );
}
