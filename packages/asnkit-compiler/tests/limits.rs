// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The limits of the compiler in reading information objects, which a
//! specification made to be slow meets: each is told, as a warning of
//! the kind `LimitReached` that names the limit, what meets it and what
//! is therefore not checked, and what meets it is not resolved in the
//! view. Nothing is cut short in silence.

use asnkit_compiler::information::{InformationObjects, UnresolvedKind};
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
        .stack_size(2 << 20)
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
        assert_eq!(set.unresolved[0].kind, UnresolvedKind::LimitReached);
    }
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

/// The kind of each warning can be matched, as a `WarningKind`, and the
/// texts of what is not read and of a limit met are exported.
#[test]
fn the_kind_of_a_warning_is_matched_without_its_text() {
    use asnkit_compiler::{LIMIT_REACHED, NOT_READ, WarningKind};

    let warnings = on_small_stack(
        "IMPORTS v FROM Elsewhere;\nS ::= SEQUENCE { a INTEGER DEFAULT v, s S OPTIONAL }\n\
         C ::= CLASS { &id INTEGER UNIQUE }\nSet C ::= { { &id 1 } | { &id 2 } | nothing }"
            .to_string(),
    )
    .unwrap();
    let kinds: Vec<WarningKind> = warnings
        .iter()
        .map(|warning| warning.kind_of().unwrap())
        .collect();

    assert_eq!(
        kinds,
        [
            WarningKind::RecursiveType,
            WarningKind::NotRead,
            // That the default is compiled as one of a value the runtimes do not know.
            WarningKind::NotRead,
            WarningKind::UnknownObject
        ],
        "{warnings:?}"
    );
    assert_eq!(warnings[1].kind, NOT_READ);
    assert_eq!(WarningKind::LimitReached.as_str(), LIMIT_REACHED);
    assert_eq!(
        Warning {
            kind: "Other".to_string(),
            message: String::new()
        }
        .kind_of(),
        None
    );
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
            .stack_size(2 << 20)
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

/// `compile()` of `body` on a thread of 2 MiB of stack, which is what a
/// caller of the library may give it.
fn on_small_stack(body: String) -> Result<Vec<Warning>, String> {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            compile_to_asni_with_warnings(&module(&body), &CompileOptions::default())
                .map(|compiled| compiled.warnings)
                .map_err(|error| error.message)
        })
        .unwrap()
        .join()
        .unwrap()
}

/// A value in itself, directly or through others, in braces or by
/// reference, through a type or a named number, is an error that says so:
/// each overflowed the stack in a tenth of a second.
#[test]
fn a_value_in_itself_is_an_error_and_no_crash() {
    for (body, expected) in [
        (
            "c INTEGER { k(c) } ::= k",
            "Value 'c' in module 'M' is defined by itself, through 'k', and is not a value",
        ),
        (
            "S ::= SEQUENCE OF S\na S ::= { a }",
            "Value 'a' in module 'M' is { a }, which has 'a', which is defined by itself, and is \
             not a value",
        ),
        (
            "S ::= SEQUENCE { x S OPTIONAL, y S DEFAULT a }\na S ::= { x b }\nb S ::= { x a }",
            "The default of 'S.y' in module 'M' is 'a' ({ x b }), which has 'b' for 'x', which is \
             defined by itself, and is not a value",
        ),
    ] {
        let error = on_small_stack(body.to_string()).unwrap_err();

        assert!(error.starts_with(expected), "{body}: {error}");
    }

    // A named number defined by a value of its own type, which names it.
    let error = on_small_stack("T ::= INTEGER { k(t) }\nt T ::= k".to_string()).unwrap_err();

    assert!(error.contains("'t'"), "{error}");

    // A way of 30 000 values that each name the next, the last the first.
    let body: String = (0..30_000)
        .map(|at| format!("v{at} INTEGER ::= v{}\n", (at + 1) % 30_000))
        .collect();

    assert_eq!(
        on_small_stack(body)
            .unwrap_err()
            .split(", at line")
            .next()
            .unwrap(),
        "Value 'v0' in module 'M' is defined by itself, through 'v1', 'v2', 'v3', 'v4', 'v5' and \
         29994 more, and is not a value"
    );
}

/// Long ways of values and types are followed without going deeper, on
/// a small stack: values that each name the next, in their value or in
/// a constraint of their type, and types that each name the next. Each
/// overflowed the stack, or took minutes.
#[test]
fn long_ways_of_values_are_followed_on_a_small_stack() {
    let count = 50_000;
    let ways = [
        |at: usize| format!("v{at} INTEGER (0..v{}) ::= 0\n", at + 1),
        |at: usize| format!("v{at} INTEGER ::= v{}\n", at + 1),
        |at: usize| format!("v{at} INTEGER {{ k(v{}) }} ::= 0\n", at + 1),
    ];

    for way in ways {
        let mut body: String = (0..count).map(way).collect();

        body.push_str(&format!(
            "v{count} INTEGER ::= 1\nS ::= SEQUENCE {{ a INTEGER DEFAULT v0 }}"
        ));

        assert_eq!(on_small_stack(body), Ok(Vec::new()));
    }
}

/// A value nested in braces deeper than the parser reads is an error
/// that names the limit, as a type or a constraint is: one of 600 levels
/// compiled, and one of 20 000 overflowed the stack. In a value
/// assignment, a default and a setting alike.
#[test]
fn a_value_nested_too_deep_is_an_error_that_names_the_limit() {
    let types = "T ::= SEQUENCE { a T OPTIONAL }\nL ::= SEQUENCE OF L\n\
                 C ::= CLASS { &v L }\n";

    for depth in [65, 600, 20_000] {
        let sequence = "{ a ".repeat(depth) + "{ }" + &" }".repeat(depth);
        let list = "{ ".repeat(depth) + &" }".repeat(depth);

        for value in [
            format!("x T ::= {sequence}"),
            format!("S ::= SEQUENCE {{ m L DEFAULT {list} }}"),
        ] {
            let error = on_small_stack(format!("{types}{value}")).unwrap_err();

            assert!(
                error.starts_with(
                    "Types, constraints and values are nested more than 64 levels deep"
                ),
                "{depth}: {error}"
            );
        }

        // An object with such a setting is not read, as one with objects
        // nested too deep in it is not, which is told.
        let warnings = on_small_stack(format!("{types}o C ::= {{ &v {list} }}")).unwrap();

        assert!(
            warnings.iter().any(|warning| warning.kind == "LimitReached"
                && warning
                    .message
                    .contains("read nested 64 levels deep at most")),
            "{depth}: {warnings:?}"
        );
    }

    // Within the limit, it is read.
    let sequence = "{ a ".repeat(50) + "{ }" + &" }".repeat(50);

    assert!(on_small_stack(format!("{types}x T ::= {sequence}")).is_ok());
}

/// What is wide is not deep: many fields, settings, members, values of
/// members, alternatives, elements, values of a CHOICE after their `:`,
/// `|`, `^`, named numbers, items, constraints one after the other and
/// parameters are each one level, however many there are, and compile
/// with no warning. Sixty-five values of a CHOICE in an object of a
/// defined syntax, which has no commas, were nested more than 64 levels
/// deep, as each `:` was counted a level until a comma. Each, a level
/// deeper than the limit in the one way that nests, is refused.
#[test]
fn what_is_wide_is_not_nested_however_wide() {
    let n = 200;
    let all = |f: &dyn Fn(usize) -> String, separator: &str| {
        (0..n).map(f).collect::<Vec<_>>().join(separator)
    };
    // A name of letters only, of a word of a defined syntax.
    let word = |at: usize| -> String {
        at.to_string()
            .chars()
            .map(|digit| char::from(b'A' + digit as u8 - b'0'))
            .collect()
    };
    let choice = "C ::= CHOICE { a INTEGER, b BOOLEAN }\n";
    let wide = [
        format!(
            "{choice}K ::= CLASS {{ {} }} WITH SYNTAX {{ {} }}\no K ::= {{ {} }}",
            all(&|at| format!("&f{at} C"), ", "),
            all(&|at| format!("F{} &f{at}", word(at)), " "),
            all(&|at| format!("F{} a : {at}", word(at)), " ")
        ),
        format!(
            "{choice}K ::= CLASS {{ {} }}\no K ::= {{ {} }}",
            all(&|at| format!("&f{at} C"), ", "),
            all(&|at| format!("&f{at} a : {at}"), ", ")
        ),
        format!(
            "{choice}S ::= SEQUENCE {{ {} }}\nv S ::= {{ {} }}",
            all(&|at| format!("m{at} C"), ", "),
            all(&|at| format!("m{at} a : {at}"), ", ")
        ),
        format!(
            "{choice}S ::= SEQUENCE {{ s SEQUENCE {{ {} }} DEFAULT {{ {} }} }}",
            all(&|at| format!("m{at} C"), ", "),
            all(&|at| format!("m{at} b : TRUE"), ", ")
        ),
        format!(
            "{choice}S ::= SEQUENCE {{ {} }}\nK ::= CLASS {{ &v S }}\no K ::= {{ &v {{ {} }} }}",
            all(&|at| format!("m{at} C"), ", "),
            all(&|at| format!("m{at} a : {at}"), ", ")
        ),
        format!(
            "{choice}S ::= SEQUENCE {{ s SEQUENCE OF C DEFAULT {{ {} }} }}",
            all(&|at| format!("a : {at}"), ", ")
        ),
        format!(
            "{choice}S ::= SEQUENCE {{ {} }}",
            all(&|at| format!("m{at} C DEFAULT a : {at}"), ", ")
        ),
        format!(
            "C ::= CHOICE {{ {} }}\nv C ::= a{} : 5",
            all(&|at| format!("a{at} INTEGER"), ", "),
            n - 1
        ),
        format!("T ::= INTEGER ({})", all(&|at| at.to_string(), " | ")),
        format!(
            "T ::= INTEGER ({})",
            all(&|at| format!("(0..{})", 1000 - at), " ^ ")
        ),
        format!(
            "T ::= INTEGER {}",
            all(&|at| format!("(0..{})", 1000 - at), "")
        ),
        format!(
            "K ::= CLASS {{ &id INTEGER UNIQUE }}\nS K ::= {{ {} }}",
            all(&|at| format!("{{ &id {at} }}"), " | ")
        ),
        format!(
            "T ::= INTEGER {{ {} }}",
            all(&|at| format!("n{at}({at})"), ", ")
        ),
        format!(
            "T ::= ENUMERATED {{ {} }}",
            all(&|at| format!("n{at}"), ", ")
        ),
        format!(
            "P {{{}}} ::= SEQUENCE {{ {} }}\nX ::= P {{{}}}",
            all(&|at| format!("T{at}"), ", "),
            all(&|at| format!("m{at} T{at}"), ", "),
            all(&|_| "INTEGER".to_string(), ", ")
        ),
        format!(
            "o OBJECT IDENTIFIER ::= {{ 1 2 {} }}",
            all(&|at| at.to_string(), " ")
        ),
    ];

    for body in &wide {
        let warnings = on_small_stack(body.clone()).unwrap_or_else(|error| panic!("{error}"));

        assert!(warnings.is_empty(), "{warnings:?}");
    }

    // Values of a CHOICE in one another, `a : a : ... b : 1`, are nested,
    // and refused deeper than the limit, in a value assignment, a default,
    // a setting of a defined syntax and a member of a value.
    let types = "C ::= CHOICE { a C, b INTEGER }\nK ::= CLASS { &c C } WITH SYNTAX { C &c }\n\
                 S ::= SEQUENCE { c C }\n";
    let deep = "a : ".repeat(70) + "b : 1";

    for value in [
        format!("v C ::= {deep}"),
        format!("D ::= SEQUENCE {{ c C DEFAULT {deep} }}"),
        format!("o K ::= {{ C {deep} }}"),
        format!("v S ::= {{ c {deep} }}"),
    ] {
        let error = on_small_stack(format!("{types}{value}")).unwrap_err();

        assert!(
            error.starts_with("Types, constraints and values are nested more than 64 levels deep"),
            "{value}: {error}"
        );
    }
}

/// Values in values by reference, each in braces in the one before, are
/// each resolved after those they name, and checked on their own however
/// many they are: 300 met the limit of how deep values are followed, and
/// were told as not checked; and of 258, the last, wrong, which nests
/// nothing, was counted among those that met it, and compiled, where it
/// was refused with 255 or 3000.
#[test]
fn values_in_values_by_reference_are_each_checked_however_many() {
    let way = |count: usize, last: &str| {
        let mut body = String::from(
            "L ::= SEQUENCE OF L\nS ::= SEQUENCE { a S OPTIONAL, i INTEGER (0..5) OPTIONAL }\n",
        );

        for at in 0..count {
            body.push_str(&format!(
                "v{at} L ::= {{ v{} }}\nw{at} S ::= {{ a w{} }}\n",
                at + 1,
                at + 1
            ));
        }

        body.push_str(&format!(
            "v{count} L ::= {{ }}\nw{count} S ::= {{ i {last} }}"
        ));
        body
    };

    for count in [255, 257, 300, 3000] {
        // But that the types refer to themselves.
        let warnings = on_small_stack(way(count, "4")).unwrap();

        assert!(
            warnings
                .iter()
                .all(|warning| warning.kind == "RecursiveType"),
            "{count}: {warnings:?}"
        );

        let error = on_small_stack(way(count, "9")).unwrap_err();

        assert!(
            error.starts_with("Value 'w0' in module 'M' is { a w1 }, which has 'w1'")
                && error.contains(&format!(
                    "'w{count}' ({{ i 9 }}) for 'a', which has 9 for 'i', which the constraints \
                     of its type, INTEGER, do not permit"
                )),
            "{count}: {error}"
        );

        // Told in part, of a way of any length.
        assert!(error.len() < 2500, "{count}: {}", error.len());
    }
}

/// A message quotes as much of a value as a line holds, and tells how
/// much more there is: it had all 500 000 numbers of a value, 1.5 MB.
#[test]
fn a_message_quotes_a_value_in_part() {
    let numbers = vec!["1"; 500_000].join(", ");
    let error = on_small_stack(format!(
        "T ::= SEQUENCE OF INTEGER\nx T ::= {{ {numbers}, TRUE }}"
    ))
    .unwrap_err();

    assert!(error.len() < 400, "{} bytes", error.len());
    assert!(error.contains("... and 499961 more }"), "{error}");
}
