// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The information objects of a specification, resolved
//! (`information_objects()`), and what the compiler tells of them: the
//! warnings of what is wrong in them, and the errors of objects that
//! are in themselves and of values of a UNIQUE field that are not.

use asnkit_compiler::information::{
    InformationObjects, Name, Object, ObjectSet, Setting, SettingValue, TypeSetting, UnresolvedKind,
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
/// INTEGER, objects with the fields of their class, a field given twice,
/// sets in sets, and EXCEPT.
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
op5 OP ::= { ARGUMENT BOOLEAN CODE 5 }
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

/// What the warnings of what the compiler does not read are of, as
/// `Object 'o' in module 'M' is not read`, where there is no warning of
/// another kind.
fn not_read_of(input: &Input) -> Vec<String> {
    let warnings = warnings_of(input);

    assert!(
        warnings.iter().all(|warning| warning.kind == "NotRead"),
        "{warnings:?}"
    );

    warnings
        .iter()
        .map(|warning| warning.message.split(": ").next().unwrap().to_string())
        .collect()
}

fn error_of(input: &Input) -> Error {
    let error = compile(input).unwrap_err();

    // The view fails as the compiler does.
    assert_eq!(information_objects(input).unwrap_err(), error);

    error
}

fn name(module: &str, name: &str) -> Name {
    Name::new(module, name)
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
fn names(view: &InformationObjects, set: &ObjectSet) -> Vec<String> {
    view.objects_of(set)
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
        view.setting(op2, "&Argument"),
        Some(Setting::Unresolved(_))
    ));
    assert_eq!(view.setting(op2, "&code"), Some(&integer(1)));
    assert_eq!(
        reasons(&op2.unresolved),
        ["setting '&Argument': type 'Missing' is not found"]
    );

    let op3 = object(&view, "op3");

    assert!(op3.is_resolved());
    assert_eq!(builtin(view.setting(op3, "&Argument")), "BOOLEAN");
    assert_eq!(view.setting(op3, "&code"), Some(&integer(1)));

    let op4 = object(&view, "op4");

    assert_eq!(op4.class, name("M", "NOPE"));
    assert_eq!(reasons(&op4.unresolved), ["its class 'NOPE' is not found"]);

    // The set has the objects that are, and tells of what is not.
    let set = set(&view, "Set");

    assert_eq!(names(&view, set), ["op1", "op3"]);
    assert!(set.extensible);
    assert!(!view[set.objects[0]].is_resolved() && view[set.objects[1]].is_resolved());
    assert_eq!(
        reasons(&set.unresolved),
        [
            "'op1' is not resolved",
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

    assert_eq!(names(&view, set(&view, "S")), ["a"]);

    // A value that is not resolved is not compared.
    assert!(
        compile(&module(&format!(
            "IMPORTS nope FROM Missing;\n{class}a E ::= {{ CODE 1 }}\nS E ::= {{ a | {{ CODE nope }} }}"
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
                "ObjectNotOfSyntax",
                "Object 'op9' in module 'M' does not follow the syntax of its class 'OP', at \
                 line 15, column 1."
            ),
            (
                "NotRead",
                "Object set 'Ops3' in module 'M' is not read: it has EXCEPT, ALL EXCEPT, ^, \
                 INTERSECTION, objects of objects or a set given actual parameters, which are \
                 not supported; those members are not followed, and its UNIQUE fields are \
                 checked among its other objects only, at line 19, column 1."
            ),
            (
                "NotRead",
                "Object set 'Ops4' in module 'M' is not read: it has EXCEPT, ALL EXCEPT, ^, \
                 INTERSECTION, objects of objects or a set given actual parameters, which are \
                 not supported; those members are not followed, and its UNIQUE fields are \
                 checked among its other objects only, at line 20, column 1."
            ),
        ]
        .map(|(kind, message)| (kind.to_string(), message.to_string()))
    );

    let view = information_objects(&input).unwrap();
    let e1 = object(&view, "e1");

    assert!(e1.is_resolved());
    assert_eq!(builtin(view.setting(e1, "&Parameter")), "INTEGER");
    assert_eq!(view.setting(e1, "&code"), Some(&integer(1)));

    // An object by name, and one written in place, which is e1 again.
    let Some(Setting::Object(error)) = view.setting(object(&view, "op1"), "&error") else {
        panic!()
    };

    assert_eq!(view[*error], *e1);

    let op2 = object(&view, "op2");
    let Some(Setting::Object(error)) = view.setting(op2, "&error") else {
        panic!()
    };
    let error = &view[*error];

    assert!(op2.is_resolved());
    assert_eq!(error.name, None);
    assert_eq!(error.class, name("M", "ERR"));
    assert_eq!(error.settings, e1.settings);
    assert_eq!(view.setting(op2, "&code"), Some(&integer(2)));

    // A value of a SEQUENCE is read with the type of the field, with the
    // syntax of the class or with its fields.
    for op in ["op3", "op7"] {
        let op = object(&view, op);
        let Some(Setting::Value(SettingValue::Other(value))) = view.setting(op, "&seq") else {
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
    assert_eq!(
        view.setting(object(&view, "op4"), "&code"),
        Some(&integer(70000))
    );

    // A text for an INTEGER is refused.
    assert_eq!(
        error_of(&string(&SETTINGS.replace(
            "ARGUMENT BOOLEAN CODE 5 }",
            "ARGUMENT BOOLEAN CODE \"x\" }"
        )))
        .message,
        "Setting '&code' of object 'op5' in module 'M' is \"x\", which is not a value of \
         INTEGER, at line 11, column 1."
    );

    // With the fields of the class, the same as with its syntax.
    assert_eq!(object(&view, "op6").settings, object(&view, "op8").settings);
    assert!(object(&view, "op9").settings.is_empty());

    let opa = object(&view, "opa");

    assert_eq!(builtin(view.setting(opa, "&Argument")), "SEQUENCE");
    assert_eq!(view.setting(opa, "&code"), Some(&integer(-5)));

    // op8 and the object written like it are one; op9 is after the
    // extension marker.
    let ops = set(&view, "Ops");

    assert_eq!(names(&view, ops), ["op8", "op9"]);
    assert!(ops.extensible);
    assert_eq!(reasons(&ops.unresolved), ["'op9' is not resolved"]);

    let ops2 = set(&view, "Ops2");

    assert_eq!(names(&view, ops2), ["op8", "op9", "op3"]);
    assert!(ops2.extensible);
    assert!(!ops2.is_resolved());

    for name in ["Ops3", "Ops4"] {
        let ops = set(&view, name);

        assert!(ops.objects.is_empty());
        assert_eq!(
            reasons(&ops.unresolved),
            [
                "it has EXCEPT, ALL EXCEPT, ^, INTERSECTION, objects of objects or a set given actual \
             parameters, which are not supported"
            ]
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
        assert_eq!(reference(view.setting(object(&view, op), "&Argument")), &t);
    }

    // A value by reference.
    assert_eq!(
        view.setting(object(&view, "op3"), "&code"),
        Some(&integer(5))
    );

    let Some(Setting::Type(op2)) = view.setting(object(&view, "op2"), "&Argument") else {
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

    assert_eq!(reference(view.setting(op4, "&Argument")), &t);
    assert_eq!(builtin(view.setting(op4, "&Result")), "OP.&Result");

    let Some(Setting::Type(op7)) = view.setting(object(&view, "op7"), "&Argument") else {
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
        view.setting(op5, "&path"),
        Some(&Setting::Value(SettingValue::String("a/b".to_string())))
    );
    assert_eq!(view.setting(object(&view, "op6"), "&path"), None);

    let svc2 = set(&view, "Svc2");

    assert!(svc2.is_resolved());
    assert!(!svc2.extensible);
    assert_eq!(names(&view, svc2), ["op1", "op2", "op3", "op4", "op7"]);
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

    assert_eq!(names(&view, set(&view, "B")), ["o", "p"]);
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
        .stack_size(2 << 20)
        .spawn(move || (warnings_of(&input), information_objects(&input).unwrap()))
        .unwrap()
        .join()
        .unwrap();

    assert!(warnings.is_empty());
    assert!(started.elapsed() < std::time::Duration::from_secs(20));

    let s0 = set(&view, "S0");

    assert!(s0.is_resolved() && s0.extensible);
    assert_eq!(names(&view, s0), ["o"]);

    let d199 = set(&view, "D199");

    assert!(d199.is_resolved() && !d199.extensible);
    assert_eq!(names(&view, d199), ["-", "o"]);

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
    // wrong, but meet a limit of the compiler, which it tells.
    let class = "C ::= CLASS { &next C OPTIONAL, &id INTEGER } \
                 WITH SYNTAX { [NEXT &next] ID &id }\n";
    let nested = "{ NEXT ".repeat(200) + "{ ID 1 }" + &" ID 1 }".repeat(200);
    let input = module(&format!("{class}o C ::= {nested}"));
    let (warnings, view) = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || (warnings_of(&input), information_objects(&input).unwrap()))
        .unwrap()
        .join()
        .unwrap();

    let kinds: Vec<&str> = warnings.iter().map(|w| w.kind.as_str()).collect();

    assert_eq!(kinds, ["LimitReached", "LimitReached"], "{warnings:?}");
    assert_eq!(
        warnings[0].message,
        "Something in object 'o' in module 'M' meets a limit of the compiler: types, values and \
         objects are read nested 64 levels deep at most; it, or what is in it, is nested more \
         than 64 levels deep, and is not read or checked, at line 3, column 1."
    );
    assert_eq!(
        warnings[1].message,
        "Object 'o' in module 'M' meets a limit of the compiler: objects in objects, and types \
         that are compared, are followed 64 levels deep at most; it has objects in it more than \
         64 levels deep, which are not followed and not checked, at line 3, column 1."
    );

    // What is beyond is not resolved, as the object is not: each object
    // tells that the one in it is not, down to the deepest.
    let mut object = object(&view, "o");

    while let Some(Setting::Object(inner)) = view.setting(object, "&next") {
        assert_eq!(
            reasons(&object.unresolved),
            ["setting '&next': the object in it is not resolved"]
        );
        object = &view[*inner];
    }

    let deepest = object.unresolved.last().unwrap();

    assert_eq!(object.unresolved.len(), 1, "{:?}", object.unresolved);
    assert!(
        deepest.reason.ends_with("it is nested too deep to be read")
            || deepest.reason
                == "it has objects in it more than 64 levels deep, which are not followed",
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

        // A value that is not of its type is refused.
        if let Err(error) = compile(&input) {
            let message = error.message.split(", at line").next().unwrap().to_string();

            return (error.kind, message);
        }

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
                "CompileError",
                "Setting '&flag' of object 'o' in module 'M' is 1, which is not a value of \
                 BOOLEAN",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER FLAG \"TRUE\" }",
            pair(
                "CompileError",
                "Setting '&flag' of object 'o' in module 'M' is \"TRUE\", which is not a value \
                 of BOOLEAN",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER COLOR blue }",
            pair(
                "CompileError",
                "Setting '&color' of object 'o' in module 'M' is 'blue' (3), which is a value of \
                 INTEGER, not of 'Color' (ENUMERATED)",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER COLOR yellow }",
            pair(
                "CompileError",
                "Setting '&color' of object 'o' in module 'M' is 'yellow', which is not an item \
                 of 'Color' (ENUMERATED), and names no value",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER NAME TRUE }",
            pair(
                "CompileError",
                "Setting '&name' of object 'o' in module 'M' is TRUE, which is not a value of \
                 IA5String",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER NULL 0 }",
            pair(
                "CompileError",
                "Setting '&null' of object 'o' in module 'M' is 0, which is not a value of NULL",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER N two }",
            pair(
                "CompileError",
                "Setting '&n' of object 'o' in module 'M' is 'two', which is not a named number \
                 of INTEGER, and names no value",
            ),
        ),
        (
            "o C ::= { TYPE INTEGER ERROR { CODE 11 } }",
            pair(
                "CompileError",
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
    let value = |object: &Object, field: &str| match view.setting(object, field) {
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
    assert!(view.settings(a).all(|setting| !setting.from_default));

    // The defaults of the class, read as settings are.
    let b = object(&view, "b");

    assert_eq!(value(b, "&flag"), SettingValue::Boolean(false));
    assert_eq!(
        value(b, "&color"),
        SettingValue::Enumerated("green".to_string())
    );
    // Held once, by the class, which the object takes.
    assert!(b.settings.is_empty());
    assert!(view.settings(b).all(|setting| setting.from_default));
    assert_eq!(view.settings(b).count(), 2);
    assert!(view.takes_default(b, "&flag"));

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

/// A value by reference is judged by the type of the value it names: a
/// value of a type with named numbers, given by one of them, is a value
/// of an INTEGER with none, which was told as no value of it.
#[test]
fn a_value_by_reference_is_judged_by_the_type_of_the_value_it_names() {
    let input = module(
        "C ::= CLASS { &id INTEGER UNIQUE, &n INTEGER OPTIONAL, &t T OPTIONAL }\n\
         T ::= INTEGER { six(6) }\n\
         vsix T ::= six\n\
         n1 C ::= { &id 1, &n vsix }\n\
         n2 C ::= { &id 2, &t six }\n\
         n3 C ::= { &id 3, &t vsix }\n\
         n4 C ::= { &id vsix }",
    );

    assert!(warnings_of(&input).is_empty(), "{:?}", warnings_of(&input));

    let view = information_objects(&input).unwrap();

    for (name, field) in [("n1", "&n"), ("n2", "&t"), ("n3", "&t"), ("n4", "&id")] {
        let object = object(&view, name);

        assert!(object.is_resolved(), "{name}: {:?}", object.unresolved);
        assert_eq!(view.setting(object, field), Some(&integer(6)), "{name}");
    }

    // A value of another kind is not one, however it is named.
    assert_eq!(
        error_of(&module(
            "C ::= CLASS { &id INTEGER }\nyes BOOLEAN ::= TRUE\no C ::= { &id yes }"
        ))
        .message,
        "Setting '&id' of object 'o' in module 'M' is 'yes' (TRUE), which is a value of BOOLEAN, \
         not of INTEGER, at line 4, column 1."
    );
}

/// An object given as an actual parameter of a parameterized type,
/// alone or in a set, that the compiler does not read with its class,
/// was left as its text, and nothing was told. It is told as not read,
/// once for each type assignment.
#[test]
fn an_object_given_to_a_type_that_is_not_read_is_told() {
    let input = module(
        "C ::= CLASS { &id INTEGER UNIQUE, &T OPTIONAL } WITH SYNTAX { ID &id [TYPE &T] }\n\
         o C ::= { ID 1 TYPE INTEGER }\n\
         P {C:obj} ::= SEQUENCE { a INTEGER }\n\
         PS {C:Set} ::= SEQUENCE { a INTEGER }\n\
         Q ::= P { { ID 2 TYPE INSTANCE OF X } }\n\
         R ::= SEQUENCE { a P { o }, b PS { { o | { ID 3 TYPE INSTANCE OF X } } }, \
         c SEQUENCE OF P { { ID 4 TYPE INSTANCE OF X } } }",
    );

    assert_eq!(
        told(&input),
        [
            (
                "NotRead",
                "Actual parameter 1 of 'P' in type 'Q' in module 'M' is not read: it has an \
                 object that the compiler does not read with its class; the object is not \
                 checked, nor what the type is made of it, at line 6, column 1."
            ),
            (
                "NotRead",
                "Actual parameter 1 of 'PS' in type 'R' in module 'M' is not read: it has an \
                 object that the compiler does not read with its class; the object is not \
                 checked, nor what the type is made of it, at line 7, column 1. One more thing \
                 in it is not read, which is not told."
            ),
        ]
        .map(|(kind, message)| (kind.to_string(), message.to_string()))
    );

    // An object the parser reads is not told of.
    assert!(
        warnings_of(&module(
            "C ::= CLASS { &id INTEGER UNIQUE } WITH SYNTAX { ID &id }\n\
         P {C:obj} ::= SEQUENCE { a INTEGER }\nQ ::= P { { ID 2 } }"
        ))
        .is_empty()
    );
}

#[test]
fn what_the_compiler_does_not_support_is_not_resolved_and_told_once() {
    let cases: Vec<(&str, &str, &[&str])> = vec![
        (
            "o TYPE-IDENTIFIER ::= { INTEGER IDENTIFIED BY { 1 2 } }",
            "its class 'TYPE-IDENTIFIER' is one of X.681 Annex A, which is not supported",
            &["Object 'o' in module 'M' is not read"],
        ),
        (
            "IMPORTS OTHER FROM Elsewhere;\no OTHER ::= { CODE 1 }",
            "its class 'OTHER' is imported from module 'Elsewhere', which is not given",
            &["Object 'o' in module 'M' is not read"],
        ),
        (
            "IMPORTS T FROM Elsewhere;\nC ::= CLASS { &T }\no C ::= { &T T }",
            "setting '&T': type 'T' is imported from module 'Elsewhere', which is not given",
            &["Setting '&T' of object 'o' in module 'M' is not read"],
        ),
        // Parameterized classes and objects, and objects of them, whose
        // names may be dummy parameters (X.683 8).
        (
            "PC {T} ::= CLASS { &id INTEGER, &Type DEFAULT T } WITH SYNTAX { ID &id [TYPE &Type] }\n\
             T ::= INTEGER\no PC {BOOLEAN} ::= { ID 1 }",
            "its class 'PC' is given with actual parameters, which is not supported",
            &[
                "Class 'PC' in module 'M' is not read",
                "Object 'o' in module 'M' is not read",
            ],
        ),
        (
            "PC {T} ::= CLASS { &id INTEGER, &Type DEFAULT T } WITH SYNTAX { ID &id [TYPE &Type] }\n\
             o PC ::= { ID 1 }",
            "its class 'PC' is parameterized, which is not supported",
            &[
                "Class 'PC' in module 'M' is not read",
                "Object 'o' in module 'M' is not read",
            ],
        ),
        (
            "C ::= CLASS { &id INTEGER, &Type OPTIONAL } WITH SYNTAX { ID &id [TYPE &Type] }\n\
             o {INTEGER: x, T} C ::= { ID x TYPE T }",
            "it is parameterized, which is not supported",
            &["Object 'o' in module 'M' is not read"],
        ),
        (
            "C ::= CLASS { &id INTEGER, &next C OPTIONAL } WITH SYNTAX { ID &id [NEXT &next] }\n\
             o {C: p} C ::= { ID 1 NEXT p }\np C ::= { ID 2 NEXT o }",
            "it is parameterized, which is not supported",
            &["Object 'o' in module 'M' is not read"],
        ),
    ];

    for (body, reason, told) in cases {
        let input = module(body);

        // Told once, of the object, and of its class too if that is
        // parameterized.
        assert_eq!(not_read_of(&input), *told, "{body}");

        let view = information_objects(&input).unwrap();

        assert_eq!(reasons(&object(&view, "o").unresolved), [reason], "{body}");
    }

    // A parameterized class, set and object, and what uses them.
    let input = module(
        "PC {T} ::= CLASS { &id INTEGER, &Type DEFAULT T } WITH SYNTAX { ID &id [TYPE &Type] }\n\
         C ::= CLASS { &id INTEGER UNIQUE, &Type OPTIONAL, &p PC OPTIONAL } \
         WITH SYNTAX { ID &id [TYPE &Type] [P &p] }\n\
         P {INTEGER: x, T} C ::= { { ID x TYPE T } }\nq {INTEGER: x, T} C ::= { ID x TYPE T }\n\
         a C ::= { ID 1 P { ID 2 } }\nUses C ::= { q | a }",
    );

    // Each once, and not what has them, as Uses.
    assert_eq!(
        not_read_of(&input),
        [
            "Class 'PC' in module 'M' is not read",
            "Object 'q' in module 'M' is not read",
            "The object of setting '&p' of object 'a' in module 'M' is not read",
            "Object set 'P' in module 'M' is not read",
        ]
    );

    let view = information_objects(&input).unwrap();
    let class = view.class("M", "PC").unwrap();

    assert_eq!(
        reasons(&class.unresolved),
        ["it is parameterized, which is not supported"]
    );
    assert!(matches!(
        class.field("&Type").unwrap().default,
        Some(Setting::Unresolved(_))
    ));
    assert_eq!(
        reasons(&set(&view, "P").unresolved),
        ["it is parameterized, which is not supported"]
    );
    assert_eq!(
        reasons(&object(&view, "a").unresolved),
        ["setting '&p': the object in it is not resolved"]
    );
    assert_eq!(
        reasons(&set(&view, "Uses").unresolved),
        ["'q' is not resolved", "'a' is not resolved"]
    );

    // Intersections and exclusions.
    let input = module(
        "C ::= CLASS { &id INTEGER }\na C ::= { &id 1 }\nS C ::= { a ^ a }\n\
         T C ::= { a INTERSECTION a, ... }\nU C ::= { a | ALL EXCEPT a }\nV C ::= { a EXCEPT a }",
    );

    assert_eq!(
        not_read_of(&input),
        ["S", "T", "U", "V"].map(|name| format!("Object set '{name}' in module 'M' is not read"))
    );

    let view = information_objects(&input).unwrap();

    assert!(object(&view, "a").is_resolved());

    for name in ["S", "T", "U", "V"] {
        let set = set(&view, name);

        assert_eq!(
            reasons(&set.unresolved),
            [
                "it has EXCEPT, ALL EXCEPT, ^, INTERSECTION, objects of objects or a set given actual \
             parameters, which are not supported"
            ],
            "{name}"
        );
    }

    assert!(set(&view, "T").extensible);
    assert_eq!(names(&view, set(&view, "U")), ["a"]);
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

/// Runs `f` on a thread with a stack as large as that of the main thread
/// of a program, as the tests run on smaller ones.
fn on_large_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn an_object_named_twice_is_held_once() {
    // Objects that each name the one before them twice, and classes whose
    // defaults each name those of the next twice: were each copied where
    // it is named, there would be two to the power of the depth of them,
    // a few thousand, which the number of objects tells.
    let depth = 12;
    let diamond: String = (1..=depth)
        .map(|n| format!("o{n} C ::= {{ &id {n}, &a o{}, &b o{} }}\n", n - 1, n - 1))
        .collect();
    let defaults: String = (0..depth)
        .map(|n| {
            format!(
                "D{n} ::= CLASS {{ &id INTEGER DEFAULT {n}, &a D{} DEFAULT {{ }}, &b D{} DEFAULT {{ }} }}\n",
                n + 1,
                n + 1
            )
        })
        .collect();
    let input = module(&format!(
        "C ::= CLASS {{ &id INTEGER, &a C OPTIONAL, &b C OPTIONAL }}\no0 C ::= {{ &id 0 }}\n\
         {diamond}{defaults}D{depth} ::= CLASS {{ &id INTEGER DEFAULT 0 }}\nd D0 ::= {{ }}"
    ));
    let view = information_objects(&input).unwrap();

    assert!(warnings_of(&input).is_empty());

    // One object for each written, and one for the default of each field
    // of an object field.
    assert_eq!(view.objects.len(), 1 + depth + 1 + 2 * depth);

    let top = object(&view, &format!("o{depth}"));
    let (Some(Setting::Object(a)), Some(Setting::Object(b))) =
        (view.setting(top, "&a"), view.setting(top, "&b"))
    else {
        panic!("{top:?}")
    };

    assert_eq!(a, b);
    assert_eq!(view[*a].name, Some(name("M", &format!("o{}", depth - 1))));
    assert!(top.is_resolved());

    let d = object(&view, "d");

    assert!(d.is_resolved(), "{:?}", d.unresolved);

    let (Some(Setting::Object(a)), Some(Setting::Object(b))) =
        (view.setting(d, "&a"), view.setting(d, "&b"))
    else {
        panic!("{d:?}")
    };

    assert_ne!(a, b);
    assert_eq!(view.setting(&view[*a], "&a"), view.setting(&view[*b], "&a"));
}

#[test]
fn objects_named_in_objects_are_followed_to_a_depth() {
    // A chain of objects by name, each in the next, as deep as objects
    // written in place may be.
    let chain: String = (1..300)
        .map(|n| format!("o{n} C ::= {{ &id {n}, &next o{} }}\n", n - 1))
        .collect();
    let input = module(&format!(
        "C ::= CLASS {{ &id INTEGER, &next C OPTIONAL }}\no0 C ::= {{ &id 0 }}\n{chain}"
    ));
    let view = on_large_stack(move || information_objects(&input).unwrap());

    assert!(object(&view, "o63").is_resolved());

    // o64 is 65 deep: what it names is left out, and those after it name
    // an object that is not resolved.
    let o64 = object(&view, "o64");

    assert_eq!(
        reasons(&o64.unresolved),
        ["it has objects in it more than 64 levels deep, which are not followed"]
    );
    assert!(matches!(
        view.setting(o64, "&next"),
        Some(Setting::Unresolved(_))
    ));
    assert_eq!(
        reasons(&object(&view, "o65").unresolved),
        ["setting '&next': object 'o64' is not resolved"]
    );
    assert!(!object(&view, "o299").is_resolved());
}

#[test]
fn the_objects_of_all_sets_are_followed_to_a_limit() {
    // A set of 20 000 objects, and sets that each have it and one more:
    // more than 2 to the power of 20 objects in all.
    let objects: Vec<String> = (0..20_000).map(|n| format!("{{ &id {n} }}")).collect();
    let sets: String = (1..=60)
        .map(|n| format!("S{n} C ::= {{ S0 | {{ &id {} }} }}\n", 100_000 + n))
        .collect();
    let input = module(&format!(
        "C ::= CLASS {{ &id INTEGER UNIQUE }}\nS0 C ::= {{ {} }}\n{sets}Dup C ::= {{ S60 | {{ &id 1 }} }}",
        objects.join(" | ")
    ));
    let (warnings, view) =
        on_large_stack(move || (warnings_of(&input), information_objects(&input).unwrap()));

    // Each set past the limit is told, the first five of them, and how
    // many more there are.
    let messages: Vec<&str> = warnings
        .iter()
        .map(|warning| warning.message.split(", at line").next().unwrap())
        .collect();

    assert!(
        warnings
            .iter()
            .all(|warning| warning.kind == "LimitReached")
    );
    assert_eq!(messages.len(), 6, "{messages:?}");
    assert!(messages[0].ends_with(
        "meets a limit of the compiler: the object sets of a specification have 1048576 \
         objects at most, in all, with those of the sets in them; it does not have all its \
         objects, and its UNIQUE fields are not checked"
    ));
    assert!(messages[5].contains(
        " more objects and object sets meet a limit of the compiler, \
         which are not told: the object sets of a specification have 1048576 objects"
    ));
    assert!(set(&view, "S1").is_resolved());
    assert_eq!(set(&view, "S1").objects.len(), 20_001);

    // The sets past the limit have what they had, and are not resolved;
    // that the last has an object with the same &id as one of S0 is not
    // checked, as the warnings tell.
    let last = set(&view, "S60");

    assert!(!last.is_resolved());
    assert_eq!(
        reasons(&last.unresolved).last().unwrap(),
        &"the object sets of the specification have more than 1048576 objects in all, which \
          are not followed"
    );
    assert!(!set(&view, "Dup").is_resolved());
}

#[test]
fn values_of_a_unique_field_are_the_same_only_if_surely_so() {
    // The same names of values in two modules, which are different
    // values.
    let oids = |b: &str| {
        string(&format!(
            "A DEFINITIONS ::= BEGIN\nIMPORTS b FROM B;\n\
             C ::= CLASS {{ &id OBJECT IDENTIFIER UNIQUE, &Type }} WITH SYNTAX {{ ID &id TYPE &Type }}\n\
             id-base OBJECT IDENTIFIER ::= {{ 1 2 }}\n\
             a C ::= {{ ID {{ id-base 1 }} TYPE INTEGER }}\nSet C ::= {{ a | b }}\nEND\n\
             B DEFINITIONS ::= BEGIN\nIMPORTS C FROM A;\nid-base OBJECT IDENTIFIER ::= {b}\n\
             b C ::= {{ ID {{ id-base 1 }} TYPE BOOLEAN }}\nEND\n"
        ))
    };
    let view = information_objects(&oids("{ 1 3 }")).unwrap();

    assert_eq!(names(&view, set(&view, "Set")), ["a", "b"]);

    // The same values, told as they are written.
    assert_eq!(
        error_of(&oids("{ iso 2 }")).message,
        "Object set 'Set' in module 'A' has objects 'a' and 'b' with the same value { 1 2 1 } \
         of field '&id', which is UNIQUE, at line 6, column 1."
    );

    // Arcs of any size are compared whole, as a UUID one (X.667), which
    // was not compared, and two objects with the same value were taken.
    let uuid = |id: &str| {
        module(&format!(
            "C ::= CLASS {{ &id OBJECT IDENTIFIER UNIQUE, &Type }} WITH SYNTAX {{ ID &id TYPE &Type }}\n\
             a C ::= {{ ID {{ 2 25 329800735698586629295641978511506172918 }} TYPE INTEGER }}\n\
             b C ::= {{ ID {{ 2 25 {id} }} TYPE BOOLEAN }}\nS C ::= {{ a | b }}"
        ))
    };

    assert!(
        error_of(&uuid("329800735698586629295641978511506172918"))
            .message
            .starts_with(
                "Object set 'S' in module 'M' has objects 'a' and 'b' with the same value"
            )
    );
    assert!(compile(&uuid("329800735698586629295641978511506172919")).is_ok());

    // A first arc that names nothing is not one of an OBJECT IDENTIFIER
    // (X.680 32.7), and is no longer taken for a value not resolved.
    assert!(
        error_of(&oids("{ nowhere 2 }"))
            .message
            .starts_with("Value 'id-base' in module 'B' is { nowhere 2 }, which has 'nowhere'")
    );
}

#[test]
fn objects_are_the_same_only_if_surely_so() {
    // The same text of a type, in two modules where its names are other
    // types: two objects, which have the same value of a UNIQUE field.
    let input = string(
        "A DEFINITIONS ::= BEGIN\nIMPORTS b FROM B;\n\
         C ::= CLASS { &id INTEGER UNIQUE, &Type } WITH SYNTAX { ID &id TYPE &Type }\n\
         T ::= INTEGER\na C ::= { ID 1 TYPE SEQUENCE { x T } }\nSet C ::= { a | b }\nEND\n\
         B DEFINITIONS ::= BEGIN\nIMPORTS C FROM A;\nT ::= BOOLEAN\n\
         b C ::= { ID 1 TYPE SEQUENCE { x T } }\nEND\n",
    );

    assert_eq!(
        error_of(&input).message,
        "Object set 'Set' in module 'A' has objects 'a' and 'b' with the same value 1 of field \
         '&id', which is UNIQUE, at line 6, column 1."
    );

    let class = "C ::= CLASS { &id INTEGER UNIQUE, &Type } WITH SYNTAX { ID &id TYPE &Type }\n\
                 T1 ::= INTEGER\nT2 ::= INTEGER\n";
    let view = information_objects(&module(&format!(
        "{class}a C ::= {{ ID 1 TYPE INTEGER }}\nb C ::= {{ ID 1 TYPE INTEGER }}\n\
         c C ::= {{ ID 2 TYPE SEQUENCE {{ x T1 }} }}\nd C ::= {{ ID 2 TYPE T1 }}\n\
         e C ::= {{ ID 2 TYPE T2 }}\n\
         Same C ::= {{ a | b | {{ ID 1 TYPE INTEGER }} }}\nWritten C ::= {{ c | {{ ID 2 TYPE SEQUENCE {{ x T1 }} }} }}\n\
         Unknown C ::= {{ d | e }}"
    )))
    .unwrap();

    // Objects that are surely the same are one; T1 and T2 may be the same
    // type or not, and the objects that have them are two, and not an
    // error.
    assert_eq!(names(&view, set(&view, "Same")), ["a"]);
    assert_eq!(names(&view, set(&view, "Written")), ["c"]);
    assert_eq!(names(&view, set(&view, "Unknown")), ["d", "e"]);

    // Surely different: types of other kinds, members of other names.
    for (a, b) in [
        ("INTEGER", "BOOLEAN"),
        ("SEQUENCE { x INTEGER }", "SEQUENCE { y INTEGER }"),
        (
            "SEQUENCE { x INTEGER }",
            "SEQUENCE { x INTEGER, y INTEGER }",
        ),
        ("SEQUENCE OF T1", "SEQUENCE OF BOOLEAN"),
        ("ENUMERATED { a, b }", "ENUMERATED { a, c }"),
    ] {
        let error = error_of(&module(&format!(
            "{class}a C ::= {{ ID 1 TYPE {a} }}\nb C ::= {{ ID 1 TYPE {b} }}\nS C ::= {{ a | b }}"
        )));

        assert!(error.message.contains("has objects 'a' and 'b'"), "{a} {b}");
    }
}

/// Objects in a set, and a chain of sets: each name was looked up by
/// scanning all the assignments, in time that grew with the square of
/// their number. Four times the names take four times the time, or a
/// little more, and not sixteen: the fastest of three runs of each is
/// taken, so that other work on the machine does not count.
#[test]
fn names_are_looked_up_in_time_that_does_not_grow_with_their_number() {
    let time = |count: usize| {
        let objects: String = (0..count)
            .map(|n| format!("o{n} C ::= {{ &id {n} }}\n"))
            .collect();
        let all: Vec<String> = (0..count).map(|n| format!("o{n}")).collect();
        let chain: String = (1..count)
            .map(|n| format!("S{n} C ::= {{ S{} }}\n", n - 1))
            .collect();
        let input = module(&format!(
            "C ::= CLASS {{ &id INTEGER UNIQUE }}\n{objects}All C ::= {{ {} }}\nS0 C ::= {{ o0 }}\n{chain}",
            all.join(" | ")
        ));
        let mut times = Vec::new();

        for _ in 0..3 {
            let input = input.clone();
            let started = std::time::Instant::now();
            let view = on_large_stack(move || information_objects(&input).unwrap());

            times.push(started.elapsed());
            assert_eq!(set(&view, "All").objects.len(), count);
            assert_eq!(names(&view, set(&view, &format!("S{}", count - 1))), ["o0"]);
        }

        times.into_iter().min().unwrap()
    };
    let (small, large) = (time(5000), time(20_000));

    assert!(
        large < small * 9,
        "{small:?} for 5000 names, {large:?} for 20 000"
    );
}

#[test]
fn names_are_found_through_a_chain_of_imports() {
    // A imports from B what B imports from C: a class, an object, a set,
    // a type and a value, which the compiler (for U), the reading of
    // objects (for the syntax of K) and the view find.
    let input = string(
        "A DEFINITIONS ::= BEGIN\nIMPORTS K, k, Ks, T, v FROM B;\n\
         U ::= SEQUENCE { t T }\na K ::= { ID v TYPE T NEXT k }\nAs K ::= { Ks | a }\nEND\n\
         B DEFINITIONS ::= BEGIN\nIMPORTS K, k, Ks, T, v FROM C;\nEND\n\
         C DEFINITIONS ::= BEGIN\n\
         K ::= CLASS { &id INTEGER UNIQUE, &Type OPTIONAL, &next K OPTIONAL } \
         WITH SYNTAX { ID &id [TYPE &Type] [NEXT &next] }\n\
         T ::= BOOLEAN\nv INTEGER ::= 7\nk K ::= { ID 1 }\nKs K ::= { k }\nEND\n",
    );

    assert!(warnings_of(&input).is_empty(), "{:?}", warnings_of(&input));
    assert!(compile(&input).is_ok());

    let view = information_objects(&input).unwrap();
    let a = view.object("A", "a").unwrap();

    assert!(a.is_resolved(), "{:?}", a.unresolved);
    assert_eq!(a.class, name("C", "K"));
    assert_eq!(view.setting(a, "&id"), Some(&integer(7)));
    assert_eq!(reference(view.setting(a, "&Type")), &name("C", "T"));
    assert!(
        matches!(view.setting(a, "&next"), Some(Setting::Object(k)) if view[*k].name == Some(name("C", "k")))
    );
    assert_eq!(
        names(&view, view.object_set("A", "As").unwrap()),
        ["k", "a"]
    );
}

#[test]
fn settings_the_compiler_does_not_read_are_not_resolved_and_told() {
    // Information from objects (X.681 15), INSTANCE OF, EMBEDDED PDV and
    // a selection type, in objects that follow the syntax of their class.
    // A type nested deeper than the parser reads meets a limit of the
    // compiler, which it tells (tests/limits.rs).
    let input = module(
        "IMPORTS EXT FROM Other;\n\
         ERR ::= CLASS { &code INTEGER, &Param OPTIONAL } WITH SYNTAX { CODE &code [PARAM &Param] }\n\
         OP ::= CLASS { &code INTEGER, &Arg OPTIONAL, &err ERR OPTIONAL } \
         WITH SYNTAX { CODE &code [ARG &Arg] [ERR &err] }\n\
         Ch ::= CHOICE { a INTEGER, b BOOLEAN }\n\
         e1 ERR ::= { CODE 1 }\ne2 ERR ::= { CODE 2 PARAM INTEGER }\n\
         o1 OP ::= { CODE 1 ARG e2.&Param }\no2 OP ::= { CODE e1.&code }\n\
         o3 OP ::= { CODE 3 ARG INSTANCE OF EXT }\no4 OP ::= { CODE 4 ARG EMBEDDED PDV }\n\
         o5 OP ::= { CODE 5 ARG a < Ch }\n\
         o7 OP ::= { &code 7, &Arg e2.&Param }\no8 OP ::= { CODE 8 ERR e2.&next }",
    );
    let (warnings, view) =
        on_large_stack(move || (warnings_of(&input), information_objects(&input).unwrap()));
    let told: Vec<&str> = warnings
        .iter()
        .map(|warning| {
            assert_eq!(warning.kind, "NotRead", "{warning:?}");

            warning.message.split(": ").next().unwrap()
        })
        .collect();

    // Each told once, as what the compiler does not read.
    assert_eq!(
        told,
        ["o1", "o2", "o3", "o4", "o5", "o7", "o8"].map(|name| {
            let field = match name {
                "o2" => "&code",
                "o8" => "&err",
                _ => "&Arg",
            };

            format!("Setting '{field}' of object '{name}' in module 'M' is not read")
        })
    );

    for (name, field) in [
        ("o1", "&Arg"),
        ("o2", "&code"),
        ("o3", "&Arg"),
        ("o4", "&Arg"),
        ("o5", "&Arg"),
        ("o7", "&Arg"),
        ("o8", "&err"),
    ] {
        let object = object(&view, name);

        assert!(
            matches!(view.setting(object, field), Some(Setting::Unresolved(_))),
            "{name}: {object:?}"
        );
        assert_eq!(
            object.unresolved.len(),
            1,
            "{name}: {:?}",
            object.unresolved
        );
        assert!(
            object.unresolved[0]
                .reason
                .starts_with(&format!("setting '{field}': ")),
            "{name}: {:?}",
            object.unresolved
        );
    }

    // The built-in types of X.680 that the compiler does not support are
    // built-in types, and not names that are not found.
    let class = "C ::= CLASS { &Type } WITH SYNTAX { TYPE &Type }\n";

    for type_ in ["TIME", "OID-IRI", "RELATIVE-OID-IRI", "RELATIVE-OID"] {
        let input = module(&format!("{class}o C ::= {{ TYPE {type_} }}"));

        assert!(warnings_of(&input).is_empty(), "{type_}");
        let view = information_objects(&input).unwrap();

        assert_eq!(builtin(view.setting(object(&view, "o"), "&Type")), type_);
    }
}

#[test]
fn settings_of_the_wrong_kind_and_fields_given_twice_are_told() {
    let classes = "E ::= CLASS { &n INTEGER } WITH SYNTAX { N &n }\n\
                   Sq ::= SEQUENCE { a INTEGER }\n\
                   C ::= CLASS { &id INTEGER, &Type OPTIONAL, &o E OPTIONAL, &S E OPTIONAL, \
                   &os OCTET STRING OPTIONAL, &bs BIT STRING OPTIONAL, &sq Sq OPTIONAL, \
                   &oid OBJECT IDENTIFIER OPTIONAL, &r REAL OPTIONAL } \
                   WITH SYNTAX { ID &id [TYPE &Type] [O &o] [SET &S] [OS &os] [BS &bs] [SQ &sq] \
                   [OID &oid] [R &r] }\n\
                   v INTEGER ::= 5\nen E ::= { N 1 }\nES E ::= { en }\nn C ::= { ID 0 }\n";
    let warning_of = |body: &str| {
        let input = module(&format!("{classes}{body}"));

        // A value that is not of its type is refused.
        if let Err(error) = compile(&input) {
            let message = error.message.split(", at line").next().unwrap().to_string();

            return (error.kind, message);
        }

        let mut told = told(&input);

        assert_eq!(told.len(), 1, "{body}: {told:?}");

        let (kind, message) = told.remove(0);

        (kind, message.split(", at line").next().unwrap().to_string())
    };
    let pair = |kind: &str, message: &str| (kind.to_string(), message.to_string());

    for (body, expected) in [
        // With the syntax of the class, as with its fields.
        (
            "o C ::= { ID 1 TYPE 5 }",
            pair(
                "SettingOfWrongKind",
                "Setting '&Type' of object 'o' in module 'M' is a value, where its field takes \
                 a type",
            ),
        ),
        (
            "o C ::= { ID 1 TYPE v }",
            pair(
                "SettingOfWrongKind",
                "Setting '&Type' of object 'o' in module 'M' is 'v', which is a value, not a type",
            ),
        ),
        (
            "o C ::= { ID 1 TYPE n }",
            pair(
                "SettingOfWrongKind",
                "Setting '&Type' of object 'o' in module 'M' is 'n', which is an object, not a \
                 type",
            ),
        ),
        (
            "o C ::= { ID 1 O ES }",
            pair(
                "SettingOfWrongKind",
                "Setting '&o' of object 'o' in module 'M' is 'ES', which is an object set, not \
                 an object",
            ),
        ),
        (
            "o C ::= { ID 1 O 5 }",
            pair(
                "SettingOfWrongKind",
                "Setting '&o' of object 'o' in module 'M' is a value, where its field takes an \
                 object",
            ),
        ),
        (
            "o C ::= { ID 1 SET en }",
            pair(
                "SettingOfWrongKind",
                "Setting '&S' of object 'o' in module 'M' is a name, where its field takes an \
                 object set in braces",
            ),
        ),
        (
            "o C ::= { &id 1, &id 2 }",
            pair(
                "ObjectNotOfSyntax",
                "Object 'o' in module 'M' gives field '&id' twice",
            ),
        ),
        // The form of a value of a type the view does not convert.
        (
            "o C ::= { ID 1 OS 5 }",
            pair(
                "CompileError",
                "Setting '&os' of object 'o' in module 'M' is 5, which is not a value of OCTET \
                 STRING",
            ),
        ),
        (
            "o C ::= { ID 1 OS \"abc\" }",
            pair(
                "CompileError",
                "Setting '&os' of object 'o' in module 'M' is \"abc\", which is not a value of \
                 OCTET STRING",
            ),
        ),
        (
            "o C ::= { ID 1 BS TRUE }",
            pair(
                "CompileError",
                "Setting '&bs' of object 'o' in module 'M' is TRUE, which is not a value of BIT \
                 STRING",
            ),
        ),
        (
            "o C ::= { ID 1 SQ 5 }",
            pair(
                "CompileError",
                "Setting '&sq' of object 'o' in module 'M' is 5, which is not a value of 'Sq' \
                 (SEQUENCE)",
            ),
        ),
        (
            "o C ::= { ID 1 OID \"1.2\" }",
            pair(
                "CompileError",
                "Setting '&oid' of object 'o' in module 'M' is \"1.2\", which is not a value of \
                 OBJECT IDENTIFIER",
            ),
        ),
        (
            "o C ::= { ID 1 R TRUE }",
            pair(
                "CompileError",
                "Setting '&r' of object 'o' in module 'M' is TRUE, which is not a value of REAL",
            ),
        ),
        // What is in braces is read with the types in it.
        (
            "o C ::= { ID 1 SQ { a \"x\" } }",
            pair(
                "CompileError",
                "Setting '&sq' of object 'o' in module 'M' is { a \"x\" }, which has \"x\" for \
                 'a', which is not a value of INTEGER",
            ),
        ),
        (
            "o C ::= { ID { 1 2 } }",
            pair(
                "CompileError",
                "Setting '&id' of object 'o' in module 'M' is { 1 2 }, which is not a value of \
                 INTEGER",
            ),
        ),
    ] {
        assert_eq!(warning_of(body), expected, "{body}");
    }

    // The fields given twice are not resolved.
    let view =
        information_objects(&module(&format!("{classes}o C ::= {{ &id 1, &id 2 }}"))).unwrap();

    assert_eq!(
        reasons(&object(&view, "o").unresolved),
        ["it gives field '&id' twice"]
    );

    // What is in braces is as written, once it is checked.
    let input = module(&format!(
        "{classes}o C ::= {{ ID 1 OS 'FF'H BS {{ }} SQ {{ a 1 }} OID {{ 1 2 }} R 5 }}"
    ));

    assert!(warnings_of(&input).is_empty(), "{:?}", warnings_of(&input));

    let view = information_objects(&input).unwrap();
    let o = object(&view, "o");

    assert!(o.is_resolved(), "{:?}", o.unresolved);

    for field in ["&os", "&bs", "&sq", "&oid", "&r"] {
        assert!(
            matches!(
                view.setting(o, field),
                Some(Setting::Value(SettingValue::Other(_)))
            ),
            "{field}: {:?}",
            view.setting(o, field)
        );
    }
}

/// A type setting with a tag is read as any other type is, a tag being
/// part of a type, in the syntax of a class, with its fields, in a set
/// and as a default: it was not read at all, and in the syntax of a
/// class the object was not read. A setting that has a word of the
/// syntax in it, as `OF` in `SEQUENCE OF`, is read to its end.
#[test]
fn a_tagged_type_setting_is_read_as_any_type() {
    let input = string(
        "M DEFINITIONS EXPLICIT TAGS ::= BEGIN\n\
         C ::= CLASS { &id INTEGER UNIQUE, &T } WITH SYNTAX { ID &id TYPE &T }\n\
         D ::= CLASS { &id INTEGER UNIQUE, &T DEFAULT [2] BOOLEAN }\n\
         E ::= CLASS { &T, &id INTEGER UNIQUE } WITH SYNTAX { TYPE &T OF &id }\n\
         F ::= CLASS { &T, &id INTEGER UNIQUE } WITH SYNTAX { TYPE &T IDENTIFIED BY &id }\n\
         T ::= INTEGER\n\
         o1 C ::= { ID 1 TYPE [1] INTEGER }\n\
         o2 C ::= { ID 2 TYPE [APPLICATION 3] IMPLICIT OCTET STRING }\n\
         o3 C ::= { ID 3 TYPE [4] T }\n\
         d1 D ::= { &id 1, &T [1] INTEGER }\nd2 D ::= { &id 2 }\n\
         e1 E ::= { TYPE [1] SEQUENCE OF INTEGER OF 2 }\n\
         f1 F ::= { TYPE [0] ANY DEFINED BY x IDENTIFIED BY 1 }\n\
         S E ::= { { TYPE [1] INTEGER OF 3 } | { TYPE [2] INTEGER OF 4 } }\n\
         x INTEGER ::= 5\nEND\n",
    );

    assert!(warnings_of(&input).is_empty(), "{:?}", warnings_of(&input));

    let view = information_objects(&input).unwrap();
    let tag = |object: &str, field: &str| -> Option<String> {
        let object = view.object("M", object).unwrap();

        assert!(object.is_resolved(), "{:?}", object.unresolved);

        match view.setting(object, field) {
            Some(Setting::Type(
                TypeSetting::Other(type_) | TypeSetting::ReferenceWith { type_, .. },
            )) => type_.common.tag.as_ref().map(|tag| format!("{tag:?}")),
            other => panic!("{other:?}"),
        }
    };

    for (object, field) in [
        ("o1", "&T"),
        ("o2", "&T"),
        ("d1", "&T"),
        ("d2", "&T"),
        ("e1", "&T"),
        ("f1", "&T"),
    ] {
        assert!(tag(object, field).is_some(), "{object}");
    }

    // A reference with a tag is a reference with more than its name.
    let o3 = view.object("M", "o3").unwrap();

    assert!(matches!(
        view.setting(o3, "&T"),
        Some(Setting::Type(TypeSetting::ReferenceWith { reference, .. })) if reference.name == "T"
    ));
    assert_eq!(
        view.setting(view.object("M", "e1").unwrap(), "&id"),
        Some(&integer(2))
    );
    assert!(set(&view, "S").is_resolved());
    assert_eq!(set(&view, "S").objects.len(), 2);
}

/// The second read of an object that does not follow its syntax skips
/// only a setting in a form the reader knows it does not read; what is
/// plainly not a setting of its field is told, as it was before the
/// second read, where it was skipped in silence.
#[test]
fn what_is_plainly_not_a_setting_is_told() {
    let classes = "E ::= CLASS { &id INTEGER UNIQUE, &T OPTIONAL }\n\
                   C ::= CLASS { &id INTEGER UNIQUE, &T OPTIONAL } WITH SYNTAX { ID &id [TYPE &T] }\n";

    for body in [
        "o E ::= { &id 1 junk junk, &T INTEGER }",
        "o E ::= { &id TRUE FALSE }",
        "o E ::= { &id 1, &T INTEGER garbage }",
        "o C ::= { ID BAD BAD }",
        "o C ::= { ID 1 TYPE INTEGER garbage }",
    ] {
        let input = module(&format!("{classes}{body}"));

        assert_eq!(
            told(&input)
                .into_iter()
                .map(|(kind, _)| kind)
                .collect::<Vec<_>>(),
            ["ObjectNotOfSyntax"],
            "{body}"
        );
    }
}

/// What is valid ASN.1 that the compiler only does not read is not
/// warned of, and is not resolved in the view, with a reason; what is
/// ordinary is read.
#[test]
fn what_the_compiler_only_does_not_read_is_told_as_such_and_what_is_ordinary_is_read() {
    let input = string(
        "M0 DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nEXPORTS ALL;\n\
         C ::= CLASS { &id INTEGER UNIQUE, &T OPTIONAL, &o C OPTIONAL, &r REAL OPTIONAL, \
         &s IA5String OPTIONAL } WITH SYNTAX { ID &id [TYPE &T] [O &o] [R &r] [S &s] }\n\
         po{C:x} C ::= { ID 1 O x }\nplain C ::= { ID 5 }\n\
         PC{T} ::= CLASS { &id INTEGER UNIQUE, &V OPTIONAL } WITH SYNTAX { ID &id [V &V] }\n\
         END\n\
         M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n\
         IMPORTS C, po, plain, PC FROM M0 EXT, ext FROM Missing;\n\
         Q ::= CLASS { &o PC OPTIONAL }\n\
         b2 C ::= { ID 2 O po{plain} }\n\
         e1 C ::= { ID 3 TYPE INTEGER }\ne2 C ::= { ID e1.&id }\n\
         big C ::= { ID 340282366920938463463374607431768211456 }\n\
         All C ::= { b2 | e1 }\nEx C ::= { All EXCEPT e1 }\nIn C ::= { All ^ e1 }\n\
         ti TYPE-IDENTIFIER ::= { INTEGER IDENTIFIED BY { 1 2 3 } }\n\
         e EXT ::= { whatever 1 }\nEs EXT ::= { e | ext }\n\
         p1 PC{INTEGER} ::= { BAD }\nq Q ::= { &o p1 }\n\
         r C ::= { ID 6 R 1.5 }\n\
         s C ::= { ID 7 S \"a\n   b\" }\nEND\n",
    );

    assert_eq!(
        not_read_of(&input),
        [
            "Class 'PC' in module 'M0' is not read",
            "Object 'po' in module 'M0' is not read",
            "Setting '&o' of object 'b2' in module 'M' is not read",
            "Setting '&id' of object 'e2' in module 'M' is not read",
            "Setting '&id' of object 'big' in module 'M' is not read",
            "Object 'ti' in module 'M' is not read",
            "Object 'e' in module 'M' is not read",
            "Object 'p1' in module 'M' is not read",
            "Object set 'Ex' in module 'M' is not read",
            "Object set 'In' in module 'M' is not read",
        ]
    );

    let view = information_objects(&input).unwrap();

    for name in ["b2", "e2", "big", "ti", "e", "p1", "q"] {
        let object = view.object("M", name).unwrap_or_else(|| panic!("{name}"));

        assert!(!object.is_resolved(), "{name}");
        assert!(!object.unresolved[0].reason.is_empty());
    }

    for name in ["Ex", "In", "Es"] {
        assert!(!set(&view, name).is_resolved(), "{name}");
    }

    // A REAL value, and a string over two lines, without the spaces
    // around the line break (X.680 12.14).
    let r = view.object("M", "r").unwrap();

    assert!(r.is_resolved(), "{:?}", r.unresolved);
    assert!(matches!(
        view.setting(r, "&r"),
        Some(Setting::Value(SettingValue::Other(asnkit_compiler::ast::Value::Number(n)))) if n.as_f64() == Some(1.5)
    ));

    let s = view.object("M", "s").unwrap();

    assert!(s.is_resolved(), "{:?}", s.unresolved);
    assert_eq!(
        view.setting(s, "&s"),
        Some(&Setting::Value(SettingValue::String("ab".to_string())))
    );
}

/// A setting the reader skips, which has a word of the syntax in it, is
/// tried to end at each place it may, until the rest matches.
#[test]
fn a_setting_skipped_is_tried_to_end_at_each_word_of_the_syntax() {
    let input = module(
        "IMPORTS EXT FROM Other;\n\
         C ::= CLASS { &T, &id INTEGER UNIQUE } WITH SYNTAX { TYPE &T OF &id }\n\
         a C ::= { TYPE INSTANCE OF EXT OF 2 }",
    );

    assert_eq!(
        not_read_of(&input),
        ["Setting '&T' of object 'a' in module 'M' is not read"]
    );

    let view = information_objects(&input).unwrap();
    let a = view.object("M", "a").unwrap();

    assert_eq!(view.setting(a, "&id"), Some(&integer(2)));
    assert!(matches!(
        view.setting(a, "&T"),
        Some(Setting::Unresolved(_))
    ));
}

/// The same members of a SET or a CHOICE in another order may be the
/// same type, as they are where tags are not automatic: two objects
/// with them are not two that are surely different, where they were and
/// were an error of a UNIQUE value. Other names are surely different.
#[test]
fn the_members_of_a_set_in_another_order_are_not_surely_different() {
    let class = "C ::= CLASS { &id INTEGER UNIQUE, &T } WITH SYNTAX { ID &id TYPE &T }\n";

    for (kind, tags) in [
        ("SET", "EXPLICIT"),
        ("CHOICE", "EXPLICIT"),
        ("SET", "AUTOMATIC"),
    ] {
        let input = string(&format!(
            "M DEFINITIONS {tags} TAGS ::= BEGIN\n{class}\
             w1 C ::= {{ ID 1 TYPE {kind} {{ a INTEGER, b BOOLEAN }} }}\n\
             w2 C ::= {{ ID 1 TYPE {kind} {{ b BOOLEAN, a INTEGER }} }}\n\
             W C ::= {{ w1 | w2 }}\nEND\n"
        ));

        assert!(compile(&input).is_ok(), "{kind} {tags}");
        assert_eq!(
            names(
                &information_objects(&input).unwrap(),
                set(&information_objects(&input).unwrap(), "W")
            ),
            ["w1", "w2"]
        );
    }

    let input = string(&format!(
        "M DEFINITIONS EXPLICIT TAGS ::= BEGIN\n{class}\
         w1 C ::= {{ ID 1 TYPE SET {{ a INTEGER, b BOOLEAN }} }}\n\
         w2 C ::= {{ ID 1 TYPE SET {{ b BOOLEAN, c INTEGER }} }}\n\
         W C ::= {{ w1 | w2 }}\nEND\n"
    ));

    assert!(
        error_of(&input)
            .message
            .contains("has objects 'w1' and 'w2'")
    );
}

/// What the compiler does not read is told as such, once for each
/// assignment and once for each module not given that names are
/// imported from, with how many more there are, and not again for what
/// has it in it; a warning that something is wrong is told beside it.
#[test]
fn what_is_not_read_is_told_once_for_each_assignment_and_each_module_not_given() {
    let input = module(
        "IMPORTS EXT, ext, T FROM Missing;\n\
         C ::= CLASS { &id INTEGER UNIQUE, &T OPTIONAL, &o C OPTIONAL } \
         WITH SYNTAX { ID &id [TYPE &T] [O &o] }\n\
         e1 EXT ::= { whatever 1 }\ne2 EXT ::= { whatever 2 }\n\
         a C ::= { ID 1 TYPE T O ext }\n\
         b C ::= { ID e1.&id O { ID x.&id } }\n\
         All C ::= { a | b | { ID 2 TYPE INSTANCE OF X } }\n\
         Ex C ::= { All EXCEPT a }\n\
         w C ::= { ID 3 O nope }",
    );
    let warnings = warnings_of(&input);
    let told: Vec<(&str, &str)> = warnings
        .iter()
        .map(|warning| (warning.kind.as_str(), warning.message.as_str()))
        .collect();

    assert_eq!(
        told,
        [
            (
                "NotRead",
                "Object 'e1' in module 'M' is not read: its class 'EXT' is imported from module \
                 'Missing', which is not given; it is not resolved or checked, nor is what else \
                 is of a class from that module, at line 4, column 1. 3 more names imported from \
                 module 'Missing' are not read, which are not told."
            ),
            (
                "NotRead",
                "Setting '&id' of object 'b' in module 'M' is not read: it is in a form the \
                 compiler does not read: information from objects or a name given actual \
                 parameters; it is not resolved, and its object is not checked for it, at line \
                 7, column 1. One more thing in it is not read, which is not told."
            ),
            (
                "UnknownObject",
                "Setting '&o' of object 'w' in module 'M' is 'nope', which names no object, at \
                 line 10, column 1."
            ),
            (
                "NotRead",
                "Setting '&T' of an object in object set 'All' in module 'M' is not read: it is \
                 in a form the compiler does not read: information from objects, INSTANCE OF, \
                 EMBEDDED PDV, a selection type or a name given actual parameters; it is not \
                 resolved, and its object is not checked for it, at line 8, column 1."
            ),
            (
                "NotRead",
                "Object set 'Ex' in module 'M' is not read: it has EXCEPT, ALL EXCEPT, ^, \
                 INTERSECTION, objects of objects or a set given actual parameters, which are not \
                 supported; those members are not followed, and its UNIQUE fields are checked \
                 among its other objects only, at line 9, column 1."
            ),
        ]
    );
}

/// What is not resolved tells why, by its kind: valid ASN.1 the compiler
/// does not read, a fault of the specification, or something in it that
/// is not resolved, which tells why of itself.
#[test]
fn what_is_not_resolved_tells_its_kind() {
    let view = information_objects(&module(
        "C ::= CLASS { &id INTEGER }\n\
         t TYPE-IDENTIFIER ::= { INTEGER IDENTIFIED BY { 1 2 } }\n\
         Unknown C ::= { nothing }\nIn C ::= { Unknown }",
    ))
    .unwrap();
    let kinds = |name: &str| -> Vec<UnresolvedKind> {
        set(&view, name)
            .unresolved
            .iter()
            .map(|unresolved| unresolved.kind)
            .collect()
    };

    assert_eq!(
        object(&view, "t").unresolved[0].kind,
        UnresolvedKind::NotRead
    );
    assert_eq!(kinds("Unknown"), [UnresolvedKind::Invalid]);
    assert_eq!(kinds("In"), [UnresolvedKind::Inside]);
}
