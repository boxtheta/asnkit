// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The information objects of a specification, resolved
//! (`information_objects()`), and what the compiler tells of them: the
//! warnings of what is wrong in them, and the errors of objects that
//! are in themselves and of values of a UNIQUE field that are not.

use asnkit_compiler::information::{
    InformationObjects, Name, Object, ObjectSet, Setting, SettingValue, TypeSetting,
};
use asnkit_compiler::{
    CompileOptions, Error, Input, Warning, compile, compile_to_asni_with_warnings,
    information_objects,
};

/// What a reviewer found to compile in silence: a keyword of the syntax
/// misspelt, a type that does not exist, a class that does not exist
/// and a member of a set that names nothing.
const UNREAD: &str = "
M DEFINITIONS AUTOMATIC TAGS ::= BEGIN
OP ::= CLASS { &Argument OPTIONAL, &code INTEGER UNIQUE } WITH SYNTAX { [ARGUMENT &Argument] CODE &code }
op1 OP ::= { ARGUMENT BOOLEAN KODE 1 }
op2 OP ::= { ARGUMENT Missing CODE 1 }
op3 OP ::= { ARGUMENT BOOLEAN CODE 1 }
op4 NOPE ::= { ARGUMENT BOOLEAN CODE 1 }
Set OP ::= { op1 | op3 | nothere, ... }
T ::= SEQUENCE { a OP.&code ({Set}), b OP.&Argument ({Set}{@a}) }
END
";

/// Objects in objects, values of a SEQUENCE, a number for an unbounded
/// INTEGER, a text for an INTEGER, objects with the fields of their
/// class, a field given twice, sets in sets, and EXCEPT.
const SETTINGS: &str = "
M DEFINITIONS AUTOMATIC TAGS ::= BEGIN
ERR ::= CLASS { &Parameter OPTIONAL, &code INTEGER UNIQUE } WITH SYNTAX { [PARAMETER &Parameter] CODE &code }
OP ::= CLASS { &Argument OPTIONAL, &error ERR OPTIONAL, &seq S OPTIONAL, &code INTEGER UNIQUE } WITH SYNTAX { [ARGUMENT &Argument] [ERR &error] [SEQ &seq] CODE &code }
S ::= SEQUENCE { a INTEGER, b BOOLEAN }
e1 ERR ::= { PARAMETER INTEGER CODE 1 }
op1 OP ::= { ARGUMENT BOOLEAN ERR e1 CODE 1 }
op2 OP ::= { ARGUMENT BOOLEAN ERR { PARAMETER INTEGER CODE 1 } CODE 2 }
op3 OP ::= { ARGUMENT BOOLEAN SEQ { a 1, b TRUE } CODE 3 }
op4 OP ::= { ARGUMENT BOOLEAN CODE 70000 }
op5 OP ::= { ARGUMENT BOOLEAN CODE \"x\" }
op6 OP ::= { &Argument BOOLEAN, &code 1 }
op7 OP ::= { &Argument BOOLEAN, &seq { a 1, b TRUE }, &code 1 }
op8 OP ::= { ARGUMENT BOOLEAN CODE 1 }
op9 OP ::= { CODE 1 CODE 2 }
opa OP ::= { ARGUMENT SEQUENCE { x INTEGER } CODE -5 }
Ops OP ::= { op1 | op8 | { ARGUMENT BOOLEAN CODE 1 }, ..., op9 }
Ops2 OP ::= { Ops | op3 }
Ops3 OP ::= { Ops EXCEPT op3 }
Ops4 OP ::= { ALL EXCEPT op3 }
END
";

/// Types of another module, through imports and by the name of their
/// module, a parameterized type, a value by reference, a field of a
/// class, a constrained type, and a UNIQUE value given twice.
const REFERENCES: &str = "
N DEFINITIONS AUTOMATIC TAGS ::= BEGIN
T ::= SEQUENCE { a INTEGER }
P {X} ::= SEQUENCE { items SEQUENCE OF X }
END
M DEFINITIONS AUTOMATIC TAGS ::= BEGIN
IMPORTS T, P FROM N;
OP ::= CLASS { &Argument OPTIONAL, &Result OPTIONAL, &code INTEGER UNIQUE, &path UTF8String OPTIONAL } WITH SYNTAX { [ARGUMENT &Argument] [RESULT &Result] CODE &code [PATH &path] }
five INTEGER ::= 5
op1 OP ::= { ARGUMENT N.T CODE 1 }
op2 OP ::= { ARGUMENT P{T} CODE 2 }
op3 OP ::= { ARGUMENT T CODE five }
op4 OP ::= { ARGUMENT T RESULT OP.&Result CODE 4 }
op5 OP ::= { ARGUMENT T CODE 5 PATH \"a/b\" }
op6 OP ::= { ARGUMENT T CODE 5 }
op7 OP ::= { ARGUMENT T (WITH COMPONENTS { a (0..5) }) CODE 7 }
Svc OP ::= { op5 | op6 }
Svc2 OP ::= { op1 | op2 | op3 | op4 | op7 }
END
";

fn string(text: &str) -> Input {
    Input::String(text.to_string())
}

fn module(body: &str) -> Input {
    Input::String(format!(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{body}\nEND\n"
    ))
}

fn warnings_of(input: &Input) -> Vec<Warning> {
    compile_to_asni_with_warnings(input, &CompileOptions::default())
        .unwrap()
        .warnings
}

/// The kinds and messages of the warnings of an input.
fn told(input: &Input) -> Vec<(String, String)> {
    warnings_of(input)
        .into_iter()
        .map(|warning| (warning.kind, warning.message))
        .collect()
}

fn error_of(input: &Input) -> Error {
    let error = compile(input).unwrap_err();

    // The view fails as the compiler does.
    assert_eq!(information_objects(input).unwrap_err(), error);

    error
}

fn name(module: &str, name: &str) -> Name {
    Name {
        module: module.to_string(),
        name: name.to_string(),
    }
}

fn object<'a>(view: &'a InformationObjects, name: &str) -> &'a Object {
    view.objects
        .iter()
        .find(|object| object.name.as_ref().is_some_and(|n| n.name == name))
        .unwrap_or_else(|| panic!("no object {name}"))
}

fn set<'a>(view: &'a InformationObjects, name: &str) -> &'a ObjectSet {
    view.object_sets
        .iter()
        .find(|set| set.name.as_ref().is_some_and(|n| n.name == name))
        .unwrap_or_else(|| panic!("no set {name}"))
}

fn integer(number: i128) -> Setting {
    Setting::Value(SettingValue::Integer(number))
}

/// The name of a built-in type of a type setting.
fn builtin(setting: Option<&Setting>) -> String {
    match setting {
        Some(Setting::Type(TypeSetting::Other(type_))) => type_.type_name(),
        other => panic!("{other:?}"),
    }
}

fn reference(setting: Option<&Setting>) -> &Name {
    match setting {
        Some(Setting::Type(TypeSetting::Reference(name))) => name,
        other => panic!("{other:?}"),
    }
}

/// The names of the objects of a set, `-` for one written in place.
fn names(set: &ObjectSet) -> Vec<String> {
    set.objects
        .iter()
        .map(|object| match &object.name {
            Some(name) => name.name.clone(),
            None => "-".to_string(),
        })
        .collect()
}

fn reasons(unresolved: &[asnkit_compiler::information::Unresolved]) -> Vec<&str> {
    unresolved
        .iter()
        .map(|problem| problem.reason.as_str())
        .collect()
}

#[test]
fn what_could_not_be_read_is_told() {
    let input = string(UNREAD);

    assert_eq!(
        told(&input),
        [
            (
                "ObjectNotOfSyntax",
                "Object 'op1' in module 'M' does not follow the syntax of its class 'OP', at \
                 line 4, column 1."
            ),
            (
                "UnknownType",
                "Setting '&Argument' of object 'op2' in module 'M' names type 'Missing', which \
                 is not defined or imported, at line 5, column 1."
            ),
            (
                "UnknownObjectClass",
                "Object 'op4' in module 'M' is of class 'NOPE', which is not defined or \
                 imported, at line 7, column 1."
            ),
            (
                "UnknownObject",
                "Object set 'Set' in module 'M' has 'nothere', which names no object or object \
                 set, at line 8, column 1."
            ),
        ]
        .map(|(kind, message)| (kind.to_string(), message.to_string()))
    );

    let view = information_objects(&input).unwrap();
    let op = name("M", "OP");

    // An object that does not follow the syntax of its class has no
    // settings.
    let op1 = object(&view, "op1");

    assert_eq!(op1.class, op);
    assert!(op1.settings.is_empty());
    assert_eq!(
        reasons(&op1.unresolved),
        ["it does not follow the syntax of its class 'OP'"]
    );

    // One with a type that is not found has the rest of its settings.
    let op2 = object(&view, "op2");

    assert!(matches!(
        op2.setting("&Argument"),
        Some(Setting::Unresolved(_))
    ));
    assert_eq!(op2.setting("&code"), Some(&integer(1)));
    assert_eq!(
        reasons(&op2.unresolved),
        ["setting '&Argument': type 'Missing' is not found"]
    );

    let op3 = object(&view, "op3");

    assert!(op3.is_resolved());
    assert_eq!(builtin(op3.setting("&Argument")), "BOOLEAN");
    assert_eq!(op3.setting("&code"), Some(&integer(1)));

    let op4 = object(&view, "op4");

    assert_eq!(op4.class, name("M", "NOPE"));
    assert_eq!(reasons(&op4.unresolved), ["its class 'NOPE' is not found"]);

    // The set has the objects that are, and tells of what is not.
    let set = set(&view, "Set");

    assert_eq!(names(set), ["op1", "op3"]);
    assert!(set.extensible);
    assert!(!set.objects[0].is_resolved() && set.objects[1].is_resolved());
    assert_eq!(
        reasons(&set.unresolved),
        [
            "'op1': it does not follow the syntax of its class 'OP'",
            "'nothere' names no object or object set"
        ]
    );
    assert_eq!(set.unresolved[1].place.as_ref().unwrap().line, 8);
}

#[test]
fn two_objects_of_a_set_with_the_same_value_of_a_unique_field_are_an_error() {
    // op1 and op8 differ in their error and have the same code.
    let error = error_of(&string(SETTINGS));

    assert_eq!(error.kind, "CompileError");
    assert_eq!(
        error.message,
        "Object set 'Ops' in module 'M' has objects 'op1' and 'op8' with the same value 1 of \
         field '&code', which is UNIQUE, at line 17, column 1."
    );

    assert_eq!(
        error_of(&string(REFERENCES)).message,
        "Object set 'Svc' in module 'M' has objects 'op5' and 'op6' with the same value 5 of \
         field '&code', which is UNIQUE, at line 17, column 1."
    );

    // Also in the setting of an object-set field, between objects
    // written in it, and with a value given by reference.
    let class = "E ::= CLASS { &code INTEGER UNIQUE, &name UTF8String OPTIONAL } \
                 WITH SYNTAX { CODE &code [NAME &name] }\n\
                 C ::= CLASS { &Errors E } WITH SYNTAX { ERRORS &Errors }\n\
                 one INTEGER ::= 1\n";

    assert_eq!(
        error_of(&module(&format!(
            "{class}c C ::= {{ ERRORS {{ {{ CODE 1 }} | {{ CODE one NAME \"a\" }} }} }}"
        )))
        .message,
        "Setting '&Errors' of object 'c' in module 'M' has two objects written in it with the \
         same value 1 of field '&code', which is UNIQUE, at line 5, column 1."
    );

    // An object given twice, or two objects that are the same, are one.
    let view = information_objects(&module(&format!(
        "{class}a E ::= {{ CODE 1 }}\nb E ::= {{ CODE 1 }}\nS E ::= {{ a | a | b | {{ CODE 1 }} }}"
    )))
    .unwrap();

    assert_eq!(names(set(&view, "S")), ["a"]);

    // A value that is not resolved is not compared.
    assert!(
        compile(&module(&format!(
            "{class}a E ::= {{ CODE 1 }}\nS E ::= {{ a | {{ CODE nope }} }}"
        )))
        .is_ok()
    );
}

/// `SETTINGS` without op1 in Ops, which would be an error.
fn settings() -> Input {
    string(&SETTINGS.replace("{ op1 | op8 |", "{ op8 |"))
}

#[test]
fn objects_in_objects_and_sets_in_sets_are_resolved() {
    let input = settings();

    assert_eq!(
        told(&input),
        [
            (
                "ValueNotOfType",
                "Setting '&code' of object 'op5' in module 'M' is \"x\", which is not a value \
                 of INTEGER, at line 11, column 1."
            ),
            (
                "ObjectNotOfSyntax",
                "Object 'op9' in module 'M' does not follow the syntax of its class 'OP', at \
                 line 15, column 1."
            ),
        ]
        .map(|(kind, message)| (kind.to_string(), message.to_string()))
    );

    let view = information_objects(&input).unwrap();
    let e1 = object(&view, "e1");

    assert!(e1.is_resolved());
    assert_eq!(builtin(e1.setting("&Parameter")), "INTEGER");
    assert_eq!(e1.setting("&code"), Some(&integer(1)));

    // An object by name, and one written in place, which is e1 again.
    let Some(Setting::Object(error)) = object(&view, "op1").setting("&error") else {
        panic!()
    };

    assert_eq!(**error, *e1);

    let op2 = object(&view, "op2");
    let Some(Setting::Object(error)) = op2.setting("&error") else {
        panic!()
    };

    assert!(op2.is_resolved());
    assert_eq!(error.name, None);
    assert_eq!(error.class, name("M", "ERR"));
    assert_eq!(error.settings, e1.settings);
    assert_eq!(op2.setting("&code"), Some(&integer(2)));

    // A value of a SEQUENCE is read with the type of the field, with the
    // syntax of the class or with its fields.
    for op in ["op3", "op7"] {
        let op = object(&view, op);
        let Some(Setting::Value(SettingValue::Other(value))) = op.setting("&seq") else {
            panic!("{op:?}")
        };

        assert!(op.is_resolved());
        assert_eq!(
            value.to_tree(),
            serde_json::json!({"kind": "SequenceValue", "members": [
                {"kind": "NamedValue", "name": "a", "value": 1},
                {"kind": "NamedValue", "name": "b", "value": true},
            ]})
        );
    }

    // The INTEGER of the code has no constraint.
    assert_eq!(object(&view, "op4").setting("&code"), Some(&integer(70000)));

    let op5 = object(&view, "op5");

    assert!(matches!(op5.setting("&code"), Some(Setting::Unresolved(_))));
    assert_eq!(
        reasons(&op5.unresolved),
        ["setting '&code': it is \"x\", which is not a value of INTEGER"]
    );

    // With the fields of the class, the same as with its syntax.
    assert_eq!(object(&view, "op6").settings, object(&view, "op8").settings);
    assert!(object(&view, "op9").settings.is_empty());

    let opa = object(&view, "opa");

    assert_eq!(builtin(opa.setting("&Argument")), "SEQUENCE");
    assert_eq!(opa.setting("&code"), Some(&integer(-5)));

    // op8 and the object written like it are one; op9 is after the
    // extension marker.
    let ops = set(&view, "Ops");

    assert_eq!(names(ops), ["op8", "op9"]);
    assert!(ops.extensible);
    assert_eq!(
        reasons(&ops.unresolved),
        ["'op9': it does not follow the syntax of its class 'OP'"]
    );

    let ops2 = set(&view, "Ops2");

    assert_eq!(names(ops2), ["op8", "op9", "op3"]);
    assert!(ops2.extensible);
    assert!(!ops2.is_resolved());

    for name in ["Ops3", "Ops4"] {
        let ops = set(&view, name);

        assert!(ops.objects.is_empty());
        assert_eq!(
            reasons(&ops.unresolved),
            ["it has EXCEPT, ALL EXCEPT, ^ or INTERSECTION, which are not supported"]
        );
    }
}

#[test]
fn a_type_setting_tells_a_plain_reference_from_anything_else() {
    let input = string(&REFERENCES.replace("Svc OP ::= { op5 | op6 }\n", ""));

    assert!(warnings_of(&input).is_empty());

    let view = information_objects(&input).unwrap();
    let t = name("N", "T");

    // Through the import, and by the name of the module.
    for op in ["op1", "op3"] {
        assert_eq!(reference(object(&view, op).setting("&Argument")), &t);
    }

    // A value by reference.
    assert_eq!(object(&view, "op3").setting("&code"), Some(&integer(5)));

    let Some(Setting::Type(op2)) = object(&view, "op2").setting("&Argument") else {
        panic!()
    };

    assert!(matches!(
        op2,
        TypeSetting::ReferenceWith {
            actual_parameters: true,
            ..
        }
    ));
    assert_eq!(op2.reference(), Some(&name("N", "P")));
    assert_eq!(op2.plain_reference(), None);

    let op4 = object(&view, "op4");

    assert_eq!(reference(op4.setting("&Argument")), &t);
    assert_eq!(builtin(op4.setting("&Result")), "OP.&Result");

    let Some(Setting::Type(op7)) = object(&view, "op7").setting("&Argument") else {
        panic!()
    };

    assert!(matches!(
        op7,
        TypeSetting::ReferenceWith {
            actual_parameters: false,
            ..
        }
    ));
    assert_eq!(op7.reference(), Some(&t));

    let op5 = object(&view, "op5");

    assert_eq!(
        op5.setting("&path"),
        Some(&Setting::Value(SettingValue::String("a/b".to_string())))
    );
    assert_eq!(object(&view, "op6").setting("&path"), None);

    let svc2 = set(&view, "Svc2");

    assert!(svc2.is_resolved());
    assert!(!svc2.extensible);
    assert_eq!(names(svc2), ["op1", "op2", "op3", "op4", "op7"]);
}

#[test]
fn sets_and_objects_that_are_in_themselves_are_errors() {
    let class = "C ::= CLASS { &next C OPTIONAL, &Linked C OPTIONAL, &id INTEGER } \
                 WITH SYNTAX { [NEXT &next] [LINKED &Linked] ID &id }\n\
                 o C ::= { ID 1 }\n";
    let message = |body: &str| error_of(&module(&format!("{class}{body}"))).message;

    assert_eq!(
        message("S C ::= { o | S }"),
        "Object set 'S' in module 'M' contains itself, at line 4, column 1."
    );
    assert_eq!(
        message("A C ::= { o | B, ... }\nB C ::= { A }"),
        "Object set 'A' in module 'M' contains itself, through 'B', at line 4, column 1."
    );
    assert_eq!(
        message("A C ::= { B }\nB C ::= { D }\nD C ::= { A }"),
        "Object set 'A' in module 'M' contains itself, through 'B' and 'D', at line 4, \
         column 1."
    );
    assert_eq!(
        message("p C ::= { NEXT p ID 2 }"),
        "Object 'p' in module 'M' refers to itself, at line 4, column 1."
    );
    assert_eq!(
        message("p C ::= { NEXT q ID 2 }\nq C ::= { LINKED { o | p } ID 3 }"),
        "Object 'p' in module 'M' refers to itself, through 'q', at line 4, column 1."
    );
    assert_eq!(
        message("p C ::= { NEXT { NEXT { NEXT p ID 1 } ID 1 } ID 2 }"),
        "Object 'p' in module 'M' refers to itself, at line 4, column 1."
    );

    // An object in a set that is in another, which is not a cycle.
    let view = information_objects(&module(&format!(
        "{class}p C ::= {{ LINKED {{ o }} ID 2 }}\nA C ::= {{ o | p }}\nB C ::= {{ A | p, ... }}"
    )))
    .unwrap();

    assert_eq!(names(set(&view, "B")), ["o", "p"]);
}

#[test]
fn sets_in_sets_are_followed_however_many_there_are() {
    // A set in a set, and so on, 2000 deep, and sets that each have the
    // two before them twice, which would be many if they were not
    // followed once each.
    let class = "C ::= CLASS { &id INTEGER } WITH SYNTAX { ID &id }\no C ::= { ID 1 }\n";
    let chain: String = (0..2000)
        .map(|n| format!("S{n} C ::= {{ S{} }}\n", n + 1))
        .collect();
    let doubling: String = (2..200)
        .map(|n| {
            format!(
                "D{n} C ::= {{ D{} | D{} | D{} | D{} }}\n",
                n - 1,
                n - 2,
                n - 1,
                n - 2
            )
        })
        .collect();
    let input = module(&format!(
        "{class}{chain}S2000 C ::= {{ o, ... }}\nD0 C ::= {{ o }}\nD1 C ::= {{ {{ ID 2 }} }}\n{doubling}"
    ));
    let started = std::time::Instant::now();
    let (warnings, view) = std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || (warnings_of(&input), information_objects(&input).unwrap()))
        .unwrap()
        .join()
        .unwrap();

    assert!(warnings.is_empty());
    assert!(started.elapsed() < std::time::Duration::from_secs(20));

    let s0 = set(&view, "S0");

    assert!(s0.is_resolved() && s0.extensible);
    assert_eq!(names(s0), ["o"]);

    let d199 = set(&view, "D199");

    assert!(d199.is_resolved() && !d199.extensible);
    assert_eq!(names(d199), ["-", "o"]);

    // And a cycle as long is an error.
    let cycle: String = (0..300)
        .map(|n| format!("S{n} C ::= {{ S{} }}\n", (n + 1) % 300))
        .collect();

    assert_eq!(
        error_of(&module(&format!("{class}{cycle}"))).message,
        "Object set 'S0' in module 'M' contains itself, through 'S1', 'S2', 'S3', 'S4', 'S5' \
         and 294 more, at line 4, column 1."
    );
}

#[test]
fn objects_in_objects_are_followed_to_a_depth() {
    // Objects in objects beyond the depth the parser reads are not
    // wrong.
    let class = "C ::= CLASS { &next C OPTIONAL, &id INTEGER } \
                 WITH SYNTAX { [NEXT &next] ID &id }\n";
    let nested = "{ NEXT ".repeat(200) + "{ ID 1 }" + &" ID 1 }".repeat(200);
    let input = module(&format!("{class}o C ::= {nested}"));
    let (warnings, view) = std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || (warnings_of(&input), information_objects(&input).unwrap()))
        .unwrap()
        .join()
        .unwrap();

    assert!(warnings.is_empty(), "{warnings:?}");

    // What is beyond is not resolved, as the object is not.
    let o = object(&view, "o");
    let deepest = o.unresolved.last().unwrap();

    assert_eq!(o.unresolved.len(), 1);
    assert!(
        deepest.reason.ends_with("it is nested too deep to be read")
            || deepest
                .reason
                .ends_with("it is nested more than 64 levels deep"),
        "{deepest:?}"
    );
}

#[test]
fn each_warning_tells_what_is_wrong() {
    let classes = "E ::= CLASS { &code INTEGER (0..10) UNIQUE } WITH SYNTAX { CODE &code }\n\
                   F ::= CLASS { &id INTEGER } WITH SYNTAX { ID &id }\n\
                   Color ::= ENUMERATED { red, green }\n\
                   C ::= CLASS { &Type, &flag BOOLEAN DEFAULT FALSE, &color Color OPTIONAL, \
                   &name IA5String OPTIONAL, &null NULL OPTIONAL, &error E OPTIONAL, \
                   &Errors E OPTIONAL, &n INTEGER { one(1) } OPTIONAL } \
                   WITH SYNTAX { TYPE &Type [FLAG &flag] [COLOR &color] [NAME &name] \
                   [NULL &null] [ERROR &error] [ERRORS &Errors] [N &n] }\n\
                   e E ::= { CODE 1 }\nf F ::= { ID 1 }\nFs F ::= { f }\n\
                   blue INTEGER ::= 3\nx INTEGER ::= 1\n";
    let warning_of = |body: &str| {
        let input = module(&format!("{classes}{body}"));
        let mut told = told(&input);

        assert_eq!(told.len(), 1, "{body}: {told:?}");

        let (kind, message) = told.remove(0);

        (kind, message.split(", at line").next().unwrap().to_string())
    };
    let pair = |kind: &str, message: &str| (kind.to_string(), message.to_string());

    for (body, expected) in [
        (
            "o C ::= { TYPE INTEGER FLAG 1 }",
            pair(
                "ValueNotOfType",
                "Setting '&flag' of object 'o' in module 'M' is 1, which is not a value of \
                 BOOLEAN",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER FLAG \"TRUE\" }",
            pair(
                "ValueNotOfType",
                "Setting '&flag' of object 'o' in module 'M' is \"TRUE\", which is not a value \
                 of BOOLEAN",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER COLOR blue }",
            pair(
                "ValueNotOfType",
                "Setting '&color' of object 'o' in module 'M' is 'blue' (3), which is not a \
                 value of ENUMERATED",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER COLOR yellow }",
            pair(
                "ValueNotOfType",
                "Setting '&color' of object 'o' in module 'M' is 'yellow', which is not an item \
                 of its type, ENUMERATED, and names no value",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER NAME TRUE }",
            pair(
                "ValueNotOfType",
                "Setting '&name' of object 'o' in module 'M' is TRUE, which is not a value of \
                 IA5String",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER NULL 0 }",
            pair(
                "ValueNotOfType",
                "Setting '&null' of object 'o' in module 'M' is 0, which is not a value of NULL",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER N two }",
            pair(
                "ValueNotOfType",
                "Setting '&n' of object 'o' in module 'M' is 'two', which names no value of \
                 INTEGER",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER ERROR { CODE 11 } }",
            pair(
                "ValueNotOfType",
                "Setting '&code' of the object of setting '&error' of object 'o' in module 'M' \
                 is 11, which the constraints of its type, INTEGER, do not permit",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER ERROR f }",
            pair(
                "SettingOfWrongKind",
                "Setting '&error' of object 'o' in module 'M' is object 'f', which is of class \
                 'F', not of class 'E'",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER ERROR x }",
            pair(
                "SettingOfWrongKind",
                "Setting '&error' of object 'o' in module 'M' is 'x', which is a value, not an \
                 object",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER ERROR nope }",
            pair(
                "UnknownObject",
                "Setting '&error' of object 'o' in module 'M' is 'nope', which names no object",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER ERRORS { e | f } }",
            pair(
                "SettingOfWrongKind",
                "Setting '&Errors' of object 'o' in module 'M' has 'f', which is an object of \
                 class 'F', not of class 'E'",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER ERRORS { e | Fs } }",
            pair(
                "SettingOfWrongKind",
                "Setting '&Errors' of object 'o' in module 'M' has 'Fs', which is an object set \
                 of class 'F', not of class 'E'",
            ),
        ),
        (
            "o C ::= { &Type 1 }",
            pair(
                "SettingOfWrongKind",
                "Setting '&Type' of object 'o' in module 'M' is a value, where its field takes \
                 a type",
            ),
        ),
        (
            "o C ::= { &Type INTEGER, &flag BOOLEAN }",
            pair(
                "SettingOfWrongKind",
                "Setting '&flag' of object 'o' in module 'M' is a type, where its field takes a \
                 value",
            ),
        ),
        (
            "o C ::= { &Type INTEGER, &other 1 }",
            pair(
                "ObjectNotOfSyntax",
                "Object 'o' in module 'M' gives field '&other', which its class 'C' does not \
                 have",
            ),
        ),
        (
            "o C ::= { FLAG TRUE }",
            pair(
                "ObjectNotOfSyntax",
                "Object 'o' in module 'M' does not follow the syntax of its class 'C'",
            ),
        ),
        (
            "o C ::= { &flag TRUE }",
            pair(
                "MissingSetting",
                "Object 'o' in module 'M' has no setting of field '&Type', which is not \
                 OPTIONAL and has no DEFAULT",
            ),
        ),
        (
            "o C ::= { TYPE M.Missing }",
            pair(
                "UnknownType",
                "Setting '&Type' of object 'o' in module 'M' names type 'Missing' in module \
                 'M', which is not defined or imported",
            ),
        ),
        (
            "S C ::= { e }",
            pair(
                "SettingOfWrongKind",
                "Object set 'S' in module 'M' has 'e', which is an object of class 'E', not of \
                 class 'C'",
            ),
        ),
        (
            "S C ::= { blue }",
            pair(
                "SettingOfWrongKind",
                "Object set 'S' in module 'M' has 'blue', which is a value, not an object or an \
                 object set",
            ),
        ),
        (
            "S NOPE ::= { e }",
            pair(
                "UnknownObjectClass",
                "Object set 'S' in module 'M' is of class 'NOPE', which is not defined or \
                 imported",
            ),
        ),
    ] {
        assert_eq!(warning_of(body), expected, "{body}");
    }
}

#[test]
fn values_are_followed_and_converted_by_the_types_of_their_fields() {
    let input = module(
        "Color ::= ENUMERATED { red, green }\n\
         Small ::= INTEGER (0..10)\n\
         C ::= CLASS { &flag BOOLEAN DEFAULT FALSE, &color Color DEFAULT green, \
         &small Small OPTIONAL, &n INTEGER { one(1) } OPTIONAL, &name UTF8String OPTIONAL, \
         &null NULL OPTIONAL, &id OBJECT IDENTIFIER OPTIONAL } \
         WITH SYNTAX { [FLAG &flag] [COLOR &color] [SMALL &small] [N &n] [NAME &name] \
         [NULL &null] [ID &id] }\n\
         favourite Color ::= red\n\
         ten Small ::= ten2\nten2 INTEGER ::= 10\n\
         base OBJECT IDENTIFIER ::= { 1 2 }\n\
         a C ::= { FLAG TRUE COLOR favourite SMALL ten N one NAME \"FALSE\" NULL NULL ID base }\n\
         b C ::= { }\n\
         c C ::= { ID { 1 2 3 } }",
    );

    assert!(warnings_of(&input).is_empty(), "{:?}", warnings_of(&input));

    let view = information_objects(&input).unwrap();
    let value = |object: &Object, field: &str| match object.setting(field) {
        Some(Setting::Value(value)) => value.clone(),
        other => panic!("{field}: {other:?}"),
    };
    let a = object(&view, "a");

    assert!(a.is_resolved(), "{:?}", a.unresolved);
    assert_eq!(value(a, "&flag"), SettingValue::Boolean(true));
    assert_eq!(
        value(a, "&color"),
        SettingValue::Enumerated("red".to_string())
    );
    assert_eq!(value(a, "&small"), SettingValue::Integer(10));
    assert_eq!(value(a, "&n"), SettingValue::Integer(1));
    assert_eq!(value(a, "&name"), SettingValue::String("FALSE".to_string()));
    assert_eq!(value(a, "&null"), SettingValue::Null);
    assert!(matches!(value(a, "&id"), SettingValue::Other(_)));
    assert!(a.settings.iter().all(|setting| !setting.from_default));

    // The defaults of the class, read as settings are.
    let b = object(&view, "b");

    assert_eq!(value(b, "&flag"), SettingValue::Boolean(false));
    assert_eq!(
        value(b, "&color"),
        SettingValue::Enumerated("green".to_string())
    );
    assert!(b.settings.iter().all(|setting| setting.from_default));
    assert_eq!(b.settings.len(), 2);

    let class = view.class("M", "C").unwrap();

    assert_eq!(
        class.field("&flag").unwrap().default,
        Some(Setting::Value(SettingValue::Boolean(false)))
    );
    assert_eq!(class.field("&small").unwrap().default, None);

    let SettingValue::Other(id) = value(object(&view, "c"), "&id") else {
        panic!()
    };

    assert_eq!(id.to_tree(), serde_json::json!([1, 2, 3]));
}

#[test]
fn what_the_compiler_does_not_support_is_not_resolved_and_not_told() {
    for (body, reason) in [
        (
            "o TYPE-IDENTIFIER ::= { INTEGER IDENTIFIED BY { 1 2 } }",
            "its class 'TYPE-IDENTIFIER' is one of X.681 Annex A, which is not supported",
        ),
        (
            "IMPORTS OTHER FROM Elsewhere;\no OTHER ::= { CODE 1 }",
            "its class 'OTHER' is imported from module 'Elsewhere', which is not given",
        ),
        (
            "IMPORTS T FROM Elsewhere;\nC ::= CLASS { &T }\no C ::= { &T T }",
            "setting '&T': type 'T' is imported from module 'Elsewhere', which is not given",
        ),
        (
            "C ::= CLASS { &id INTEGER }\no C ::= { &id { 1 2 } }",
            "setting '&id': its value is not read",
        ),
    ] {
        let input = module(body);

        assert!(warnings_of(&input).is_empty(), "{body}");

        let view = information_objects(&input).unwrap();

        assert_eq!(reasons(&object(&view, "o").unresolved), [reason], "{body}");
    }

    // Intersections and exclusions.
    let input = module(
        "C ::= CLASS { &id INTEGER }\na C ::= { &id 1 }\nS C ::= { a ^ a }\n\
         T C ::= { a INTERSECTION a, ... }\nU C ::= { a | ALL EXCEPT a }\nV C ::= { a EXCEPT a }",
    );

    assert!(warnings_of(&input).is_empty());

    let view = information_objects(&input).unwrap();

    assert!(object(&view, "a").is_resolved());

    for name in ["S", "T", "U", "V"] {
        let set = set(&view, name);

        assert_eq!(
            reasons(&set.unresolved),
            ["it has EXCEPT, ALL EXCEPT, ^ or INTERSECTION, which are not supported"],
            "{name}"
        );
    }

    assert!(set(&view, "T").extensible);
    assert_eq!(names(set(&view, "U")), ["a"]);
}

#[test]
fn an_object_set_field_of_a_class_that_is_not_found_is_an_error_as_an_object_field_is() {
    for (body, message) in [
        (
            "C ::= CLASS { &Errors NOPE }",
            "Object class 'NOPE' not found in module 'M'.",
        ),
        (
            "C ::= CLASS { &error NOPE }",
            "Type 'NOPE' not found in module 'M'.",
        ),
        (
            "IMPORTS NOPE FROM Elsewhere;\nC ::= CLASS { &Errors NOPE }",
            "Module 'M' cannot import object class 'NOPE' from missing module 'Elsewhere'.",
        ),
        (
            "IMPORTS NOPE FROM Elsewhere;\nC ::= CLASS { &error NOPE }",
            "Module 'M' cannot import type 'NOPE' from missing module 'Elsewhere'.",
        ),
    ] {
        let error = compile(&module(body)).unwrap_err();

        assert_eq!(error.kind, "CompileError");
        assert_eq!(error.message, message, "{body}");
    }
}
