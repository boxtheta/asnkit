// Copyright (c) 2025 BoxTheta
// SPDX-License-Identifier: Apache-2.0

//! `asnkitcc schema` writes a JSON Schema of JER or a DTD of XER of the
//! types of a specification, and refuses what a schema can not tell.
//! `tests/test_schema.py` holds what it writes to the vectors, with a
//! validator of each.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const SHAPES: &str = "Shapes DEFINITIONS AUTOMATIC TAGS ::= BEGIN
    Shape ::= CHOICE { circle Circle, square Square, ... }
    Circle ::= SEQUENCE { radius INTEGER (0..100), label UTF8String (SIZE (1..8)) OPTIONAL }
    Square ::= SEQUENCE { side REAL, color Color DEFAULT red }
    Color ::= ENUMERATED { red, green }
    Shapes ::= SEQUENCE (SIZE (1..10)) OF Shape
    Flags ::= BIT STRING (SIZE (4))
    Code ::= PrintableString (FROM (\"A\"..\"F\"))
    Tree ::= SEQUENCE { value INTEGER, children SEQUENCE OF Tree }
END
";

const OPEN: &str = "Open DEFINITIONS ::= BEGIN
    Known ::= SEQUENCE { kind INTEGER }
    Open ::= SEQUENCE { kind INTEGER, value [0] ANY }
END
";

const CLASH: &str = "Clash DEFINITIONS ::= BEGIN
    A ::= SEQUENCE { x INTEGER }
    B ::= SEQUENCE { x BOOLEAN }
END
";

const PAIRS: &str = "Pairs DEFINITIONS AUTOMATIC TAGS ::= BEGIN
    Pair ::= SET { left INTEGER (-5..5 | 10), right BOOLEAN OPTIONAL }
    Pairs ::= SEQUENCE (SIZE (2..4)) OF Pair
    Bytes ::= OCTET STRING (SIZE (16))
    Name ::= VisibleString (FROM (\"a\"..\"z\" | \"<\"))
    Flags ::= SEQUENCE OF BOOLEAN
END
";

fn run(folder: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_asnkitcc"))
        .current_dir(folder)
        .args(args)
        .env("PATH", "")
        .output()
        .unwrap()
}

/// What the command writes on standard output, which succeeds.
fn schema(folder: &Path, args: &[&str]) -> String {
    let output = run(folder, &[&["schema"][..], args].concat());

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout).unwrap()
}

/// The error the command fails with, after the warnings of the
/// compiler, which it tells first.
fn error(folder: &Path, args: &[&str]) -> String {
    let output = run(folder, args);

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());

    String::from_utf8(output.stderr)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with("warning: "))
        .map(|line| format!("{line}\n"))
        .collect()
}

fn folder() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();

    for (name, text) in [
        ("shapes.asn", SHAPES),
        ("open.asn", OPEN),
        ("clash.asn", CLASH),
        ("pairs.asn", PAIRS),
    ] {
        fs::write(folder.path().join(name), text).unwrap();
    }

    folder
}

/// The text without its spaces and line breaks, to look for what is in
/// it whatever the indentation.
fn compact(text: &str) -> String {
    // The white space between the tokens, and not that in a string, in
    // quotes, which a backslash in it does not end.
    let mut out = String::with_capacity(text.len());
    let mut quoted = false;
    let mut escaped = false;

    for c in text.chars() {
        if quoted {
            out.push(c);
            quoted = escaped || c != '"';
            escaped = !escaped && c == '\\';
        } else if c == '"' {
            out.push(c);
            quoted = true;
        } else if !c.is_whitespace() {
            out.push(c);
        }
    }

    out
}

#[test]
fn a_json_schema_of_jer() {
    let folder = folder();
    let text = schema(folder.path(), &["--format", "json-schema", "shapes.asn"]);
    let json = compact(&text);

    assert!(
        text.starts_with("{\n  \"$schema\": \"https://json-schema.org/draft/2020-12/schema\",\n")
    );
    // Every type, and no root.
    assert!(!json.contains("\"$ref\":\"#/$defs/Shape\",\"$defs\""));

    for wanted in [
        // A CHOICE with an extension marker takes any other name.
        r##""Shape":{"anyOf":[{"type":"object","properties":{"circle":{"$ref":"#/$defs/Circle"}},"required":["circle"],"additionalProperties":false}"##,
        r##""propertyNames":{"not":{"enum":["circle","square"]}}"##,
        r##""radius":{"type":"integer","minimum":0,"maximum":100}"##,
        // A member that may be left out may be null (X.697 27.3.4).
        r##""label":{"type":["string","null"],"minLength":1,"maxLength":8}"##,
        // A member with a default may be left out.
        r##""required":["radius"],"additionalProperties":false"##,
        r##""required":["side"]"##,
        r##""side":{"anyOf":[{"type":"number"},{"enum":["-0","INF","-INF","NaN"]}]}"##,
        r##""Color":{"enum":["red","green"]}"##,
        r##""Shapes":{"type":"array","items":{"$ref":"#/$defs/Shape"},"minItems":1,"maxItems":10}"##,
        // A BIT STRING of one size is its bytes alone.
        r##""Flags":{"type":"string","pattern":"^(?:[0-9A-Fa-f]{2}){1}$"}"##,
        r##""Code":{"type":"string","pattern":"^[A-F]*$"}"##,
        r##""children":{"type":"array","items":{"$ref":"#/$defs/Tree"}}"##,
    ] {
        assert!(json.contains(&compact(wanted)), "{wanted} not in {text}");
    }
}

#[test]
fn the_types_given_and_those_they_refer_to() {
    let folder = folder();
    let json = compact(&schema(
        folder.path(),
        &["--format", "json-schema", "-t", "Shapes", "shapes.asn"],
    ));

    assert!(json.contains(r##""$ref":"#/$defs/Shapes","$defs":{"Shapes":"##));

    for name in ["Shape", "Circle", "Square", "Color"] {
        assert!(json.contains(&format!("\"{name}\":{{")), "{name}");
    }

    for name in ["Flags", "Tree"] {
        assert!(!json.contains(&format!("\"{name}\":{{")), "{name}");
    }

    let both = compact(&schema(
        folder.path(),
        &[
            "--format",
            "json-schema",
            "-t",
            "Shapes.Flags",
            "-t",
            "Code",
            "shapes.asn",
        ],
    ));

    assert!(both.contains(r##""anyOf":[{"$ref":"#/$defs/Flags"},{"$ref":"#/$defs/Code"}]"##));
    assert!(
        error(
            folder.path(),
            &["schema", "--format", "dtd", "-t", "Nothing", "shapes.asn"]
        )
        .starts_with("error: no type 'Nothing' in the specification")
    );
}

#[test]
fn a_dtd_of_xer() {
    let folder = folder();
    let text = schema(folder.path(), &["--format", "dtd", "shapes.asn"]);

    assert!(text.starts_with("<!-- schema generated by asnkit from shapes.asn -->\n"));
    assert!(text.contains(
        "<!-- The root elements: Shape, Circle, Square, Color, Shapes, Flags, Code, Tree. -->\n"
    ));

    for wanted in [
        // An element before those in it.
        "<!ELEMENT Shape (circle|square)>\n<!ELEMENT circle (radius, label?)>\n",
        "<!ELEMENT radius (#PCDATA)>\n",
        "<!ELEMENT label (#PCDATA|nul|soh|",
        "<!ELEMENT square (side, color?)>\n",
        "<!ELEMENT side (#PCDATA|PLUS-INFINITY|MINUS-INFINITY|NOT-A-NUMBER)*>\n",
        "<!ELEMENT color (red|green)>\n<!ELEMENT red EMPTY>\n<!ELEMENT green EMPTY>\n",
        // The items of a CHOICE have no element of their own (X.693 9.3.6).
        "<!ELEMENT Shapes (circle|square)+>\n",
        "<!ELEMENT Flags (#PCDATA)>\n",
        // A PrintableString has no control characters.
        "<!ELEMENT Code (#PCDATA)>\n",
        "<!ELEMENT Tree (value, children)>\n<!ELEMENT value (#PCDATA)>\n<!ELEMENT children (Tree)*>\n",
    ] {
        assert!(text.contains(wanted), "{wanted} not in {text}");
    }

    // Each element is declared once.
    assert_eq!(text.matches("<!ELEMENT circle ").count(), 1);
}

#[test]
fn the_format_is_told_by_the_extension_of_the_output() {
    let folder = folder();
    let path = folder.path();

    schema(path, &["-o", "shapes.dtd", "shapes.asn"]);
    schema(path, &["-o", "shapes.schema.json", "shapes.asn"]);

    assert!(
        fs::read_to_string(path.join("shapes.dtd"))
            .unwrap()
            .contains("<!ELEMENT Tree ")
    );
    assert!(
        fs::read_to_string(path.join("shapes.schema.json"))
            .unwrap()
            .contains("\"$defs\"")
    );
    assert!(
        error(path, &["schema", "shapes.asn"]).starts_with("error: give the format with --format")
    );
    assert!(
        error(path, &["schema", "--format", "yaml", "shapes.asn"])
            .starts_with("error: unknown format 'yaml'")
    );
    assert!(
        error(path, &["compile", "--format", "dtd", "shapes.asn"])
            .starts_with("error: --format and --skip-unsupported are for schema.")
    );
    assert!(
        error(path, &["compile", "-t", "Shape", "shapes.asn"])
            .starts_with("error: --type is for convert and schema.")
    );
}

#[test]
fn a_choice_that_is_an_item_of_itself_is_a_model_group() {
    let folder = folder();
    let path = folder.path();

    fs::write(
        path.join("tree.asn"),
        "Tree DEFINITIONS AUTOMATIC TAGS ::= BEGIN
    Node ::= CHOICE { leaf INTEGER, group SEQUENCE SIZE (1..MAX) OF Node }
    Forest ::= SEQUENCE OF Node
END
",
    )
    .unwrap();

    let text = schema(path, &["--format", "xsd", "-t", "Forest", "tree.asn"]);

    for wanted in [
        // An item that is a CHOICE has no element of its own: it is the
        // model group of its type, which can have itself in it.
        "<xs:complexType name=\"Forest\">\n    <xs:sequence>\n      <xs:group ref=\"Node\" \
         minOccurs=\"0\" maxOccurs=\"unbounded\"/>\n",
        "<xs:group name=\"Node\">\n    <xs:choice>\n      <xs:element name=\"leaf\" \
         type=\"xs:integer\"/>\n      <xs:element name=\"group\">\n",
        "<xs:group ref=\"Node\" minOccurs=\"1\" maxOccurs=\"unbounded\"/>",
    ] {
        assert!(text.contains(wanted), "{wanted} not in {text}");
    }
}

#[test]
fn a_type_given_tells_why_what_it_refers_to_is_left_out() {
    let folder = folder();
    let path = folder.path();

    fs::write(
        path.join("holder.asn"),
        "Holder DEFINITIONS ::= BEGIN
    Outer ::= SEQUENCE { holder Holder }
    Holder ::= SEQUENCE { open Open }
    Open ::= SEQUENCE { kind INTEGER, value [0] ANY }
END
",
    )
    .unwrap();

    for format in ["json-schema", "xsd"] {
        assert_eq!(
            error(
                path,
                &[
                    "schema",
                    "--format",
                    format,
                    "--skip-unsupported",
                    "-t",
                    "Outer",
                    "holder.asn"
                ]
            ),
            "error: Outer refers to Holder, which refers to Open, which a schema can not tell: \
             Open.value: an ANY or an open type, of which the codec needs the type, which no \
             schema has.\n"
        );
    }
}

#[test]
fn what_a_schema_can_not_tell_is_refused() {
    let folder = folder();
    let path = folder.path();

    for format in ["json-schema", "xsd", "dtd"] {
        assert_eq!(
            error(path, &["schema", "--format", format, "open.asn"]),
            "error: Open.value: an ANY or an open type, of which the codec needs the type, which \
             no schema has.\n"
        );

        // Or left out, with a warning.
        let output = run(
            path,
            &[
                "schema",
                "--format",
                format,
                "--skip-unsupported",
                "open.asn",
            ],
        );
        let text = String::from_utf8(output.stdout).unwrap();

        assert!(output.status.success());
        assert!(text.contains("Known"));
        assert!(!text.contains("Open\""));
        assert_eq!(
            String::from_utf8(output.stderr).unwrap(),
            "warning: Open is left out: Open.value: an ANY or an open type, of which the codec \
             needs the type, which no schema has.\n"
        );

        // But not when it is asked for.
        assert!(
            error(
                path,
                &[
                    "schema",
                    "--format",
                    format,
                    "--skip-unsupported",
                    "-t",
                    "Open",
                    "open.asn"
                ]
            )
            .starts_with("error: Open.value: an ANY")
        );
    }

    // A JSON Schema has no names of elements.
    schema(path, &["--format", "json-schema", "clash.asn"]);

    assert_eq!(
        error(path, &["schema", "--format", "dtd", "clash.asn"]),
        "error: B.x: the element <x> is (true|false) here and (#PCDATA) at A.x, which a DTD can \
         not tell apart, as it has one declaration for each name.\n"
    );
    assert!(
        schema(path, &["--format", "dtd", "-t", "B", "clash.asn"])
            .contains("<!ELEMENT x (true|false)>")
    );
}

#[test]
fn an_xml_schema_of_xer() {
    let folder = folder();
    let path = folder.path();
    let text = schema(path, &["--format", "xsd", "pairs.asn"]);

    assert!(text.starts_with(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- schema generated by asnkit from \
         pairs.asn -->\n"
    ));

    for wanted in [
        "<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\">\n  <xs:element name=\"Pair\" \
         type=\"Pair\"/>\n",
        // The members of a SET in any order.
        "<xs:complexType name=\"Pair\">\n    <xs:all>\n      <xs:element name=\"left\">\n",
        "<xs:union>\n            <xs:simpleType>\n              <xs:restriction \
         base=\"xs:integer\">\n                <xs:minInclusive value=\"-5\"/>\n                \
         <xs:maxInclusive value=\"5\"/>\n",
        "<xs:element name=\"right\" minOccurs=\"0\">\n        <xs:complexType>\n          \
         <xs:choice>\n            <xs:element name=\"true\" type=\"_Empty\"/>\n",
        "<xs:element name=\"Pair\" type=\"Pair\" minOccurs=\"2\" maxOccurs=\"4\"/>",
        "<xs:restriction base=\"xs:hexBinary\">\n      <xs:length value=\"16\"/>",
        "<xs:pattern value=\"[&lt;a-z]*\"/>",
        // The items that are BOOLEAN have no element of their own.
        "<xs:complexType name=\"Flags\">\n    <xs:sequence>\n      <xs:choice minOccurs=\"0\" \
         maxOccurs=\"unbounded\">\n        <xs:element name=\"true\" type=\"_Empty\"/>\n",
        "<xs:complexType name=\"_Empty\"/>\n</xs:schema>\n",
    ] {
        assert!(text.contains(wanted), "{wanted} not in {text}");
    }

    // The elements of a member are its own: what a DTD can not tell.
    let clash = schema(path, &["--format", "xsd", "clash.asn"]);

    assert!(clash.contains("<xs:element name=\"x\" type=\"xs:integer\"/>"));
    assert!(
        clash.contains("<xs:element name=\"x\">\n        <xs:complexType>\n          <xs:choice>")
    );

    schema(path, &["-o", "pairs.xsd", "pairs.asn"]);

    assert!(
        fs::read_to_string(path.join("pairs.xsd"))
            .unwrap()
            .contains("<xs:all>")
    );
    assert_eq!(
        error(path, &["schema", "--format", "xsd", "open.asn"]),
        "error: Open.value: an ANY or an open type, of which the codec needs the type, which \
         no schema has.\n"
    );
}

#[test]
fn the_comment_is_what_made_it_or_the_pragma_schema_comment() {
    let folder = folder();
    let path = folder.path();
    let text = schema(
        path,
        &["--format", "json-schema", "shapes.asn", "pairs.asn"],
    );

    assert!(
        text.contains("\"$comment\": \"schema generated by asnkit from shapes.asn, pairs.asn\"")
    );

    fs::write(
        path.join("greeter.asn"),
        "--@ schema_comment = Greeter v1\n\
         Greeter DEFINITIONS ::= BEGIN\nHello ::= INTEGER\nEND\n\
         --@ schema_comment = Other\n\
         Other DEFINITIONS ::= BEGIN\nBye ::= BOOLEAN\nEND\n\
         Plain DEFINITIONS ::= BEGIN\nNone ::= BOOLEAN\nEND\n",
    )
    .unwrap();

    // Those of the modules of the types, a line each.
    let text = schema(path, &["--format", "json-schema", "greeter.asn"]);
    assert!(
        text.contains("\"$comment\": \"Greeter v1\\nOther\""),
        "{text}"
    );

    let text = schema(
        path,
        &["--format", "json-schema", "-t", "Bye", "greeter.asn"],
    );
    assert!(text.contains("\"$comment\": \"Other\""), "{text}");

    let text = schema(
        path,
        &["--format", "json-schema", "-t", "None", "greeter.asn"],
    );
    assert!(text.contains("\"$comment\": \"schema generated by asnkit from greeter.asn\""));

    let text = schema(path, &["--format", "dtd", "-t", "Hello", "greeter.asn"]);
    assert!(text.starts_with("<!-- Greeter v1 -->\n"), "{text}");

    let text = schema(path, &["--format", "xsd", "-t", "Hello", "greeter.asn"]);
    assert!(text.contains("\n<!-- Greeter v1 -->\n"), "{text}");

    // An .asni file has no pragmas.
    let output = run(path, &["compile", "-o", "greeter.asni", "greeter.asn"]);
    assert!(output.status.success());

    let text = schema(path, &["--format", "dtd", "greeter.asni"]);
    assert!(text.starts_with("<!-- schema generated by asnkit from greeter.asn -->\n"));

    // A comment of XML has no `--`, which the name of a file can have.
    fs::write(
        path.join("a---b.asn"),
        "D DEFINITIONS ::= BEGIN\nA ::= INTEGER\nEND\n",
    )
    .unwrap();

    let text = schema(path, &["--format", "dtd", "a---b.asn"]);
    assert!(
        text.starts_with("<!-- schema generated by asnkit from a- - -b.asn -->\n"),
        "{text}"
    );
}

const UNITS: &str = "\
Units DEFINITIONS AUTOMATIC TAGS ::= BEGIN
    G ::= SEQUENCE { a INTEGER, ..., [[ b INTEGER, d BOOLEAN OPTIONAL ]], e INTEGER OPTIONAL, ..., c INTEGER }
    H ::= SET { a INTEGER, ..., b INTEGER, e INTEGER OPTIONAL }
    O ::= SEQUENCE { a INTEGER, ..., b INTEGER OPTIONAL, c INTEGER DEFAULT 1 }
    LZ ::= SEQUENCE OF z NULL
END
";

/// An addition that must be there is so only in a value that has it, an
/// addition of its group or one after it (X.680 25.13, 25.15), and an
/// item that is a NULL is named after its type (X.680 26.4, Table 5).
#[test]
fn an_addition_is_there_with_those_before_it() {
    let folder = folder();

    fs::write(folder.path().join("units.asn"), UNITS).unwrap();

    let dtd = schema(folder.path(), &["--format", "dtd", "units.asn"]);

    for wanted in [
        "<!ELEMENT G (a, (b, d?, (e?)?)?, c)>\n",
        "<!ELEMENT H (a, (b, (e?)?)?)>\n",
        // Additions that may all be left out are as they were.
        "<!ELEMENT O (a, b?, c?)>\n",
        "<!ELEMENT LZ (NULL)*>\n",
    ] {
        assert!(dtd.contains(wanted), "{wanted} not in {dtd}");
    }

    let json = compact(&schema(
        folder.path(),
        &["--format", "json-schema", "units.asn"],
    ));

    // Unless it is null, which is that it is not there (X.697 27.3.4).
    let unless_null = |name: &str| {
        format!(
            r#""{name}":{{"anyOf":[{{"required":["b"]}},{{"properties":{{"{name}":{{"type":"null"}}}}}}]}}"#
        )
    };

    for wanted in [
        format!(
            r#""required":["a","c"],"dependentSchemas":{{{},{}}}"#,
            unless_null("d"),
            unless_null("e")
        ),
        format!(
            r#""required":["a"],"dependentSchemas":{{{}}}"#,
            unless_null("e")
        ),
    ] {
        assert!(json.contains(&wanted), "{wanted} not in {json}");
    }

    assert_eq!(json.matches("dependentSchemas").count(), 2, "{json}");
    assert!(!json.contains("dependentRequired"), "{json}");

    let xsd = compact(&schema(folder.path(), &["--format", "xsd", "units.asn"]));

    for wanted in [
        concat!(
            r#"<xs:elementname="a"type="xs:integer"/><xs:sequenceminOccurs="0">"#,
            r#"<xs:elementname="b"type="xs:integer"/>"#,
        ),
        concat!(
            r#"<xs:sequenceminOccurs="0"><xs:elementname="e"type="xs:integer"minOccurs="0"/>"#,
            r#"</xs:sequence></xs:sequence><xs:elementname="c"type="xs:integer"/>"#,
        ),
        // An `all` has elements only.
        concat!(
            r#"<xs:all><xs:elementname="a"type="xs:integer"/>"#,
            r#"<xs:elementname="b"type="xs:integer"minOccurs="0"/>"#,
        ),
        r#"<xs:elementname="NULL"minOccurs="0"maxOccurs="unbounded">"#,
    ] {
        assert!(xsd.contains(wanted), "{wanted} not in {xsd}");
    }
}

const STRINGS: &str = "Strings DEFINITIONS AUTOMATIC TAGS ::= BEGIN
    Document ::= SEQUENCE {
        format UTF8String (\"example.doc\"),
        kind   UTF8String (\"a\" | \"b\"),
        name   UTF8String (SIZE (1..8))
    }
    Kind ::= IA5String (\"b\" | \"a\")
    v UTF8String ::= \"hi\"
    ByName ::= UTF8String (v | \"x\")
    Short ::= PrintableString ((\"a\" | \"bb\" | \"ccc\") ^ SIZE (1..2))
    Except ::= VisibleString ((\"a\" | \"b\" | \"c\") EXCEPT \"b\")
    Open ::= UTF8String (\"a\" | \"b\", ...)
    Ref ::= Kind
    Narrower ::= Kind (\"a\")
    Holder ::= SEQUENCE { kind Kind, sized Kind (SIZE (1)) }
END
";

/// What the command writes on standard output, and the warnings of the
/// schema, without those of the compiler, which it succeeds with.
fn schema_and_warnings(folder: &Path, args: &[&str]) -> (String, Vec<String>) {
    let output = run(folder, &[&["schema", "--quiet"][..], args].concat());

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let warnings = String::from_utf8(output.stderr)
        .unwrap()
        .lines()
        .map(|line| line.strip_prefix("warning: ").unwrap().to_string())
        .filter(|line| !line.contains("which no runtime checks"))
        .collect();

    (String::from_utf8(output.stdout).unwrap(), warnings)
}

/// Single values of a restricted character string type, which no
/// runtime checks, are told by the JSON Schema as `const` or `enum`,
/// and by the XML Schema as `xs:enumeration`, with the size and the
/// alphabet, unless the constraint is extensible.
#[test]
fn the_single_values_of_a_string() {
    let folder = folder();
    let path = folder.path();

    fs::write(path.join("strings.asn"), STRINGS).unwrap();

    let (text, warnings) = schema_and_warnings(path, &["--format", "json-schema", "strings.asn"]);
    let json = compact(&text);

    for wanted in [
        // The example of the issue.
        r##""format":{"type":"string","const":"example.doc"}"##,
        r##""kind":{"type":"string","enum":["a","b"]}"##,
        r##""name":{"type":"string","minLength":1,"maxLength":8}"##,
        // In order, each once, and by reference.
        r##""Kind":{"type":"string","pattern":"^[\\u0000-\\u007f]*$","enum":["a","b"]}"##,
        r##""ByName":{"type":"string","enum":["hi","x"]}"##,
        // Of the size, and not of the values taken away.
        r##""Short":{"type":"string","minLength":1,"maxLength":2,"pattern":"^[A-Za-z0-9 '()+,\\-./:=?]*$","enum":["a","bb"]}"##,
        r##""Except":{"type":"string","pattern":"^[ -~]*$","enum":["a","c"]}"##,
        // An extensible constraint permits any other value.
        r##""Open":{"type":"string"}"##,
        // A reference to a type with them is that type, unless it has
        // others.
        r##""Ref":{"$ref":"#/$defs/Kind"}"##,
        r##""Narrower":{"type":"string","pattern":"^[\\u0000-\\u007f]*$","const":"a"}"##,
        r##""kind":{"$ref":"#/$defs/Kind"}"##,
        r##""sized":{"type":"string","minLength":1,"maxLength":1,"pattern":"^[\\u0000-\\u007f]*$","enum":["a","b"]}"##,
    ] {
        assert!(json.contains(&compact(wanted)), "{wanted} not in {text}");
    }

    assert_eq!(warnings, Vec::<String>::new());

    let (text, warnings) = schema_and_warnings(path, &["--format", "xsd", "strings.asn"]);

    for wanted in [
        "<xs:element name=\"format\">\n        <xs:simpleType>\n          <xs:restriction \
         base=\"xs:string\">\n            <xs:enumeration value=\"example.doc\"/>\n",
        "<xs:element name=\"kind\">\n        <xs:simpleType>\n          <xs:restriction \
         base=\"xs:string\">\n            <xs:enumeration value=\"a\"/>\n            \
         <xs:enumeration value=\"b\"/>\n",
        // A string that may have control characters, but of values that
        // have none, is text alone.
        "<xs:simpleType name=\"Kind\">\n    <xs:restriction base=\"xs:string\">\n      \
         <xs:enumeration value=\"a\"/>\n      <xs:enumeration value=\"b\"/>\n",
        "<xs:simpleType name=\"Short\">\n    <xs:restriction base=\"xs:string\">\n      \
         <xs:minLength value=\"1\"/>\n      <xs:maxLength value=\"2\"/>\n      <xs:pattern \
         value=\"[A-Za-z0-9 '()+,\\-./:=?]*\"/>\n      <xs:enumeration value=\"a\"/>\n      \
         <xs:enumeration value=\"bb\"/>\n",
        "<xs:complexType mixed=\"true\" name=\"Open\">",
    ] {
        assert!(text.contains(wanted), "{wanted} not in {text}");
    }

    // What the XML Schema can not tell of a string that may have control
    // characters, its size here, and what a DTD can not tell, is told.
    assert_eq!(
        warnings,
        [
            "Document.name: the XML Schema does not tell the SIZE of the string, as it may have \
             control characters, which XER writes as elements (X.680 12.15.5), and its text is \
             then not told."
        ]
    );

    let (_, warnings) =
        schema_and_warnings(path, &["--format", "dtd", "-t", "Document", "strings.asn"]);

    // Once, as a DTD tells no constraint of any type.
    assert_eq!(
        warnings,
        [DTD_TELLS_NO_CONSTRAINT.replace("{path}", "Document.format")]
    );
}

/// What `asnkitcc schema` tells, once, of a DTD of types with constraints
/// of their values, with the path of the first.
const DTD_TELLS_NO_CONSTRAINT: &str = "The DTD tells no constraint of the values of the types, as it tells no text: not the \
     ranges, the sizes, the permitted alphabets, the single values nor the values of a REAL, \
     which the JSON Schema and the XML Schema tell as far as they can; the first it leaves out \
     is of {path}.";

/// A single value with a control character, which XER writes as an
/// element (X.680 12.15.5), leaves the type mixed content, of which the
/// XML Schema tells neither the values nor the size, which is told.
#[test]
fn single_values_with_a_control_character() {
    let folder = folder();
    let path = folder.path();

    fs::write(
        path.join("bel.asn"),
        "Bel DEFINITIONS ::= BEGIN\n\
         Bel ::= IA5String (\"a\" | \"b\u{7}\") (SIZE (1..2))\n\
         Tab ::= IA5String (\"a\" | \"b\tc\")\n\
         END\n",
    )
    .unwrap();

    let (text, warnings) = schema_and_warnings(path, &["--format", "xsd", "bel.asn"]);

    assert!(
        text.contains("<xs:complexType mixed=\"true\" name=\"Bel\">"),
        "{text}"
    );
    // A tab is no control character of XER.
    assert!(
        text.contains(
            "<xs:simpleType name=\"Tab\">\n    <xs:restriction base=\"xs:string\">\n      \
             <xs:enumeration value=\"a\"/>\n      <xs:enumeration value=\"b&#x9;c\"/>\n"
        ),
        "{text}"
    );
    assert_eq!(
        warnings,
        [
            "Bel: the XML Schema does not tell the SIZE and the single values of the string, as \
             it may have control characters, which XER writes as elements (X.680 12.15.5), and \
             its text is then not told."
        ]
    );

    let (text, _) = schema_and_warnings(path, &["--format", "json-schema", "bel.asn"]);

    assert!(
        compact(&text).contains(r#""enum":["a","b\u0007"]"#),
        "{text}"
    );
}

const REALS: &str = "Reals DEFINITIONS AUTOMATIC TAGS ::= BEGIN
    Range ::= REAL (0..10)
    Open ::= REAL (0<..<10)
    Positive ::= REAL (0<..MAX)
    PositiveFinite ::= REAL (0<..<PLUS-INFINITY)
    Finite ::= REAL (MIN<..<PLUS-INFINITY)
    Negative ::= REAL (MIN..<0)
    Union ::= REAL (-1.5..2.25 | 7 | 20..30)
    Extensible ::= REAL (0..10, ...)
    Infinity ::= REAL (PLUS-INFINITY)
    MinusZero ::= REAL (-0)
    Except ::= REAL (0..10 EXCEPT 5)
    Serial ::= REAL (0..10) (5..20)
    Narrower ::= Range (1..3)
    Large ::= REAL (1e300 | 5e-324 | 0.1)
    Parts ::= REAL (WITH COMPONENTS { mantissa (1..5), base (2), exponent (0..3) })
    Measure ::= SEQUENCE { r REAL (0..10), f Parts OPTIONAL }
END
";

/// The values of a REAL, which no runtime checks, are told by the JSON
/// Schema as the bounds of its numbers and its special values, in the
/// order of X.680 51.4.2 NOTE, in which minus zero is less than plus zero
/// and NOT-A-NUMBER is the greatest, and by the XML Schema as which of
/// the elements of the special values it has. What they may have that
/// the REAL does not is told.
#[test]
fn the_values_of_a_real() {
    let folder = folder();
    let path = folder.path();

    fs::write(path.join("reals.asn"), REALS).unwrap();

    let (text, warnings) = schema_and_warnings(path, &["--format", "json-schema", "reals.asn"]);
    let json = compact(&text);

    for wanted in [
        // Plus zero, and not minus zero, which is less (51.4.2 NOTE).
        r##""Range":{"type":"number","minimum":0,"maximum":10}"##,
        r##""Open":{"type":"number","exclusiveMinimum":0,"exclusiveMaximum":10}"##,
        // MAX is NOT-A-NUMBER, which exceeds PLUS-INFINITY.
        r##""Positive":{"anyOf":[{"type":"number","exclusiveMinimum":0},{"enum":["INF","NaN"]}]}"##,
        r##""PositiveFinite":{"type":"number","exclusiveMinimum":0}"##,
        r##""Finite":{"anyOf":[{"type":"number"},{"const":"-0"}]}"##,
        // Minus zero is less than plus zero.
        r##""Negative":{"anyOf":[{"type":"number","exclusiveMaximum":0},{"enum":["-0","-INF"]}]}"##,
        // Of which -1.5..2.25 has minus zero.
        r##""Union":{"anyOf":[{"type":"number","minimum":-1.5,"maximum":2.25},{"type":"number","minimum":7,"maximum":7},{"type":"number","minimum":20,"maximum":30},{"const":"-0"}]}"##,
        r##""Extensible":{"anyOf":[{"type":"number"},{"enum":["-0","INF","-INF","NaN"]}]}"##,
        r##""Infinity":{"const":"INF"}"##,
        r##""MinusZero":{"const":"-0"}"##,
        // 5 is of base 10, and that of base 2 is not left out (X.680
        // 21.3, 21.8), which is told.
        r##""Except":{"type":"number","minimum":0,"maximum":10}"##,
        r##""Serial":{"type":"number","minimum":5,"maximum":10}"##,
        r##""Narrower":{"type":"number","minimum":1,"maximum":3}"##,
        r##""Large":{"anyOf":[{"type":"number","minimum":5e-324,"maximum":5e-324},{"type":"number","minimum":0.1,"maximum":0.1},{"type":"number","minimum":1e300,"maximum":1e300}]}"##,
        // Of a WITH COMPONENTS, the numbers but the zeros (X.680 21.5
        // NOTE 2), which is told.
        r##""Parts":{"anyOf":[{"type":"number","exclusiveMaximum":0},{"type":"number","exclusiveMinimum":0}]}"##,
        r##""r":{"type":"number","minimum":0,"maximum":10}"##,
    ] {
        assert!(json.contains(&compact(wanted)), "{wanted} not in {text}");
    }

    assert_eq!(warnings, [inexact("Except"), inexact("Parts")]);

    let (text, warnings) = schema_and_warnings(
        path,
        &[
            "--format",
            "xsd",
            "-t",
            "Measure",
            "-t",
            "Infinity",
            "-t",
            "Finite",
            "-t",
            "Except",
            "reals.asn",
        ],
    );

    for wanted in [
        // No special value: text alone.
        "<xs:element name=\"r\">\n        <xs:complexType mixed=\"true\"/>\n",
        "<xs:complexType mixed=\"true\" name=\"Infinity\">\n    <xs:choice minOccurs=\"0\">\n      \
         <xs:element name=\"PLUS-INFINITY\" type=\"_Empty\"/>\n    </xs:choice>\n",
        "<xs:complexType mixed=\"true\" name=\"Finite\"/>",
    ] {
        assert!(text.contains(wanted), "{wanted} not in {text}");
    }

    let numbers = |path: &str| {
        format!(
            "{path}: the XML Schema does not tell which numbers the REAL permits, as XER writes \
             its special values as elements (X.680 21.6), and its text, in mixed content, is \
             then not told."
        )
    };

    // Once each, and not of `Finite`, which has every number. Of none
    // that it may permit special values the REAL does not, as none has
    // any.
    assert_eq!(
        warnings,
        [
            numbers("Measure.r"),
            numbers("Infinity"),
            numbers("Except"),
            numbers("Parts"),
        ]
    );

    // Once of all the types.
    let (_, warnings) =
        schema_and_warnings(path, &["--format", "dtd", "-t", "Measure", "reals.asn"]);

    assert_eq!(
        warnings,
        [DTD_TELLS_NO_CONSTRAINT.replace("{path}", "Measure.r")]
    );
}

/// A REAL with a constraint that has an extension marker may have values
/// its root does not have, but only those of the root of the type the
/// constraint is applied to (X.680 50.11, I.4.2.3): `REAL (0 | WITH COMPONENTS {..., base (10)})
/// (0, ...)` is a number, as the compiler holds it of its JER-visible
/// constraints, of which the extensible one is not (X.697 7.2.2 g), and
/// the JSON Schema and the XML Schema have no special value of it, in a
/// CHOICE that is UNWRAPPED or not, whose decoder gives a string to the
/// string. `REAL (0, ...)` may have any value.
#[test]
fn an_extensible_real_has_the_values_of_the_type_its_constraint_is_applied_to() {
    let folder = folder();
    let path = folder.path();

    fs::write(
        path.join("extensible.asn"),
        "Extensible DEFINITIONS AUTOMATIC TAGS ::= BEGIN
    Number ::= REAL (0 | WITH COMPONENTS {..., base (10)})
    A ::= REAL (0 | WITH COMPONENTS {..., base (10)}) (0, ...)
    B ::= REAL (0 | WITH COMPONENTS {..., base (10)}) (MINUS-INFINITY<..<PLUS-INFINITY, ...)
    C ::= Number (0, ...)
    D ::= REAL (0..10) (5, ...)
    E ::= REAL (0, ...)
    T ::= [JER:UNWRAPPED] CHOICE {
        number REAL (0 | WITH COMPONENTS {..., base (10)}) (0, ...),
        string UTF8String
    }
END
",
    )
    .unwrap();

    let (text, warnings) =
        schema_and_warnings(path, &["--format", "json-schema", "extensible.asn"]);
    let json = compact(&text);
    let number =
        r##"{"anyOf":[{"type":"number","exclusiveMaximum":0},{"type":"number","minimum":0}]}"##;

    for wanted in [
        format!(r##""A":{number}"##),
        format!(r##""B":{number}"##),
        format!(r##""C":{number}"##),
        r##""D":{"type":"number","minimum":0,"maximum":10}"##.to_string(),
        r##""E":{"anyOf":[{"type":"number"},{"enum":["-0","INF","-INF","NaN"]}]}"##.to_string(),
        format!(r##""T":{{"anyOf":[{number},{{"type":"string"}}]}}"##),
    ] {
        assert!(json.contains(&compact(&wanted)), "{wanted} not in {text}");
    }

    // Of a WITH COMPONENTS, which may permit fewer numbers.
    assert_eq!(
        warnings,
        [
            inexact("Number"),
            inexact("A"),
            inexact("B"),
            inexact("C"),
            inexact("T.number")
        ]
    );

    let (text, _) = schema_and_warnings(
        path,
        &["--format", "xsd", "-t", "A", "-t", "E", "extensible.asn"],
    );

    assert!(
        text.contains("<xs:complexType mixed=\"true\" name=\"A\"/>"),
        "{text}"
    );
    assert!(
        text.contains("<xs:complexType mixed=\"true\" name=\"E\">"),
        "{text}"
    );

    // The decoder of JER gives the strings of the special values to the
    // string, and the number -0 is plus zero (X.697 23.3).
    for (json, xer) in [
        ("\"INF\"", "<T><string>INF</string></T>"),
        ("\"-0\"", "<T><string>-0</string></T>"),
        ("\"NaN\"", "<T><string>NaN</string></T>"),
        ("-0", "<T><number>0</number></T>"),
    ] {
        fs::write(path.join("value.json"), json).unwrap();

        let output = run(
            path,
            &[
                "convert",
                "--quiet",
                "-t",
                "T",
                "--to",
                "xer",
                "-i",
                "value.json",
                "extensible.asn",
            ],
        );

        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim_end(), xer);
    }
}

/// What `asnkitcc schema` tells of a REAL of which the JSON Schema may
/// have more values than the REAL.
fn inexact(path: &str) -> String {
    format!(
        "{path}: the JSON Schema may permit values the REAL does not, of those the compiler \
         could not tell apart: a value it does not read, a WITH COMPONENTS, of which it has \
         only that the REAL is a number but zero (X.680 21.5 NOTE 2), a number left out with \
         EXCEPT, which leaves in the same number of the other base (X.680 21.3, 21.8), or a \
         number written with more digits than the double it is held as, which is that of \
         numbers near it too."
    )
}

/// What is not known is never left out of the values: a user-defined
/// constraint, and a value in braces, which the compiler does not read,
/// and what an intersection with them has. And a number that is written
/// with more precision than a double has is no error, as its range has
/// the double.
#[test]
fn what_the_compiler_does_not_know_is_never_left_out() {
    let folder = folder();
    let path = folder.path();

    fs::write(
        path.join("unknown.asn"),
        "Unknown DEFINITIONS AUTOMATIC TAGS ::= BEGIN
    X ::= REAL (CONSTRAINED BY {})
    Y ::= REAL (0..10 EXCEPT (5 ^ INCLUDES X))
    Z ::= REAL (0..10 EXCEPT { mantissa 1, base 10, exponent 0 })
    A ::= REAL (0.1<..<0.1000000000000000001)
END
",
    )
    .unwrap();

    let (text, warnings) = schema_and_warnings(path, &["--format", "json-schema", "unknown.asn"]);
    let json = compact(&text);

    for wanted in [
        r##""Y":{"type":"number","minimum":0,"maximum":10}"##,
        r##""Z":{"type":"number","minimum":0,"maximum":10}"##,
        r##""A":{"type":"number","minimum":0.1,"maximum":0.1}"##,
    ] {
        assert!(json.contains(&compact(wanted)), "{wanted} not in {text}");
    }

    // After that of the compiler, of the number it holds as a double.
    assert!(warnings[0].contains("is held as 1e-1, the double of IEEE 754 nearest it"));
    assert_eq!(warnings[1..], [inexact("Y"), inexact("Z"), inexact("A")]);
}

/// A specification of a version before 2.2, of 2.0.0-rc9 here, has the
/// constraint of a REAL as it is written, and not its values, which a
/// schema does not tell, and tells.
#[test]
fn the_values_of_a_real_of_an_earlier_version() {
    let folder = folder();
    let path = folder.path();
    let old = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/files/reals_rc9.asni"
    );

    fs::copy(old, path.join("old.asni")).unwrap();
    assert_eq!(fs::read(path.join("old.asni")).unwrap()[4..6], [2, 0]);

    let (text, warnings) = schema_and_warnings(
        path,
        &["--format", "json-schema", "-t", "B", "-t", "E", "old.asni"],
    );

    assert!(
        compact(&text).contains(&compact(
            r##""B":{"anyOf":[{"type":"number"},{"enum":["-0","INF","-INF","NaN"]}]}"##
        )),
        "{text}"
    );

    let unknown = |path: &str| {
        format!(
            "{path}: the JSON Schema does not tell the values of the REAL, as the specification \
             is of a version of .asni before 2.2, which does not have them; compile it again."
        )
    };

    assert_eq!(warnings, [unknown("B"), unknown("E")]);
}

const DEFAULTS: &str = "Defaults DEFINITIONS AUTOMATIC TAGS ::= BEGIN
    IMPORTS limit FROM Other;
    Frame ::= SEQUENCE { at INTEGER, label UTF8String OPTIONAL }
    JsonMember ::= SEQUENCE { key UTF8String, value UTF8String }
    JsonObject ::= SEQUENCE OF JsonMember
    Colour ::= ENUMERATED { red, green, blue }
    Positive ::= REAL (0<..<PLUS-INFINITY)
    Point ::= SEQUENCE { x INTEGER, y INTEGER DEFAULT 0 }
    Shape ::= CHOICE { circle INTEGER, square Point }
    Doc ::= SEQUENCE {
        frames SEQUENCE OF Frame DEFAULT {},
        meta JsonObject DEFAULT {},
        title UTF8String DEFAULT \"\",
        multiple BOOLEAN DEFAULT FALSE,
        shown BOOLEAN DEFAULT TRUE,
        count INTEGER (0..100) DEFAULT 7,
        colour Colour DEFAULT green,
        weight Positive DEFAULT 1.5,
        zero REAL DEFAULT -0,
        infinite REAL DEFAULT PLUS-INFINITY,
        nothing NULL DEFAULT NULL,
        flags BIT STRING DEFAULT '101'B,
        byte BIT STRING (SIZE (8)) DEFAULT 'A5'H,
        data OCTET STRING DEFAULT 'CAFE'H,
        origin Point DEFAULT { x 1 },
        shape Shape DEFAULT circle : 3,
        ids SET OF INTEGER DEFAULT { 3, 1, 2 },
        unknown INTEGER DEFAULT limit
    }
END
";

/// The default of a member is in the JSON Schema as its JER, which is a
/// value of the schema of the member, as the annotation `default`, which
/// changes nothing of what is valid. One the runtimes do not know is
/// told. An XML Schema has none.
#[test]
fn the_defaults_of_the_members() {
    let folder = folder();
    let path = folder.path();

    fs::write(path.join("defaults.asn"), DEFAULTS).unwrap();

    let (text, warnings) = schema_and_warnings(path, &["--format", "json-schema", "defaults.asn"]);
    let json = compact(&text);

    for wanted in [
        r##""y":{"type":["integer","null"],"default":0}"##,
        r##""frames":{"type":["array","null"],"items":{"$ref":"#/$defs/Frame"},"default":[]}"##,
        r##""meta":{"anyOf":[{"$ref":"#/$defs/JsonObject"},{"type":"null"}],"default":[]}"##,
        r##""title":{"type":["string","null"],"default":""}"##,
        r##""multiple":{"type":["boolean","null"],"default":false}"##,
        r##""shown":{"type":["boolean","null"],"default":true}"##,
        r##""count":{"type":["integer","null"],"minimum":0,"maximum":100,"default":7}"##,
        r##""colour":{"anyOf":[{"$ref":"#/$defs/Colour"},{"type":"null"}],"default":"green"}"##,
        r##""weight":{"anyOf":[{"$ref":"#/$defs/Positive"},{"type":"null"}],"default":1.5}"##,
        r##""default":"-0""##,
        r##""default":"INF""##,
        r##""nothing":{"type":"null","default":null}"##,
        r##""default":{"value":"A0","length":3}"##,
        r##""pattern":"^(?:[0-9A-Fa-f]{2}){1}$","default":"A5""##,
        r##""default":"CAFE""##,
        r##""origin":{"anyOf":[{"$ref":"#/$defs/Point"},{"type":"null"}],"default":{"x":1,"y":0}}"##,
        r##""shape":{"anyOf":[{"$ref":"#/$defs/Shape"},{"type":"null"}],"default":{"circle":3}}"##,
        r##""default":[3,1,2]"##,
        r##""unknown":{"type":["integer","null"]}"##,
        // A member with a default may still be left out.
        r##""required":["x"]"##,
    ] {
        assert!(json.contains(&compact(wanted)), "{wanted} not in {text}");
    }

    assert_eq!(
        warnings,
        [
            "Doc.unknown: the JSON Schema does not have the default of the member, as the \
             runtimes do not know its value."
        ]
    );

    // The same, byte for byte, each time.
    let (again, _) = schema_and_warnings(path, &["--format", "json-schema", "defaults.asn"]);

    assert_eq!(again, text);

    let (text, _) = schema_and_warnings(path, &["--format", "xsd", "defaults.asn"]);

    assert!(!text.contains("default="), "{text}");
}

const ABSENT: &str = "Absent DEFINITIONS AUTOMATIC TAGS ::= BEGIN
    Colour ::= ENUMERATED { red, green }
    Nothing ::= NULL
    Shape ::= CHOICE { circle INTEGER, square BOOLEAN }
    S ::= SEQUENCE {
        p INTEGER,
        q BOOLEAN OPTIONAL,
        r INTEGER (0..7 | 10) OPTIONAL,
        s UTF8String (\"a\" | \"b\") OPTIONAL,
        t Colour DEFAULT green,
        u ENUMERATED { x, y } OPTIONAL,
        v NULL OPTIONAL,
        w Nothing DEFAULT NULL,
        x Shape OPTIONAL,
        y CHOICE { a INTEGER, b BOOLEAN } OPTIONAL,
        z REAL OPTIONAL,
        o SEQUENCE { i INTEGER } OPTIONAL
    }
    P ::= SET { left INTEGER, right BOOLEAN OPTIONAL }
    T ::= SEQUENCE { a INTEGER, ..., [[ b INTEGER, c BOOLEAN OPTIONAL ]], d NULL, e INTEGER OPTIONAL }
    D ::= SEQUENCE { kind INTEGER, payload ANY DEFINED BY kind OPTIONAL }
END
";

/// An OPTIONAL or DEFAULT member may be given as null for not being
/// there, as the decoders read it, unless its type has a value that is
/// null, a NULL or an open type (X.697 27.3.4): its schema permits null
/// too, and an addition given as null does not require those before it.
/// In XER a member that is not there has no element, as it is.
#[test]
fn a_member_that_may_be_left_out_may_be_null() {
    let folder = folder();
    let path = folder.path();

    fs::write(path.join("absent.asn"), ABSENT).unwrap();
    fs::write(
        path.join("choices.toml"),
        "[[any_defined_by]]\ntype='Absent.D'\nmember='payload'\nchoices={'1'='INTEGER',\
         '2'='NULL'}\n",
    )
    .unwrap();

    let text = schema(
        path,
        &[
            "--format",
            "json-schema",
            "--any-defined-by",
            "choices.toml",
            "absent.asn",
        ],
    );
    let json = compact(&text);
    let null = r#"{"type":"null"}"#;

    for wanted in [
        // A member that must be there may not.
        r##""p":{"type":"integer"}"##.to_string(),
        // A schema of one type is of one more, as are the bounds of each
        // range of a union, which tell only of numbers.
        r##""q":{"type":["boolean","null"]}"##.to_string(),
        r##""r":{"type":["integer","null"],"anyOf":[{"minimum":0,"maximum":7},{"minimum":10,"maximum":10}]}"##.to_string(),
        r##""o":{"type":["object","null"],"properties":{"i":{"type":"integer"}},"required":["i"],"additionalProperties":false}"##.to_string(),
        r##""right":{"type":["boolean","null"]}"##.to_string(),
        // An `anyOf` alone has null as one more.
        format!(r##""y":{{"anyOf":[{{"type":"object","properties":{{"a":{{"type":"integer"}}}},"required":["a"],"additionalProperties":false}},{{"type":"object","properties":{{"b":{{"type":"boolean"}}}},"required":["b"],"additionalProperties":false}},{null}]}}"##),
        format!(r##""z":{{"anyOf":[{{"type":"number"}},{{"enum":["-0","INF","-INF","NaN"]}},{null}]}}"##),
        // Else it is one of them, as are values that are not null and a
        // reference, with the default by them.
        format!(r##""s":{{"anyOf":[{{"type":"string","enum":["a","b"]}},{null}]}}"##),
        format!(r##""u":{{"anyOf":[{{"enum":["x","y"]}},{null}]}}"##),
        format!(r##""t":{{"anyOf":[{{"$ref":"#/$defs/Colour"}},{null}],"default":"green"}}"##),
        format!(r##""x":{{"anyOf":[{{"$ref":"#/$defs/Shape"}},{null}]}}"##),
        // Null is a value of a NULL, of which a member given as null is
        // there.
        r##""v":{"type":"null"}"##.to_string(),
        r##""w":{"$ref":"#/$defs/Nothing","default":null}"##.to_string(),
        r##""d":{"type":"null"}"##.to_string(),
        // The type of an ANY DEFINED BY is the choice, which may be a NULL.
        r##""payload":true"##.to_string(),
        // An addition given as null does not require those before it, but
        // one of a NULL is there.
        r##""dependentRequired":{"d":["b"]},"dependentSchemas":{"c":{"anyOf":[{"required":["b"]},{"properties":{"c":{"type":"null"}}}]},"e":{"anyOf":[{"required":["b","d"]},{"properties":{"e":{"type":"null"}}}]}}"##.to_string(),
    ] {
        assert!(json.contains(&compact(&wanted)), "{wanted} not in {text}");
    }

    // A member that is not there has no element in XER.
    let xsd = compact(&schema(
        path,
        &["--format", "xsd", "-t", "S", "-t", "P", "absent.asn"],
    ));

    for wanted in [
        r#"<xs:elementname="q"minOccurs="0">"#,
        r#"<xs:elementname="t"type="Colour"minOccurs="0"/>"#,
        r#"<xs:elementname="right"minOccurs="0">"#,
    ] {
        assert!(xsd.contains(wanted), "{wanted} not in {xsd}");
    }

    assert!(!xsd.contains("nil"), "{xsd}");

    let dtd = schema(path, &["--format", "dtd", "-t", "P", "absent.asn"]);

    assert!(dtd.contains("<!ELEMENT P (left, right?)>\n"), "{dtd}");
}
