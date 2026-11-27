// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The fields of object classes (X.681 9), and objects read by the kinds
//! of the fields of their class: type fields, value fields, object
//! fields and object-set fields.

use asnkit_compiler::information::{Name, Object, Setting, SettingValue, TypeSetting};
use asnkit_compiler::{
    CompileOptions, Error, Input, compile, compile_to_asni_with_warnings, information_objects,
    parse,
};
use serde_json::{Value, json};
use std::path::Path;

fn module(body: &str) -> Input {
    Input::String(format!(
        "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n{body}\nEND\n"
    ))
}

fn error_of(body: &str) -> Error {
    parse(&module(body)).unwrap_err()
}

fn file(path: &str) -> Input {
    Input::Files {
        paths: vec![
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(path),
        ],
        encoding: "utf-8".to_string(),
    }
}

/// An item of a list of nodes of the tree, by its name.
fn named<'a>(list: &'a Value, name: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {list}"))
}

fn class<'a>(tree: &'a Value, module: &str, name: &str) -> &'a Value {
    named(&named(&tree["modules"], module)["object_classes"], name)
}

fn field<'a>(tree: &'a Value, module: &str, class_name: &str, name: &str) -> &'a Value {
    named(&class(tree, module, class_name)["fields"], name)
}

fn object<'a>(tree: &'a Value, module: &str, name: &str) -> &'a Value {
    &named(&named(&tree["modules"], module)["objects"], name)["object"]
}

fn setting<'a>(object: &'a Value, name: &str) -> &'a Value {
    &named(&object["fields"], name)["setting"]
}

fn fields_of(object: &Value) -> Vec<&str> {
    object["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field["name"].as_str().unwrap())
        .collect()
}

/// An object of fields that are all values.
fn values(fields: &[(&str, Value)]) -> Value {
    json!({
        "kind": "Object",
        "fields": fields
            .iter()
            .map(|(name, setting)| json!({"kind": "ObjectField", "name": name, "setting": setting}))
            .collect::<Vec<_>>(),
    })
}

fn identifier(name: &str) -> Value {
    json!({"kind": "Identifier", "name": name})
}

fn set(members: &[Value]) -> Value {
    json!({"kind": "ObjectSet", "members": members})
}

fn marker() -> Value {
    json!({"kind": "ExtensionMarker"})
}

/// The class, OPTIONAL, UNIQUE and DEFAULT of a field.
fn shape(field: &Value) -> (Value, bool, bool, Value) {
    (
        field.get("class_name").cloned().unwrap_or(Value::Null),
        field["optional"].as_bool().unwrap(),
        field["unique"].as_bool().unwrap(),
        field.get("default").cloned().unwrap_or(Value::Null),
    )
}

#[test]
fn every_kind_of_field_tells_its_class_optional_unique_and_default() {
    let tree = parse(&file("tests/files/object_fields.asn")).unwrap();
    let m = "ObjectFieldsClasses";
    let shape_of = |name: &str| shape(field(&tree, m, "EVERY-FIELD", name));
    let error = || json!("ERROR");
    let none = || Value::Null;

    // Type fields.
    assert_eq!(shape_of("&Type"), (none(), false, false, none()));
    assert_eq!(shape_of("&OptionalType"), (none(), true, false, none()));
    assert_eq!(
        shape_of("&DefaultType"),
        (
            none(),
            false,
            false,
            json!({"kind": "BuiltinType", "name": "BOOLEAN"})
        )
    );
    assert_eq!(
        field(&tree, m, "EVERY-FIELD", "&Type")["type"],
        json!({"kind": "BuiltinType", "name": "OpenType"})
    );

    // Value fields.
    assert_eq!(shape_of("&value"), (none(), false, false, none()));
    assert_eq!(shape_of("&uniqueValue"), (none(), false, true, none()));
    assert_eq!(shape_of("&optionalValue"), (none(), true, false, none()));
    assert_eq!(
        shape_of("&defaultValue"),
        (none(), false, false, identifier("green"))
    );
    assert_eq!(shape_of("&uniqueOptional"), (none(), true, true, none()));
    assert_eq!(
        field(&tree, m, "EVERY-FIELD", "&optionalValue")["type"],
        json!({"kind": "ReferencedType", "name": "Color"})
    );

    // Object fields, whose type is the class.
    assert_eq!(shape_of("&error"), (error(), false, false, none()));
    assert_eq!(shape_of("&optionalError"), (error(), true, false, none()));
    assert_eq!(
        shape_of("&defaultError"),
        (error(), false, false, values(&[("&code", json!(0))]))
    );
    assert_eq!(
        shape_of("&namedError"),
        (error(), false, false, identifier("internal"))
    );
    assert_eq!(
        field(&tree, m, "EVERY-FIELD", "&error")["type"],
        json!({"kind": "ReferencedType", "name": "ERROR"})
    );

    // Object-set fields.
    assert_eq!(shape_of("&Errors"), (error(), false, false, none()));
    assert_eq!(shape_of("&OptionalErrors"), (error(), true, false, none()));
    assert_eq!(
        shape_of("&DefaultErrors"),
        (
            error(),
            false,
            false,
            set(&[json!("internal"), values(&[("&code", json!(9))]), marker()])
        )
    );

    // A class defined after the class that has a field of it.
    assert_eq!(
        shape(field(&tree, m, "OPERATION", "&Errors")),
        (json!("LATER"), true, false, none())
    );

    // A class imported from another module, and the default of an
    // object-set field that is the name of a set.
    let u = "ObjectFieldsUse";
    assert_eq!(
        shape(field(&tree, u, "SERVICE", "&main")),
        (error(), false, false, none())
    );
    assert_eq!(
        shape(field(&tree, u, "SERVICE", "&Errors")),
        (error(), false, false, set(&[json!("Common-Errors")]))
    );
    assert_eq!(
        shape(field(&tree, u, "SERVICE", "&Colors")),
        (
            none(),
            false,
            false,
            json!({"kind": "ReferencedType", "name": "Color"})
        )
    );
}

#[test]
fn objects_are_read_by_the_kinds_of_the_fields_of_their_class() {
    let tree = parse(&file("tests/files/object_fields.asn")).unwrap();
    let m = "ObjectFieldsClasses";

    // With the fields of the class.
    let everything = object(&tree, m, "everything");

    assert_eq!(
        fields_of(everything),
        [
            "&Type",
            "&value",
            "&uniqueValue",
            "&optionalValue",
            "&error",
            "&optionalError",
            "&Errors"
        ]
    );
    assert_eq!(setting(everything, "&Type")["kind"], "SequenceType");
    assert_eq!(setting(everything, "&value"), &json!(1));
    assert_eq!(setting(everything, "&optionalValue"), &identifier("red"));
    assert_eq!(setting(everything, "&error"), &identifier("internal"));
    assert_eq!(
        setting(everything, "&optionalError"),
        &values(&[("&code", json!(3))])
    );
    assert_eq!(
        setting(everything, "&Errors"),
        &set(&[
            json!("internal"),
            values(&[("&code", json!(4))]),
            json!("Common-Errors"),
            marker(),
            json!("timeout"),
        ])
    );

    let least = object(&tree, m, "least");

    assert_eq!(
        setting(least, "&Type"),
        &json!({"kind": "BuiltinType", "name": "OCTET STRING"})
    );
    assert_eq!(setting(least, "&error"), &values(&[("&code", json!(7))]));
    assert_eq!(setting(least, "&Errors"), &set(&[marker()]));

    // With the syntax of the class, and objects in place of a class
    // defined later, in either way.
    let call = object(&tree, m, "call");

    assert_eq!(fields_of(call), ["&Argument", "&Errors", "&code"]);
    assert_eq!(
        setting(call, "&Argument"),
        &json!({"kind": "ReferencedType", "name": "Message"})
    );
    assert_eq!(
        setting(call, "&Errors"),
        &set(&[values(&[("&id", json!(1))]), values(&[("&id", json!(2))])])
    );

    // The objects of a set, which have objects of their own.
    let operations = &named(&named(&tree["modules"], m)["object_sets"], "Operations")["members"];

    assert_eq!(operations[0], json!("call"));
    assert_eq!(
        operations[1],
        values(&[
            ("&Errors", set(&[values(&[("&id", json!(3))])])),
            ("&code", json!(2))
        ])
    );
    assert_eq!(fields_of(&operations[2]), ["&Argument", "&code"]);
    assert_eq!(operations[3], marker());
}

#[test]
fn a_type_of_another_module_is_a_referenced_type_with_its_module() {
    let tree = parse(&file("tests/files/object_fields.asn")).unwrap();
    let color = json!({
        "kind": "ReferencedType",
        "name": "Color",
        "module_name": "ObjectFieldsClasses",
    });

    for name in ["colors", "plain"] {
        let object = object(&tree, "ObjectFieldsUse", name);

        assert_eq!(setting(object, "&Colors"), &color, "{name}");
    }

    let colors = object(&tree, "ObjectFieldsUse", "colors");

    assert_eq!(setting(colors, "&main")["kind"], "Object");
    assert_eq!(
        setting(colors, "&Errors"),
        &set(&[json!("internal"), json!("Common-Errors")])
    );
}

#[test]
fn a_specification_with_object_fields_compiles_without_them() {
    let compiled = compile(&file("tests/files/object_fields.asn"))
        .unwrap()
        .to_string();

    for name in [
        "&Type",
        "&DefaultType",
        "&value",
        "&defaultValue",
        "&code",
        "&name",
    ] {
        assert!(compiled.contains(&format!("\"{name}\"")), "{name}");
    }

    for name in [
        "&error",
        "&optionalError",
        "&defaultError",
        "&namedError",
        "&Errors",
        "&OptionalErrors",
        "&DefaultErrors",
        "&main",
    ] {
        assert!(!compiled.contains(&format!("\"{name}\"")), "{name}");
    }
}

const RPC: &str = "
AsnkitRpc DEFINITIONS AUTOMATIC TAGS ::= BEGIN

EXPORTS ALL;

Streaming ::= ENUMERATED { unary, client, server, bidirectional }

ERROR ::= CLASS {
    &Parameter  OPTIONAL,
    &code       INTEGER (0..65535) UNIQUE
} WITH SYNTAX { [PARAMETER &Parameter] CODE &code }

OPERATION ::= CLASS {
    &Argument   OPTIONAL,
    &Result     OPTIONAL,
    &Errors     ERROR OPTIONAL,
    &streaming  Streaming DEFAULT unary,
    &idempotent BOOLEAN DEFAULT FALSE,
    &code       INTEGER (0..65535) UNIQUE
} WITH SYNTAX {
    [ARGUMENT &Argument] [RESULT &Result] [ERRORS &Errors]
    [STREAMING &streaming] [IDEMPOTENT &idempotent] CODE &code
}

SERVICE ::= CLASS {
    &name       UTF8String (SIZE (1..255)) UNIQUE,
    &Operations OPERATION
} WITH SYNTAX { NAME &name OPERATIONS &Operations }

END

Greeter DEFINITIONS AUTOMATIC TAGS ::= BEGIN

IMPORTS SERVICE, OPERATION, ERROR FROM AsnkitRpc;

HelloRequest ::= SEQUENCE { name UTF8String }
HelloReply   ::= SEQUENCE { message UTF8String }

unknownName ERROR ::= { PARAMETER UTF8String CODE 1 }
rateLimited ERROR ::= { CODE 2 }

sayHello OPERATION ::= { ARGUMENT HelloRequest RESULT HelloReply
                         ERRORS { unknownName | rateLimited } CODE 1 }
chat     OPERATION ::= { ARGUMENT HelloRequest RESULT HelloReply
                         STREAMING bidirectional CODE 2 }

greeter SERVICE ::= { NAME \"greeter.v1.Greeter\"
                      OPERATIONS { sayHello | chat } }

END
";

#[test]
fn a_service_of_operations_and_errors_parses_and_compiles() {
    let input = Input::String(RPC.to_string());
    let tree = parse(&input).unwrap();
    let r = "AsnkitRpc";
    let none = || Value::Null;

    assert_eq!(
        shape(field(&tree, r, "ERROR", "&Parameter")),
        (none(), true, false, none())
    );
    assert_eq!(
        shape(field(&tree, r, "ERROR", "&code")),
        (none(), false, true, none())
    );
    assert_eq!(
        shape(field(&tree, r, "OPERATION", "&Errors")),
        (json!("ERROR"), true, false, none())
    );
    assert_eq!(
        shape(field(&tree, r, "OPERATION", "&streaming")),
        (none(), false, false, identifier("unary"))
    );
    // A value DEFAULT is read with the type of its field, as a DEFAULT of
    // a member is: FALSE of a BOOLEAN is false, and not a text.
    assert_eq!(
        shape(field(&tree, r, "OPERATION", "&idempotent")),
        (none(), false, false, json!(false))
    );
    assert_eq!(
        shape(field(&tree, r, "SERVICE", "&name")),
        (none(), false, true, none())
    );
    assert_eq!(
        shape(field(&tree, r, "SERVICE", "&Operations")),
        (json!("OPERATION"), false, false, none())
    );

    let g = "Greeter";

    assert_eq!(
        object(&tree, g, "unknownName"),
        &json!({"kind": "Object", "fields": [
            {"kind": "ObjectField", "name": "&Parameter",
             "setting": {"kind": "BuiltinType", "name": "UTF8String"}},
            {"kind": "ObjectField", "name": "&code", "setting": 1},
        ]})
    );
    assert_eq!(
        object(&tree, g, "rateLimited"),
        &values(&[("&code", json!(2))])
    );

    let say_hello = object(&tree, g, "sayHello");

    assert_eq!(
        fields_of(say_hello),
        ["&Argument", "&Result", "&Errors", "&code"]
    );
    assert_eq!(
        setting(say_hello, "&Errors"),
        &set(&[json!("unknownName"), json!("rateLimited")])
    );

    let chat = object(&tree, g, "chat");

    assert_eq!(
        fields_of(chat),
        ["&Argument", "&Result", "&streaming", "&code"]
    );
    assert_eq!(setting(chat, "&streaming"), &identifier("bidirectional"));

    assert_eq!(
        object(&tree, g, "greeter"),
        &values(&[
            ("&name", json!("greeter.v1.Greeter")),
            ("&Operations", set(&[json!("sayHello"), json!("chat")]))
        ])
    );

    let compiled = compile(&input).unwrap();
    let without = RPC
        .replace("    &Errors     ERROR OPTIONAL,\n", "")
        .replace("UNIQUE,\n    &Operations OPERATION\n", "UNIQUE\n");

    assert_eq!(compile(&Input::String(without)).unwrap(), compiled);
}

#[test]
fn a_service_is_resolved_with_its_operations_and_their_errors() {
    let input = Input::String(RPC.to_string());

    assert!(
        compile_to_asni_with_warnings(&input, &CompileOptions::default())
            .unwrap()
            .warnings
            .is_empty()
    );

    let view = information_objects(&input).unwrap();
    let rpc = |name: &str| Name::new("AsnkitRpc", name);
    let greeter_type =
        |name: &str| Setting::Type(TypeSetting::Reference(Name::new("Greeter", name)));
    let value = |object: &Object, field: &str| match view.setting(object, field) {
        Some(Setting::Value(value)) => value.clone(),
        other => panic!("{field}: {other:?}"),
    };
    let from_default = |object: &Object, field: &str| {
        assert!(view.setting(object, field).is_some(), "{field}");

        view.takes_default(object, field)
    };

    let greeter = view.object("Greeter", "greeter").unwrap();

    assert!(greeter.is_resolved());
    assert_eq!(greeter.class, rpc("SERVICE"));
    assert_eq!(
        value(greeter, "&name"),
        SettingValue::String("greeter.v1.Greeter".to_string())
    );

    let Some(Setting::ObjectSet(operations)) = view.setting(greeter, "&Operations") else {
        panic!()
    };
    let operations = &view[*operations];

    assert!(operations.is_resolved() && !operations.extensible);
    assert_eq!(operations.class, rpc("OPERATION"));
    assert_eq!(operations.objects.len(), 2);

    let (say_hello, chat) = (&view[operations.objects[0]], &view[operations.objects[1]]);

    assert_eq!(say_hello.name.as_ref().unwrap().name, "sayHello");
    assert_eq!(chat.name.as_ref().unwrap().name, "chat");
    assert_eq!(value(say_hello, "&code"), SettingValue::Integer(1));
    assert_eq!(value(chat, "&code"), SettingValue::Integer(2));

    for operation in [say_hello, chat] {
        assert_eq!(
            view.setting(operation, "&Argument"),
            Some(&greeter_type("HelloRequest"))
        );
        assert_eq!(
            view.setting(operation, "&Result"),
            Some(&greeter_type("HelloReply"))
        );
        assert_eq!(
            value(operation, "&idempotent"),
            SettingValue::Boolean(false)
        );
        assert!(from_default(operation, "&idempotent"));
    }

    assert_eq!(
        value(say_hello, "&streaming"),
        SettingValue::Enumerated("unary".to_string())
    );
    assert!(from_default(say_hello, "&streaming"));
    assert_eq!(
        value(chat, "&streaming"),
        SettingValue::Enumerated("bidirectional".to_string())
    );
    assert!(!from_default(chat, "&streaming"));
    assert_eq!(view.setting(chat, "&Errors"), None);

    let Some(Setting::ObjectSet(errors)) = view.setting(say_hello, "&Errors") else {
        panic!()
    };
    let errors = &view[*errors];

    assert_eq!(errors.class, rpc("ERROR"));

    let (unknown_name, rate_limited) = (&view[errors.objects[0]], &view[errors.objects[1]]);

    assert_eq!(errors.objects.len(), 2);
    assert_eq!(unknown_name.name.as_ref().unwrap().name, "unknownName");
    assert_eq!(value(unknown_name, "&code"), SettingValue::Integer(1));

    let Some(Setting::Type(TypeSetting::Other(parameter))) =
        view.setting(unknown_name, "&Parameter")
    else {
        panic!()
    };

    assert_eq!(parameter.type_name(), "UTF8String");
    assert_eq!(rate_limited.name.as_ref().unwrap().name, "rateLimited");
    assert_eq!(value(rate_limited, "&code"), SettingValue::Integer(2));
    assert_eq!(view.setting(rate_limited, "&Parameter"), None);

    // The class, with the defaults of its fields.
    let operation = view.class("AsnkitRpc", "OPERATION").unwrap();

    assert_eq!(
        operation.field("&streaming").unwrap().default,
        Some(Setting::Value(SettingValue::Enumerated(
            "unary".to_string()
        )))
    );
    assert_eq!(
        operation.field("&Errors").unwrap().class,
        Some(rpc("ERROR"))
    );
    assert!(operation.field("&code").unwrap().unique);
}

#[test]
fn a_field_whose_type_is_another_field_is_an_error() {
    for (body, name) in [
        ("C ::= CLASS { &Type, &value &Type }", "&value"),
        ("C ::= CLASS { &Type, &Values &Type OPTIONAL }", "&Values"),
    ] {
        let error = error_of(body);

        assert_eq!(error.kind, "ParseError");
        assert_eq!(
            error.message,
            format!(
                "Field '{name}' of class 'C' has the type of field '&Type', which is not \
                 supported, at line 2, column 22."
            )
        );
    }
}

#[test]
fn a_value_set_field_is_an_error() {
    let message = |line: usize| {
        format!(
            "Field '&Values' of class 'C' is a value-set field, which is not supported, \
             at line {line}, column 15."
        )
    };

    // A built-in type, or a type with a constraint, is told at once.
    assert_eq!(
        error_of("C ::= CLASS { &Values INTEGER }").message,
        message(2)
    );
    assert_eq!(
        error_of("C ::= CLASS { &Values T (1..2) }\nT ::= INTEGER").message,
        message(2)
    );
    // A name once it is known to be that of a type, also one defined
    // after or imported.
    assert_eq!(
        error_of("C ::= CLASS { &Values T OPTIONAL }\nT ::= INTEGER").message,
        message(2)
    );
    assert_eq!(
        error_of("IMPORTS T FROM Bar;\nC ::= CLASS { &Values T }\nEND\nBar DEFINITIONS ::= BEGIN T ::= INTEGER")
            .message,
        message(3)
    );
    // And one that is not found, which only a type can be named as.
    assert_eq!(
        error_of("C ::= CLASS { &Values Values }").message,
        message(2)
    );
}

#[test]
fn unique_is_only_that_of_a_value_field() {
    assert_eq!(
        error_of("C ::= CLASS { &Type UNIQUE }").message,
        "Field '&Type' of class 'C' is a type field, which cannot be UNIQUE, at line 2, column 15."
    );
    assert_eq!(
        error_of("E ::= CLASS { &id INTEGER }\nC ::= CLASS { &error E UNIQUE }").message,
        "Field '&error' of class 'C' is an object field, which cannot be UNIQUE, at line 3, \
         column 15."
    );
}

#[test]
fn a_type_can_not_be_an_object_field_or_an_object_set_field() {
    let classes = "E ::= CLASS { &id INTEGER }\nC ::= CLASS { &Errors E, &error E, &id INTEGER }\n";
    let error = compile(&module(&format!("{classes}T ::= C.&Errors"))).unwrap_err();

    assert_eq!(error.kind, "CompileError");
    assert_eq!(
        error.message,
        "Field 'C.&Errors' is an object-set field, which is not a type, in module 'Foo'."
    );

    let error = compile(&module(&format!("{classes}T ::= C.&error"))).unwrap_err();

    assert_eq!(
        error.message,
        "Field 'C.&error' is an object field, which is not a type, in module 'Foo'."
    );

    assert!(compile(&module(&format!("{classes}T ::= C.&id"))).is_ok());
}

#[test]
fn the_class_of_an_object_field_has_to_be_found_to_compile() {
    // Parsing tells what it can of a module alone, whose classes may be
    // in a module that is not there.
    let tree = parse(&module("C ::= CLASS { &Errors NOPE }")).unwrap();

    assert_eq!(shape(field(&tree, "Foo", "C", "&Errors")).0, json!("NOPE"));

    let error = compile(&module("C ::= CLASS { &Errors NOPE }")).unwrap_err();

    assert_eq!(error.kind, "CompileError");
    assert_eq!(
        error.message,
        "Object class 'NOPE' not found in module 'Foo'."
    );

    // A lower case field is a value field unless its name is a class.
    let error = compile(&module("C ::= CLASS { &error NOPE }")).unwrap_err();

    assert_eq!(error.message, "Type 'NOPE' not found in module 'Foo'.");
}

#[test]
fn an_object_that_can_not_be_read_stays_as_it_was() {
    let body = "E ::= CLASS { &code INTEGER } WITH SYNTAX { CODE &code }\n\
                C ::= CLASS { &error E, &Errors E }\n\
                odd E ::= { NOT THE SYNTAX }\n\
                other C ::= { &error { NOT THE SYNTAX }, &Errors { { CODE 1 } | { NOPE } } }";
    let tree = parse(&module(body)).unwrap();

    assert_eq!(
        object(&tree, "Foo", "odd"),
        &json!({"kind": "UnresolvedObject", "source": "NOT THE SYNTAX"})
    );

    let other = object(&tree, "Foo", "other");

    assert_eq!(
        setting(other, "&error"),
        &json!({"kind": "UnresolvedObject", "source": "NOT THE SYNTAX"})
    );
    assert_eq!(
        setting(other, "&Errors"),
        &set(&[
            values(&[("&code", json!(1))]),
            json!({"kind": "UnresolvedObject", "source": "NOPE"})
        ])
    );
    assert!(compile(&module(body)).is_ok());
}

#[test]
fn nodes_of_objects_are_made_outside_the_crate() {
    use asnkit_compiler::ast::{
        Body, ObjectAssignment, ObjectClassAssignment, ObjectClassField, ObjectField,
        ObjectSetAssignment, Source, Type, Value,
    };

    // A class, an object and a set made by hand, which a plugin may
    // write, and equal to the same made again.
    let class = || ObjectClassAssignment {
        name: "C".to_string(),
        fields: vec![ObjectClassField {
            name: "&id".to_string(),
            type_: Type::new(Body::Integer(None)),
            location: None,
            pragmas: Vec::new(),
            class_name: None,
            optional: false,
            unique: true,
            default: None,
            source: Source::default(),
        }],
        syntax: None,
        location: None,
        pragmas: Vec::new(),
        parameters: None,
        source: Source::default(),
    };
    let object = ObjectAssignment {
        name: "o".to_string(),
        class_name: "C".to_string(),
        object: Value::Object(vec![ObjectField::new("&id".to_string(), Value::int(1))]),
        location: None,
        pragmas: Vec::new(),
        parameters: None,
        actual_parameters: None,
        source: Source::default(),
    };
    let set = ObjectSetAssignment {
        name: "S".to_string(),
        class_name: "C".to_string(),
        members: vec![Value::Str("o".to_string())],
        location: None,
        pragmas: Vec::new(),
        parameters: None,
        actual_parameters: None,
        source: Source::default(),
    };

    assert_eq!(class(), class());
    assert_eq!(object.clone(), object);
    assert_eq!(set.clone(), set);
}

/// Each type a value is read with, a value of it as written, and the
/// value in the tree, as a value assignment of the type has it.
fn typed_values() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("BOOLEAN", "TRUE", json!(true)),
        ("BOOLEAN", "FALSE", json!(false)),
        ("IA5String", "\"FALSE\"", json!("FALSE")),
        ("INTEGER", "-5", json!(-5)),
        ("INTEGER { one(1) }", "one", identifier("one")),
        ("Color", "green", identifier("green")),
        ("REAL", "1.5", json!(1.5)),
        (
            "REAL",
            "{ mantissa 1, base 10, exponent 2 }",
            json!({"kind": "SequenceValue", "members": [
                {"kind": "NamedValue", "name": "mantissa", "value": 1},
                {"kind": "NamedValue", "name": "base", "value": 10},
                {"kind": "NamedValue", "name": "exponent", "value": 2},
            ]}),
        ),
        (
            "OBJECT IDENTIFIER",
            "{ iso(1) base 3 }",
            json!([{"kind": "NamedValue", "name": "iso", "value": 1}, identifier("base"), 3]),
        ),
        ("Oid", "{ base 4 }", json!([identifier("base"), 4])),
        (
            "BIT STRING",
            "'0101'B",
            json!({"kind": "BinaryString", "bits": "0101"}),
        ),
        (
            "BIT STRING",
            "{ a, b }",
            json!([identifier("a"), identifier("b")]),
        ),
        (
            "OCTET STRING",
            "'FF'H",
            json!({"kind": "HexString", "digits": "ff"}),
        ),
        (
            "Pair",
            "{ a 1, b TRUE }",
            json!({"kind": "SequenceValue", "members": [
                {"kind": "NamedValue", "name": "a", "value": 1},
                {"kind": "NamedValue", "name": "b", "value": true},
            ]}),
        ),
        (
            "Either",
            "a : 1",
            json!({"kind": "NamedValue", "name": "a", "value": 1}),
        ),
        ("SEQUENCE OF INTEGER", "{ 1, 2 }", json!([1, 2])),
        ("NULL", "NULL", json!({"kind": "Null"})),
    ]
}

const TYPES: &str = "Color ::= ENUMERATED { red, green }\n\
                     Oid ::= OBJECT IDENTIFIER\n\
                     Pair ::= SEQUENCE { a INTEGER, b BOOLEAN }\n\
                     Either ::= CHOICE { a INTEGER, b BOOLEAN }\n\
                     base OBJECT IDENTIFIER ::= { 1 2 }\n";

#[test]
fn a_value_setting_is_a_value_of_the_type_of_its_field() {
    for (type_, written, expected) in typed_values() {
        let input = module(&format!(
            "{TYPES}C ::= CLASS {{ &id INTEGER, &v {type_} OPTIONAL }} WITH SYNTAX {{ ID &id [V &v] }}\n\
             D ::= CLASS {{ &v {type_} DEFAULT {written} }}\n\
             v {type_} ::= {written}\n\
             a C ::= {{ ID 1 V {written} }}\nb C ::= {{ &id 1, &v {written} }}"
        ));
        let tree = parse(&input).unwrap();
        let assignment = &named(&tree["modules"][0]["values"], "v")["value"];

        // As a value assignment of the type has it, in the syntax of the
        // class and with its fields, and as a DEFAULT.
        assert_eq!(assignment, &expected, "{type_} {written}: value assignment");
        assert_eq!(
            setting(object(&tree, "Foo", "a"), "&v"),
            &expected,
            "{type_} {written}: syntax"
        );
        assert_eq!(
            setting(object(&tree, "Foo", "b"), "&v"),
            &expected,
            "{type_} {written}: fields"
        );
        assert_eq!(
            field(&tree, "Foo", "D", "&v")["default"],
            expected,
            "{type_} {written}: default"
        );
    }
}

#[test]
fn a_real_number_is_never_an_integer() {
    // CODE 1.5 is not a value of an INTEGER: it is kept as written in the
    // tree, and refused, as is any real number where an integer is, even
    // one with no fraction.
    let classes = "C ::= CLASS { &code INTEGER, &flag BOOLEAN DEFAULT TRUE } \
                   WITH SYNTAX { CODE &code [FLAG &flag] }\n";
    let input = module(&format!(
        "{classes}a C ::= {{ CODE 1.5 }}\nb C ::= {{ &code 1.5, &flag 1 }}\n\
         x INTEGER ::= 1.5\nR ::= REAL (1.5)"
    ));
    let tree = parse(&input).unwrap();

    assert_eq!(setting(object(&tree, "Foo", "a"), "&code"), &json!(1.5));
    assert_eq!(setting(object(&tree, "Foo", "b"), "&code"), &json!(1.5));
    assert_eq!(setting(object(&tree, "Foo", "b"), "&flag"), &json!(1));
    assert_eq!(
        named(&tree["modules"][0]["values"], "x")["value"],
        json!(1.5)
    );

    for (body, expected) in [
        (
            "a C ::= { CODE 1.5 }",
            "Setting '&code' of object 'a' in module 'Foo' is 1.5, which is not a value of \
             INTEGER, at line 3, column 1.",
        ),
        (
            "b C ::= { &code 1, &flag 1 }",
            "Setting '&flag' of object 'b' in module 'Foo' is 1, which is not a value of \
             BOOLEAN, at line 3, column 1.",
        ),
        (
            "x INTEGER ::= 1.5",
            "Value 'x' in module 'Foo' is 1.5, which is not a value of INTEGER, at line 3, \
             column 1.",
        ),
        (
            "x INTEGER ::= 2.0",
            "Value 'x' in module 'Foo' is 2.0, which is not a value of INTEGER, at line 3, \
             column 1.",
        ),
        (
            "T ::= SEQUENCE { m INTEGER DEFAULT 1.5e3 }",
            "The default of 'T.m' in module 'Foo' is 1500.0, which is not a value of INTEGER, \
             at line 3, column 18.",
        ),
        (
            "T ::= SEQUENCE { m INTEGER DEFAULT -0.0 }",
            "The default of 'T.m' in module 'Foo' is -0.0, which is not a value of INTEGER, at \
             line 3, column 18.",
        ),
        (
            "x INTEGER ::= 1.5\nT ::= ENUMERATED { a(x) }",
            "The number of item 'a' of 'T' in module 'Foo' is 'x' (1.5), which is not a value of \
             INTEGER, at line 4, column 20.",
        ),
    ] {
        assert_eq!(
            compile(&module(&format!("{classes}{body}")))
                .unwrap_err()
                .message,
            expected,
            "{body}"
        );
    }

    // A value of a REAL is a real number, or an integer.
    for body in [
        "r REAL ::= 1.5",
        "r REAL ::= 5",
        "r REAL ::= 0",
        "R ::= REAL (1.5)",
    ] {
        assert!(compile(&module(body)).is_ok(), "{body}");
    }

    // And a bound that is a real number is an error, not an integer.
    assert_eq!(
        compile(&module("r REAL ::= 1.5\nT ::= INTEGER (0..r)"))
            .unwrap_err()
            .message,
        "The bound 1.5 of a constraint is not an integer, in type 'T', at line 3, column 1."
    );
}

/// A parameterized class, object and object set have their dummy
/// parameters in the tree, as a parameterized type has, and an object
/// and a set the actual parameters their class is given: they were in
/// the tree as if plain, `po{C:x}` the same as `po`. A compiled class
/// never has them, so that `.asni` files are as they were.
#[test]
fn parameters_of_classes_objects_and_sets_are_in_the_tree() {
    let input = module(
        "C ::= CLASS { &id INTEGER UNIQUE, &o C OPTIONAL } WITH SYNTAX { ID &id [O &o] }\n\
         PC{T} ::= CLASS { &id INTEGER UNIQUE, &V T OPTIONAL }\n\
         po{C:x} C ::= { ID 1 O x }\nPSet{C:x} C ::= { x | { ID 9 } }\nplain C ::= { ID 5 }\n\
         p PC{INTEGER} ::= { &id 1 }\nPs PC{INTEGER} ::= { p }",
    );
    let tree = parse(&input).unwrap();
    let module = &tree["modules"][0];
    let named = |list: &str, name: &str| -> Value {
        module[list]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["name"] == name)
            .unwrap_or_else(|| panic!("{name}"))
            .clone()
    };
    let parameter = |name: &str, governor: Option<&str>| -> Value {
        match governor {
            Some(class) => json!({
                "kind": "Parameter",
                "name": name,
                "governor": { "kind": "ReferencedType", "name": class },
            }),
            None => json!({ "kind": "Parameter", "name": name }),
        }
    };

    assert_eq!(
        named("objects", "po")["parameters"],
        json!([parameter("x", Some("C"))])
    );
    assert_eq!(
        named("object_sets", "PSet")["parameters"],
        json!([parameter("x", Some("C"))])
    );
    assert_eq!(
        named("object_classes", "PC")["parameters"],
        json!([parameter("T", None)])
    );

    let integer = json!([{ "kind": "IntegerType" }]);

    assert_eq!(named("objects", "p")["actual_parameters"], integer);
    assert_eq!(named("object_sets", "Ps")["actual_parameters"], integer);

    for (list, name) in [("objects", "plain"), ("object_classes", "C")] {
        let node = named(list, name);

        assert!(node.get("parameters").is_none(), "{node}");
        assert!(node.get("actual_parameters").is_none(), "{node}");
    }

    // The same object with and without parameters is not the same.
    let (tree, plain) = (
        parse(&module_of("po{C:x} C ::= { ID 1 O x }")).unwrap(),
        parse(&module_of("po C ::= { ID 1 O x }")).unwrap(),
    );

    assert_ne!(tree, plain);

    // A compiled class has none, so the .asni of a parameterized class
    // is that of the same class without them.
    let compiled = |class: &str| -> Value {
        let input = Input::String(format!(
            "M DEFINITIONS ::= BEGIN\n{class} ::= CLASS {{ &id INTEGER }}\nEND\n"
        ));

        compile(&input).unwrap()["modules"][0]["object_classes"][0].clone()
    };

    assert!(compiled("PC{T}").get("parameters").is_none());
}

/// A module of a class `C` with a syntax, and `body`.
fn module_of(body: &str) -> Input {
    module(&format!(
        "C ::= CLASS {{ &id INTEGER UNIQUE, &o C OPTIONAL }} WITH SYNTAX {{ ID &id [O &o] }}\n{body}"
    ))
}

/// A string over lines is read without the line breaks and the spaces
/// around them (X.680 12.14) in a value assignment and a `DEFAULT` as
/// in an object, where they were syntax errors, and in braces, where
/// the line breaks and the spaces were kept.
#[test]
fn a_string_over_lines_is_read_the_same_everywhere() {
    let input = module(
        "C ::= CLASS { &s IA5String, &q Q OPTIONAL } WITH SYNTAX { S &s [Q &q] }\n\
         Q ::= SEQUENCE { a IA5String }\n\
         x IA5String ::= \"ab  \n   cd\"\n\
         y Q ::= { a \"ef\t\n  gh\" }\n\
         S ::= SEQUENCE { m IA5String DEFAULT \"ij \n kl\", n Q DEFAULT { a \"mn\n op\" } }\n\
         o C ::= { S \"qr\n st\" Q { a \"uv \n wx\" } }",
    );
    let tree = parse(&input).unwrap();
    let values = &tree["modules"][0]["values"];
    let members = &named(&tree["modules"][0]["types"], "S")["type"]["members"];
    let o = object(&tree, "Foo", "o");
    let inner = |value: &Value| value["members"][0]["value"].clone();

    assert_eq!(named(values, "x")["value"], json!("abcd"));
    assert_eq!(inner(&named(values, "y")["value"]), json!("efgh"));
    assert_eq!(members[0]["default"], json!("ijkl"));
    assert_eq!(inner(&members[1]["default"]), json!("mnop"));
    assert_eq!(setting(o, "&s"), &json!("qrst"));
    assert_eq!(inner(setting(o, "&q")), json!("uvwx"));
    assert!(compile(&input).is_ok());
}

/// A type written as the setting of a type field of an object, or as the
/// default of a type field of a class, is checked as the type of a type
/// assignment is: a value in it that is not of its type, a constraint of
/// a value of another type and two members of one name are errors, and a
/// name of a type in it that is not defined or imported is an
/// `UnknownType`, as that of the setting itself is. Each compiled in
/// silence, so that the README's "wherever it is written" was not so (A13
/// of review 7).
#[test]
fn types_in_objects_are_checked_as_types_are() {
    let class = "C ::= CLASS { &T, &id INTEGER }\n";

    for (body, message) in [
        (
            "c C ::= { &T SEQUENCE { b INTEGER DEFAULT TRUE }, &id 1 }",
            "The default of 'c.&T.b' in module 'Foo' is TRUE, which is not a value of INTEGER",
        ),
        (
            "c C ::= { &T INTEGER (0..TRUE), &id 1 }",
            "Expected an integer in a constraint, but got true, in the setting of 'c.&T' in \
             module 'Foo'",
        ),
        (
            "S C ::= { { &T SEQUENCE { a INTEGER DEFAULT TRUE }, &id 1 } }",
            "The default of 'S.&T.a' in module 'Foo' is TRUE, which is not a value of INTEGER",
        ),
        (
            "c C ::= { &T SEQUENCE { a INTEGER, a BOOLEAN }, &id 1 }",
            "Type 'c.&T' in module 'Foo' has two members named 'a', which a SEQUENCE may not \
             have (X.680 25.14)",
        ),
    ] {
        let error = compile(&module(&format!("{class}{body}"))).unwrap_err();

        assert!(error.message.starts_with(message), "{body}: {error}");
    }

    let error = compile(&module(
        "C ::= CLASS { &T DEFAULT SEQUENCE { a INTEGER DEFAULT TRUE }, &id INTEGER }",
    ))
    .unwrap_err();

    assert!(
        error
            .message
            .starts_with("The default of 'C.&T.a' in module 'Foo' is TRUE"),
        "{error}"
    );

    for body in [
        "c C ::= { &T SEQUENCE { b Q }, &id 1 }",
        "W ::= SEQUENCE { a INTEGER }\n\
         c C ::= { &T SEQUENCE { b INTEGER, COMPONENTS OF W, COMPONENTS OF Q }, &id 1 }",
    ] {
        let warnings = compile_to_asni_with_warnings(
            &module(&format!("{class}{body}")),
            &CompileOptions::default(),
        )
        .unwrap()
        .warnings;

        assert!(
            warnings.iter().any(|warning| warning.kind == "UnknownType"
                && warning
                    .message
                    .contains("names type 'Q', which is not defined or imported")),
            "{body}: {warnings:?}"
        );
    }
}
