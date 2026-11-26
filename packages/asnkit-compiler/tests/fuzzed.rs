// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! What the fuzzing of the compiler found (`fuzz/`): specifications on
//! which it panicked, ran out of stack or had no end, which are to be an
//! error or compiled.

use asnkit_compiler::{
    CompileOptions, Input, compile, compile_to_asni, compile_to_asni_with_warnings,
};

fn module(types: &str) -> Input {
    Input::String(format!(
        "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{types}\nEND\n"
    ))
}

#[test]
fn numbers_with_zeros_before_them_are_an_error() {
    // A number of a tag, of an object identifier, of a named number or
    // bit and of an enumeration panicked with zeros before it, and was
    // then taken as int() of Python takes it. A number has no zero before
    // its other digits (X.680 12.8), nor has the integer part of a real
    // number (12.9): each is a parse error, with no panic.
    for (zeros, number) in [
        ("A ::= [00] INTEGER", "00"),
        ("A ::= [APPLICATION 007] INTEGER", "007"),
        ("id OBJECT IDENTIFIER ::= { 1 3 6 1 04 1 }", "04"),
        ("A ::= INTEGER { a(01), b(-02) }", "01"),
        ("A ::= INTEGER { a(1), b(-02) }", "02"),
        ("A ::= INTEGER { m(-00) }", "00"),
        ("A ::= BIT STRING { a(00), b(03) }", "00"),
        ("A ::= ENUMERATED { a(010) }", "010"),
        ("x INTEGER ::= 007", "007"),
        ("A ::= INTEGER (00..5)", "00"),
        ("A ::= INTEGER (0..05)", "05"),
        ("A ::= OCTET STRING (SIZE (01))", "01"),
        ("x REAL ::= { mantissa 01, base 2, exponent 0 }", "01"),
    ] {
        let error = compile(&module(zeros)).unwrap_err();

        assert_eq!(error.kind, "ParseError", "{zeros}");
        assert!(
            error.message.starts_with(&format!(
                "The number '{number}' has a zero before its other digits, which a number does \
                 not have (X.680 12.8), at line 2, column "
            )),
            "{zeros}: {}",
            error.message
        );
    }

    // Nor the integer part of a real number (12.9).
    let error = compile(&module("x REAL ::= 01.5")).unwrap_err();

    assert!(
        error.message.starts_with(
            "The number '01' has a zero before its other digits, which the integer part of a \
             real number does not have (X.680 12.9), at line 2, column "
        ),
        "{}",
        error.message
    );

    // Zero alone, a fraction, an exponent, a string and a comment may.
    compile(&module(
        "x REAL ::= 0.05\ny REAL ::= 1.5e05\nz REAL ::= 1.0e-07\nA ::= INTEGER (0..10)\n\
         s IA5String ::= \"007\"\nb BIT STRING ::= '0011'B -- 007\nh OCTET STRING ::= '0A'H\n\
         a-07 INTEGER ::= 0",
    ))
    .unwrap();
}

#[test]
fn minus_zero_is_an_error() {
    // A named number of -0 was written as -1 - 0, which panicked. Zero
    // is not written with a minus (X.680 19.2), and two named numbers are
    // not of the same number (X.680 19.5): each is an error, and no
    // panic.
    for input in ["A ::= INTEGER { m(-0) }", "A ::= INTEGER { m(-0), n(0) }"] {
        let error = compile_to_asni(&module(input)).unwrap_err();

        assert_eq!(error.kind, "ParseError", "{input}");
        assert!(
            error
                .message
                .starts_with("The number of 'm' is zero written with a minus"),
            "{input}: {error}"
        );
    }

    assert!(compile(&module("A ::= INTEGER { m(0) }")).is_ok());
}

#[test]
fn a_name_imported_from_where_it_is_imported_is_not_found() {
    // These were followed until the stack ran out.
    let error = compile(&Input::String(
        "X DEFINITIONS ::= BEGIN IMPORTS T FROM X; A ::= SEQUENCE { a T } END\n".to_string(),
    ))
    .unwrap_err();

    assert_eq!(error.kind, "CompileError");
    assert_eq!(
        error.message,
        "Type 'T' imported by module 'X' not found in module 'X'."
    );

    let error = compile(&Input::String(
        "X DEFINITIONS ::= BEGIN IMPORTS T FROM Y; A ::= T END\n\
         Y DEFINITIONS ::= BEGIN IMPORTS T FROM X; B ::= INTEGER END\n"
            .to_string(),
    ))
    .unwrap_err();

    assert_eq!(error.kind, "CompileError");
    assert_eq!(
        error.message,
        "Type 'T' imported by module 'X' not found in module 'Y'."
    );
}

#[test]
fn a_real_too_large_for_a_double_is_an_error() {
    // It was infinite, which is no number of JSON, and panicked.
    for types in [
        "A ::= REAL (0..1.e320)",
        "r REAL ::= -1.5e400",
        "r REAL ::= 1.0e309",
    ] {
        let error = compile(&module(types)).unwrap_err();

        assert_eq!(error.kind, "ParseError", "{types}");
    }

    assert!(compile(&module("r REAL ::= 1.0e308")).is_ok());
}

/// `f`, on a stack of the size of that of the main thread, which
/// `asnkitcc` compiles on, and not of the 2 MiB of a test.
fn on_main_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn types_in_constraints_are_parsed_once() {
    // Each type in a constraint was parsed as a value, as a bound and
    // as a type, and those in it three times as many, which took more
    // than ten seconds at 12 levels and doubled the depth for each level
    // or so. They are errors at once.
    let started = std::time::Instant::now();

    for types in [
        "E ::= A(A(A(A(A(A(A(A(A(A(A(A(A(A(A(A(A(A(A(A(",
        "E ::= INTEGER (A(X(A(X(A(X(A(X(A(X(A(X(A(X(A(X(A(X(A(X(",
        "E ::= SESYTY(NT(YNPTY(TE-I-IDEXTERNAT(A(X(L(PORA(X((NULL(PjT(zR",
    ] {
        assert_eq!(compile(&module(types)).unwrap_err().kind, "ParseError");
    }

    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn what_is_nested_too_deeply_is_an_error() {
    let shapes: [fn(usize) -> String; 4] = [
        |n| format!("A ::= INTEGER {}1{}", "(".repeat(n), ")".repeat(n)),
        |n| {
            format!(
                "A ::= {}INTEGER{}",
                "SEQUENCE { a ".repeat(n),
                " }".repeat(n)
            )
        },
        |n| format!("v A ::= {}1", "a : ".repeat(n)),
        |n| format!("E ::= {}", "A(X(".repeat(n)),
    ];

    on_main_stack(move || {
        for shape in shapes {
            // These ran out of stack, which aborted the program.
            for depth in [65, 1000, 100_000] {
                let error = compile(&module(&shape(depth))).unwrap_err();

                assert_eq!(error.kind, "ParseError");
                assert!(
                    error.message.starts_with(
                        "Types, constraints and values are nested more than 64 levels deep, \
                         at line 2, column "
                    ),
                    "{}",
                    error.message
                );
            }
        }

        // As deep as that is not.
        for shape in &shapes[..3] {
            assert!(compile(&module(&shape(63))).is_ok());
        }
    });
}

fn error_of(types: &str) -> asnkit_compiler::Error {
    compile(&module(types)).unwrap_err()
}

#[test]
fn set_with_no_braces_is_an_error() {
    // It was a reference to a type named SET, which is nowhere, and the
    // runtimes refused the file.
    for types in ["P ::= SET", "P ::= SEQUENCE { a SET }"] {
        let error = error_of(types);

        assert_eq!(error.kind, "ParseError", "{types}");
        assert!(
            error.message.ends_with("Expected SIZE or ( or OF or {."),
            "{}",
            error.message
        );
    }
}

#[test]
fn a_reference_may_start_with_a_keyword_and_a_hyphen() {
    // Only SET-Id parsed, as in OMA ULP: the keyword matched the start of
    // the others, and what was after it was not what the type has.
    for keyword in [
        "SET",
        "SEQUENCE",
        "CHOICE",
        "INTEGER",
        "BOOLEAN",
        "ENUMERATED",
        "NULL",
        "REAL",
        "BIT",
        "OCTET",
    ] {
        let name = format!("{keyword}-Foo");
        let named = compile(&module(&format!(
            "{name} ::= BOOLEAN\nP ::= SEQUENCE {{ a {name}, b SEQUENCE OF {name} }}"
        )));
        let plain = compile(&module(
            "Foo1 ::= BOOLEAN\nP ::= SEQUENCE { a Foo1, b SEQUENCE OF Foo1 }",
        ));

        assert_eq!(
            named.unwrap().to_string().replace(&name, "Foo1"),
            plain.unwrap().to_string(),
            "{name}"
        );
    }

    // Two hyphens start a comment, after a keyword as anywhere.
    assert_eq!(
        compile(&module("P ::= SEQUENCE { a INTEGER--a comment\n}")).unwrap(),
        compile(&module("P ::= SEQUENCE { a INTEGER }")).unwrap()
    );
}

#[test]
fn a_number_of_a_tag_beyond_64_bits_is_an_error() {
    // The runtimes read it in 64 bits, and refused the file.
    let largest = u64::MAX;

    assert!(compile(&module(&format!("A ::= [{largest}] INTEGER"))).is_ok());

    for (types, number) in [
        (
            "A ::= [18446744073709551616] INTEGER",
            "18446744073709551616",
        ),
        (
            "A ::= SEQUENCE { a [APPLICATION 111111111111111111111] INTEGER }",
            "111111111111111111111",
        ),
        ("n INTEGER ::= -1\nA ::= [n] INTEGER", "-1"),
    ] {
        let error = error_of(types);

        assert_eq!(error.kind, "CompileError", "{types}");
        assert_eq!(
            error.message,
            format!(
                "Tag number {number} in module 'Foo' is not from 0 to {largest}, in type 'A', at \
                 line {}, column 1.",
                types.lines().count() + 1
            )
        );
    }
}

#[test]
fn a_field_of_an_object_class_that_is_not_found_is_an_error() {
    // The runtimes refused the file, with every codec.
    let error = error_of("I ::= C.&i");

    assert_eq!(error.kind, "CompileError");
    assert_eq!(error.message, "Object class 'C' not found in module 'Foo'.");

    let error = error_of("C ::= CLASS { &id INTEGER }\nI ::= C.&nope");

    assert_eq!(error.kind, "CompileError");
    assert_eq!(error.message, "Field 'C.&nope' not found in module 'Foo'.");

    assert!(
        compile(&module(
            "C ::= CLASS { &id INTEGER }\nI ::= SEQUENCE { a C.&id }"
        ))
        .is_ok()
    );
}

/// What an object of a module is, in the syntax tree.
fn object_of(tree: &serde_json::Value, name: &str) -> serde_json::Value {
    tree["modules"][0]["objects"]
        .as_array()
        .unwrap()
        .iter()
        .find(|object| object["name"] == name)
        .unwrap()["object"]
        .clone()
}

#[test]
fn objects_nested_too_deeply_are_not_read() {
    // Objects in objects, in objects of sets, given with the syntax of
    // their class and with its fields: those beyond the depth of types,
    // constraints and values are left as their text, which is not an
    // error, and the parse ends.
    let class = "C ::= CLASS { &next C OPTIONAL, &Nexts C OPTIONAL, &id INTEGER } \
                 WITH SYNTAX { [NEXT &next] [NEXTS &Nexts] ID &id }\n";
    // What is before and after each object in another, and the object
    // that is in all of them.
    let shapes = [
        ("{ NEXT ", " ID 1 }", "{ ID 1 }"),
        ("{ &next ", ", &id 1 }", "{ &id 1 }"),
        ("{ NEXTS { ", " } ID 1 }", "{ ID 1 }"),
        ("{ &Nexts { ", " }, &id 1 }", "{ &id 1 }"),
    ];

    on_main_stack(move || {
        for (before, after, innermost) in shapes {
            for depth in [3, 65, 1000, 100_000] {
                let object = before.repeat(depth) + innermost + &after.repeat(depth);
                let input = module(&format!("{class}o C ::= {object}"));
                let tree = asnkit_compiler::parse(&input).unwrap();
                let object = object_of(&tree, "o");

                assert_eq!(object["kind"], "Object", "{depth}");

                // How deep the objects are read.
                let mut read = 0;
                let mut inner = object;

                while inner["kind"] == "Object" {
                    read += 1;
                    let fields = inner["fields"].as_array().unwrap().clone();
                    let Some(next) = fields.iter().find(|f| f["name"] != "&id") else {
                        break;
                    };

                    inner = match &next["setting"]["members"] {
                        serde_json::Value::Array(members) => members[0].clone(),
                        _ => next["setting"].clone(),
                    };
                }

                if depth == 3 {
                    assert_eq!(read, 4);
                } else {
                    assert!((30..=65).contains(&read), "{depth}: {read}");
                    assert_eq!(inner["kind"], "UnresolvedObject", "{depth}");
                }

                assert!(compile(&input).is_ok());
            }
        }
    });
}

#[test]
fn an_object_is_read_once_however_often_its_syntax_tries_it() {
    // Each object tried in the first group, which fails after it, and
    // again in the second, read twice as many at each level.
    let class = "C ::= CLASS { &next C OPTIONAL, &id INTEGER OPTIONAL } \
                 WITH SYNTAX { [A &next B] [A &next D] [ID &id] }\n";
    let started = std::time::Instant::now();

    on_main_stack(move || {
        for depth in [40, 1000] {
            let object = format!(
                "o C ::= {}{{ ID 1 }}{}",
                "{ A ".repeat(depth),
                " D }".repeat(depth)
            );
            let input = module(&format!("{class}{object}"));

            assert_eq!(
                object_of(&asnkit_compiler::parse(&input).unwrap(), "o")["kind"],
                "Object"
            );
        }
    });

    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn fields_of_objects_that_are_not_supported_are_errors() {
    for (types, message) in [
        (
            "C ::= CLASS { &T, &v &T }",
            "Field '&v' of class 'C' has the type of field '&T', which is not supported",
        ),
        (
            "C ::= CLASS { &V INTEGER }",
            "Field '&V' of class 'C' is a value-set field, which is not supported",
        ),
        (
            "C ::= CLASS { &V SEQUENCE { a C.&V } }",
            "Field '&V' of class 'C' is a value-set field, which is not supported",
        ),
        (
            "C ::= CLASS { &o C UNIQUE }",
            "Field '&o' of class 'C' is an object field, which cannot be UNIQUE",
        ),
    ] {
        let error = error_of(types);

        assert_eq!(error.kind, "ParseError");
        assert!(error.message.starts_with(message), "{}", error.message);
    }

    // A class that has fields of itself.
    let class = "C ::= CLASS { &o C OPTIONAL, &O C OPTIONAL, &id INTEGER }\n";

    assert!(
        compile(&module(&format!(
            "{class}o C ::= {{ &o {{ &id 1 }}, &O {{ {{ &O {{ p }}, &id 2 }} }}, &id 3 }}\n\
             p C ::= {{ &id 4 }}"
        )))
        .is_ok()
    );

    // And an object that is in itself, through an object in a set in
    // it.
    assert_eq!(
        compile(&module(&format!(
            "{class}o C ::= {{ &o {{ &id 1 }}, &O {{ {{ &O {{ o }}, &id 2 }} }}, &id 3 }}"
        )))
        .unwrap_err()
        .message,
        "Object 'o' in module 'Foo' refers to itself, at line 3, column 1."
    );
}

#[test]
fn objects_and_sets_that_are_in_themselves_are_errors() {
    // The objects and sets that name one another are followed once each,
    // and those that are in themselves, however far, are an error rather
    // than followed without end.
    for (types, message) in [
        (
            "C ::= CLASS { &id INTEGER }\nS C ::= { S }",
            "Object set 'S' in module 'Foo' contains itself, at line 3, column 1.",
        ),
        (
            "C ::= CLASS { &id INTEGER }\nA C ::= { B | { &id 1 } }\nB C ::= { A, ... }",
            "Object set 'A' in module 'Foo' contains itself, through 'B', at line 3, column 1.",
        ),
        (
            "C ::= CLASS { &o C OPTIONAL, &id INTEGER }\no C ::= { &o o, &id 1 }",
            "Object 'o' in module 'Foo' refers to itself, at line 3, column 1.",
        ),
        (
            "C ::= CLASS { &O C OPTIONAL, &id INTEGER }\no C ::= { &O { S }, &id 1 }\n\
             S C ::= { o }",
            "Object 'o' in module 'Foo' refers to itself, through 'S', at line 3, column 1.",
        ),
        (
            "C ::= CLASS { &o C DEFAULT p, &id INTEGER }\np C ::= { &id 1 }",
            "Object 'p' in module 'Foo' refers to itself, at line 3, column 1.",
        ),
        (
            "C ::= CLASS { &o C DEFAULT { &id 1 }, &id INTEGER }\np C ::= { &id 2 }",
            "The default of field 'C.&o' in module 'Foo' refers to itself, at line 2, \
             column 15.",
        ),
    ] {
        let error = error_of(types);

        assert_eq!(error.kind, "CompileError", "{types}");
        assert_eq!(error.message, message, "{types}");
    }
}

#[test]
fn sets_in_sets_are_opened_once() {
    // Sets that each have those before them, and objects in them, are
    // each followed once, and an object that is in many is one.
    let sets: String = (1..300)
        .map(|n| {
            format!(
                "S{n} C ::= {{ S{} | S{} | {{ &id {} }}, ... }}\n",
                n - 1,
                n / 2,
                n % 7
            )
        })
        .collect();
    let input = module(&format!(
        "C ::= CLASS {{ &id INTEGER }}\na C ::= {{ &id 1 }}\nS0 C ::= {{ a }}\n{sets}"
    ));
    let started = std::time::Instant::now();
    let objects = on_main_stack(move || asnkit_compiler::information_objects(&input).unwrap());

    assert!(started.elapsed() < std::time::Duration::from_secs(10));

    let last = objects.object_set("Foo", "S299").unwrap();

    assert!(last.is_resolved() && last.extensible);
    // a and the objects of &id 0 to 6, of which that of 1 is a.
    assert_eq!(last.objects.len(), 7);
}

#[test]
fn objects_and_sets_named_twice_are_followed_once() {
    // Objects, defaults and sets that each name the one before them twice,
    // which took memory and time that doubled with each, and chains of
    // them, which took time that grew with the square of their length and
    // ran out of stack. They are as the seeds of the fuzzing have them,
    // and small enough that, were they copied again, the test would only
    // take long.
    let depth = 12;
    let diamond: String = (1..depth)
        .map(|n| format!("o{n} C ::= {{ &id {n}, &a o{}, &b o{} }}\n", n - 1, n - 1))
        .collect();
    let defaults: String = (0..depth)
        .map(|n| {
            format!(
                "C{n} ::= CLASS {{ &id INTEGER DEFAULT {n}, &a C{} DEFAULT {{ }}, &b C{} DEFAULT {{ }} }}\n",
                n + 1,
                n + 1
            )
        })
        .collect();
    let fields: String = (1..depth)
        .map(|n| {
            format!(
                "S{n} C ::= {{ {{ &id {n}, &A {{ S{} }}, &B {{ S{} }} }} }}\n",
                n - 1,
                n - 1
            )
        })
        .collect();
    let sets: String = (1..200)
        .map(|n| format!("S{n} C ::= {{ S{} | S{} | {{ &id {n} }} }}\n", n - 1, n - 1))
        .collect();
    let chain: String = (1..300)
        .map(|n| format!("o{n} C ::= {{ &id {n}, &next o{} }}\n", n - 1))
        .collect();

    for types in [
        format!(
            "C ::= CLASS {{ &id INTEGER, &a C OPTIONAL, &b C OPTIONAL }}\no0 C ::= {{ &id 0 }}\n{diamond}"
        ),
        format!("{defaults}C{depth} ::= CLASS {{ &id INTEGER DEFAULT 0 }}\no C0 ::= {{ }}"),
        format!(
            "C ::= CLASS {{ &id INTEGER, &A C OPTIONAL, &B C OPTIONAL }}\nS0 C ::= {{ {{ &id 0 }} }}\n{fields}"
        ),
        format!(
            "C ::= CLASS {{ &id INTEGER UNIQUE }}\no C ::= {{ &id 0 }}\nS0 C ::= {{ o }}\n{sets}"
        ),
        format!("C ::= CLASS {{ &id INTEGER, &next C OPTIONAL }}\no0 C ::= {{ &id 0 }}\n{chain}"),
    ] {
        let input = module(&types);
        let started = std::time::Instant::now();

        on_main_stack(move || compile(&input).unwrap());

        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "{}",
            &types[..80]
        );
    }
}

#[test]
fn a_setting_skipped_with_many_words_of_the_syntax_in_it_is_tried_a_few_times() {
    // A setting the reader skips, with 10 000 words of the syntax after
    // it, in objects in place nested in one another: each is tried to
    // end at a few of them, and not at each, which would try the rest
    // of the object again for each.
    let words = "OF ".repeat(10_000);
    let nested = "{ TYPE EMBEDDED PDV OF 1 SUB ".repeat(8)
        + &format!("{{ TYPE EMBEDDED PDV {words}OF 2 }}")
        + &" }".repeat(8);
    let input = module(&format!(
        "C ::= CLASS {{ &T, &id INTEGER, &sub C OPTIONAL }} WITH SYNTAX {{ TYPE &T OF &id [SUB &sub] }}\n\
         a C ::= {nested}"
    ));
    let started = std::time::Instant::now();
    let compiled = on_main_stack(move || {
        compile_to_asni_with_warnings(&input, &CompileOptions::default()).map(|c| c.warnings)
    });

    assert!(started.elapsed() < std::time::Duration::from_secs(20));

    let warnings = compiled.unwrap();

    assert!(
        warnings
            .iter()
            .any(|warning| warning.kind == "LimitReached"),
        "{warnings:?}"
    );
}

#[test]
fn parameters_of_objects_sets_and_classes_given_anywhere_are_not_resolved() {
    // Dummy parameters and actual parameters in each place a class, an
    // object or a set is named, which the compiler reads and does not
    // resolve, and tells once for each assignment.
    let input = module(
        "C ::= CLASS { &id INTEGER UNIQUE, &o C OPTIONAL, &S C OPTIONAL } WITH SYNTAX { ID &id [O &o] [S &S] }\n\
         PC{T} ::= CLASS { &id INTEGER UNIQUE, &V OPTIONAL } WITH SYNTAX { ID &id [V &V] }\n\
         po{C:x} C ::= { ID 1 O x }\nPSet{C:x} C ::= { x | { ID 9 } }\nplain C ::= { ID 5 }\n\
         p PC{INTEGER} ::= { BAD }\nPs PC{INTEGER} ::= { p | { BAD } }\n\
         b C ::= { ID 2 O po{plain} S { PSet{plain} | plain } }\nB C ::= { b | po{plain} }",
    );
    let warnings = compile_to_asni_with_warnings(&input, &CompileOptions::default())
        .unwrap()
        .warnings;
    let told: Vec<&str> = warnings
        .iter()
        .map(|warning| {
            assert_eq!(warning.kind, "NotRead", "{warning:?}");

            warning.message.split(": ").next().unwrap()
        })
        .collect();

    // Each assignment once, and not what has it.
    assert_eq!(
        told,
        [
            "Class 'PC' in module 'Foo' is not read",
            "Object 'po' in module 'Foo' is not read",
            "Object 'p' in module 'Foo' is not read",
            "Setting '&o' of object 'b' in module 'Foo' is not read",
            "Object set 'PSet' in module 'Foo' is not read",
            "Object set 'Ps' in module 'Foo' is not read",
            "Object set 'B' in module 'Foo' is not read",
        ]
    );
}

#[test]
fn a_default_with_objects_nested_in_it_deeper_than_are_read_ends() {
    // The default of an object field, an object of the class itself with
    // objects nested deeper than the parser reads: what the defaults of
    // the class tell its objects was worked out from the default being
    // resolved, which worked it out again, until the stack ran out.
    for depth in [70, 5000] {
        let nested = "{ &o ".repeat(depth) + "{ }" + &" }".repeat(depth);
        let input = module(&format!(
            "C ::= CLASS {{ &id INTEGER OPTIONAL, &o C DEFAULT {nested} }}"
        ));
        let warnings = on_main_stack(move || {
            compile_to_asni_with_warnings(&input, &CompileOptions::default())
                .unwrap()
                .warnings
        });

        // The objects too deep to read, and those too deep to follow.
        assert_eq!(warnings.len(), 2, "{depth}: {warnings:?}");
        assert!(
            warnings
                .iter()
                .all(|warning| warning.kind == "LimitReached"),
            "{depth}: {warnings:?}"
        );
    }
}
