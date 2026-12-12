# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: Apache-2.0

"""What ``asnkitcc schema`` writes is held to the vectors: each value that
JER and XER encode in ``tests/vectors`` is valid in the JSON Schema and
the DTD of the types of its specification.

Give the path of the binary in ASNKIT_RUST_BINARY, as built with
``cargo build --bin asnkitcc``, and have the group ``schema`` of
pyproject.toml, with ``uv run --group schema``. Without either the tests
are skipped.

"""

import gzip
import json
import math
import os
import subprocess
import tempfile
import unittest
from collections import defaultdict
from typing import Any

BINARY = os.environ.get("ASNKIT_RUST_BINARY")

HERE = os.path.dirname(os.path.abspath(__file__))
VECTORS = os.path.join(HERE, "vectors")

try:
    import jsonschema  # type: ignore[import-untyped]
    from lxml import etree  # type: ignore[import-untyped]
except ImportError:  # pragma: no cover
    jsonschema = None  # type: ignore[assignment]
    etree = None  # type: ignore[assignment]


def encodings(codec: str) -> dict[str, list[tuple[str, bytes]]]:
    """The type and the encoding of each value encoded with the codec,
    by specification."""

    found: dict[str, list[tuple[str, bytes]]] = defaultdict(list)

    with gzip.open(os.path.join(VECTORS, "vectors.jsonl.gz"), "rt") as fin:
        for line in fin:
            vector = json.loads(line)

            if (
                vector["codec"] == codec
                and vector["operation"] == "encode"
                and vector["error"] is None
            ):
                found[vector["spec"]].append(
                    (vector["type"], bytes.fromhex(vector["encoded"]))
                )

    return found


@unittest.skipIf(BINARY is None, "ASNKIT_RUST_BINARY is not set.")
@unittest.skipIf(etree is None, "jsonschema and lxml are not installed.")
class SchemaTest(unittest.TestCase):
    def setUp(self) -> None:
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)

    def schema(self, spec: str, form: str, *arguments: str) -> tuple[str | None, str]:
        """The schema of the specification, or None if it can not be made,
        and what is told on standard error."""

        assert BINARY is not None

        output = os.path.join(self.directory.name, "schema")
        done = subprocess.run(
            [
                BINARY,
                "schema",
                "--format",
                form,
                "-o",
                output,
                *arguments,
                os.path.join(VECTORS, "specs", f"{spec}.asni"),
            ],
            capture_output=True,
            text=True,
        )

        if done.returncode != 0:
            return None, done.stderr

        with open(output) as fin:
            return fin.read(), done.stderr

    def test_jer(self) -> None:
        checked = 0

        for spec, values in sorted(encodings("jer").items()):
            text, stderr = self.schema(spec, "json-schema", "--skip-unsupported")

            self.assertIsNotNone(text, stderr)
            assert text is not None

            document = json.loads(text)
            jsonschema.Draft202012Validator.check_schema(document)

            for name, encoded in values:
                if name not in document["$defs"]:
                    continue

                schema: dict[str, Any] = dict(document, **{"$ref": f"#/$defs/{name}"})
                errors = list(
                    jsonschema.Draft202012Validator(schema).iter_errors(
                        json.loads(encoded)
                    )
                )

                self.assertEqual(
                    errors, [], f"{spec} {name}: {encoded.decode()} {errors[:1]}"
                )
                checked += 1

        # All but those of open types.
        self.assertGreater(checked, 180)

    def test_dtd(self) -> None:
        checked = 0

        # A DTD of each type alone, as the types of the vectors have
        # members of the same names with other types.
        for spec, values in sorted(encodings("xer").items()):
            for name in sorted({name for name, _ in values}):
                text, stderr = self.schema(spec, "dtd", "-t", name)

                if text is None:
                    self.assertTrue(
                        "which a DTD can not tell apart" in stderr
                        or "the codec needs the type" in stderr,
                        f"{spec} {name}: {stderr}",
                    )
                    continue

                dtd = etree.DTD(file=os.path.join(self.directory.name, "schema"))

                for other, encoded in values:
                    if other != name:
                        continue

                    document = etree.fromstring(encoded)

                    self.assertTrue(
                        dtd.validate(document),
                        f"{spec} {name}: {encoded.decode()} "
                        f"{dtd.error_log.filter_from_errors()}",
                    )
                    checked += 1

        self.assertGreater(checked, 180)

    def test_xsd(self) -> None:
        checked = 0

        for spec, values in sorted(encodings("xer").items()):
            text, stderr = self.schema(spec, "xsd", "--skip-unsupported")

            self.assertIsNotNone(text, stderr)
            assert text is not None

            document = etree.fromstring(text.encode())
            # It is an XML Schema, with no element of two types in one
            # content and no particle that is unsure.
            schema = etree.XMLSchema(document)
            roots = {
                element.get("name")
                for element in document
                if element.tag == "{http://www.w3.org/2001/XMLSchema}element"
            }

            for name, encoded in values:
                if name not in roots:
                    continue

                self.assertTrue(
                    schema.validate(etree.fromstring(encoded)),
                    f"{spec} {name}: {encoded.decode()} {schema.error_log.last_error}",
                )
                checked += 1

        # All but those of open types, and roots of one name in two modules.
        self.assertGreater(checked, 200)

    def test_wrong_documents_are_not_valid(self) -> None:
        assert BINARY is not None

        foo = os.path.join(HERE, "..", "examples", "compiled", "foo.asni")
        output = os.path.join(self.directory.name, "foo")

        subprocess.run(
            [
                BINARY,
                "schema",
                "--format",
                "json-schema",
                "-t",
                "Question",
                "-o",
                output,
                foo,
            ],
            check=True,
        )

        with open(output) as fin:
            validator = jsonschema.Draft202012Validator(json.load(fin))

        self.assertTrue(validator.is_valid({"id": 1, "question": "Is 1+1=3?"}))

        for wrong in [
            {"id": "1", "question": "Is 1+1=3?"},
            {"id": 1},
            {"id": 1, "question": "Is 1+1=3?", "more": 2},
            {"id": 1, "question": "\u00e9"},
            [1],
        ]:
            self.assertFalse(validator.is_valid(wrong), wrong)

        subprocess.run(
            [BINARY, "schema", "--format", "dtd", "-o", output, foo], check=True
        )
        dtd = etree.DTD(file=output)

        self.assertTrue(
            dtd.validate(
                etree.fromstring(
                    b"<Answer><id>1</id><answer><true /></answer></Answer>"
                )
            )
        )

        subprocess.run(
            [BINARY, "schema", "--format", "xsd", "-o", output, foo], check=True
        )
        xsd = etree.XMLSchema(file=output)

        for wrong in [
            b"<Answer><answer><true /></answer></Answer>",
            b"<Answer><answer><true /></answer><id>1</id></Answer>",
            b"<Answer><id>1</id><answer>true</answer></Answer>",
            b"<Answer><id>x</id><answer><true /></answer></Answer>",
            b"<Answer><id>1</id><answer><true>x</true></answer></Answer>",
            b"<Question><id>1</id><question>a<bell/></question></Question>",
        ]:
            self.assertFalse(xsd.validate(etree.fromstring(wrong)), wrong)

        self.assertTrue(
            xsd.validate(
                etree.fromstring(
                    b"<Question><id>1</id><question>a<bel/></question></Question>"
                )
            )
        )

        for wrong in [
            b"<Answer><answer><true /></answer></Answer>",
            b"<Answer><answer><true /></answer><id>1</id></Answer>",
            b"<Answer><id>1</id><answer>true</answer></Answer>",
            b"<Answer><id><x /></id><answer><true /></answer></Answer>",
        ]:
            self.assertFalse(dtd.validate(etree.fromstring(wrong)), wrong)

    def test_single_values_of_a_string(self) -> None:
        """The single values of a restricted character string type, which
        no runtime checks, are held to by the JSON Schema and the XML
        Schema, which now refuse a document they took before."""

        assert BINARY is not None

        doc = os.path.join(self.directory.name, "doc.asn")
        output = os.path.join(self.directory.name, "doc")

        with open(doc, "w") as fout:
            fout.write(
                "Doc DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n"
                "Document ::= SEQUENCE {\n"
                '    format UTF8String ("example.doc"),\n'
                '    kind   UTF8String ("a" | "b"),\n'
                "    count  INTEGER (3),\n"
                '    name   IA5String (("x" | "yy") ^ SIZE (1))\n'
                "}\n"
                'Open ::= UTF8String ("a" | "b", ...)\n'
                "END\n"
            )

        good = {"format": "example.doc", "kind": "b", "count": 3, "name": "x"}
        wrong = [
            dict(good, format="other.doc"),
            dict(good, kind="c"),
            # Of the values, but not of the size.
            dict(good, name="yy"),
        ]
        # What the runtime writes, which does not check the values.
        xer = {
            name: subprocess.run(
                [
                    BINARY,
                    "convert",
                    "-t",
                    "Document",
                    "--from",
                    "jer",
                    "--to",
                    "xer",
                    doc,
                ],
                input=json.dumps(value).encode(),
                capture_output=True,
                check=True,
            ).stdout
            for name, value in [("good", good)] + list(enumerate(wrong))
        }

        subprocess.run(
            [BINARY, "schema", "--format", "json-schema", "-o", output, doc],
            check=True,
            capture_output=True,
        )

        with open(output) as fin:
            document = json.load(fin)

        validator = jsonschema.Draft202012Validator(
            dict(document, **{"$ref": "#/$defs/Document"})
        )

        self.assertTrue(validator.is_valid(good))

        for value in wrong:
            self.assertFalse(validator.is_valid(value), value)

        # An extensible constraint permits any other value.
        self.assertTrue(
            jsonschema.Draft202012Validator(
                dict(document, **{"$ref": "#/$defs/Open"})
            ).is_valid("c")
        )

        subprocess.run(
            [BINARY, "schema", "--format", "xsd", "-o", output, doc],
            check=True,
            capture_output=True,
        )
        xsd = etree.XMLSchema(file=output)

        self.assertTrue(
            xsd.validate(etree.fromstring(xer["good"])), xsd.error_log.last_error
        )

        for index, value in enumerate(wrong):
            self.assertFalse(xsd.validate(etree.fromstring(xer[index])), value)

    def compiled_schema(self, text: str, form: str, *arguments: str) -> str:
        """The path of the schema of the specification in `text`."""

        assert BINARY is not None

        source = os.path.join(self.directory.name, "spec.asn")
        output = os.path.join(self.directory.name, f"spec.{form}")

        with open(source, "w") as fout:
            fout.write(text)

        subprocess.run(
            [BINARY, "schema", "--format", form, "-o", output, *arguments, source],
            check=True,
            capture_output=True,
        )

        return output

    def convert(self, text: str, name: str, value: Any, codec: str) -> bytes:
        """What the runtime writes of a value given as JER, which does not
        check the values of a REAL."""

        assert BINARY is not None

        source = os.path.join(self.directory.name, "spec.asn")

        with open(source, "w") as fout:
            fout.write(text)

        return subprocess.run(
            [BINARY, "convert", "-t", name, "--from", "jer", "--to", codec, source],
            input=json.dumps(value).encode(),
            capture_output=True,
            check=True,
        ).stdout

    def test_values_of_a_real(self) -> None:
        """The values of a REAL, which no runtime checks, are held to by
        the JSON Schema, in the order of X.680 51.4.2 NOTE, in which minus
        zero is less than plus zero and NOT-A-NUMBER the greatest, and by
        the XML Schema as far as its special values go."""

        text = (
            "E DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n"
            "B ::= SEQUENCE { r REAL (0..10), f REAL (WITH COMPONENTS { mantissa (1..5), "
            "base (2), exponent (0..3) }) OPTIONAL }\n"
            "Positive ::= REAL (0<..MAX)\n"
            "PositiveFinite ::= REAL (0<..<PLUS-INFINITY)\n"
            "Finite ::= REAL (MIN<..<PLUS-INFINITY)\n"
            "Open ::= REAL (0..10, ...)\n"
            "END\n"
        )

        with open(self.compiled_schema(text, "json-schema")) as fin:
            document = json.load(fin)

        jsonschema.Draft202012Validator.check_schema(document)

        def valid(name: str, value: Any) -> bool:
            return bool(
                jsonschema.Draft202012Validator(
                    dict(document, **{"$ref": f"#/$defs/{name}"})
                ).is_valid(value)
            )

        for good in [{"r": 0}, {"r": 5}, {"r": 10}, {"r": 2.5, "f": 4}]:
            self.assertTrue(valid("B", good), good)
            # As the runtime writes it.
            self.assertTrue(
                valid("B", json.loads(self.convert(text, "B", good, "jer"))), good
            )

        # Out of the range, a special value and minus zero, which is less
        # than plus zero, and of the WITH COMPONENTS the zeros and the
        # special values.
        for wrong in [
            {"r": 99},
            {"r": "INF"},
            {"r": "-0"},
            {"r": -1},
            {"r": 10.5},
            {"r": "NaN"},
            {"r": 1, "f": 0},
            {"r": 1, "f": "INF"},
        ]:
            self.assertFalse(valid("B", wrong), wrong)

        # MAX is NOT-A-NUMBER, which exceeds PLUS-INFINITY.
        for value, positive, finite in [
            (1e-300, True, True),
            (0, False, False),
            ("INF", True, False),
            ("NaN", True, False),
            ("-0", False, False),
            (-1, False, False),
        ]:
            self.assertEqual(valid("Positive", value), positive, value)
            self.assertEqual(valid("PositiveFinite", value), finite, value)

        for value, finite in [
            (-1e300, True),
            ("-0", True),
            ("INF", False),
            ("-INF", False),
            ("NaN", False),
        ]:
            self.assertEqual(valid("Finite", value), finite, value)

        # An extensible constraint permits any other value.
        self.assertTrue(valid("Open", 99))
        self.assertTrue(valid("Open", "INF"))

        xsd = etree.XMLSchema(file=self.compiled_schema(text, "xsd"))
        good = self.convert(text, "B", {"r": 5}, "xer")

        self.assertTrue(xsd.validate(etree.fromstring(good)), xsd.error_log.last_error)
        self.assertFalse(
            xsd.validate(etree.fromstring(b"<B><r><PLUS-INFINITY/></r></B>"))
        )
        self.assertFalse(
            xsd.validate(etree.fromstring(b"<B><r>1</r><f><NOT-A-NUMBER/></f></B>"))
        )

        infinite = self.convert(text, "Positive", "INF", "xer")

        self.assertIn(b"<PLUS-INFINITY", infinite)
        self.assertTrue(xsd.validate(etree.fromstring(infinite)))
        self.assertFalse(
            xsd.validate(etree.fromstring(b"<Positive><MINUS-INFINITY/></Positive>"))
        )
        self.assertFalse(
            xsd.validate(
                etree.fromstring(b"<PositiveFinite><PLUS-INFINITY/></PositiveFinite>")
            )
        )

    def test_a_real_that_is_a_number_only(self) -> None:
        """A REAL of which the JER-visible constraints leave out minus zero,
        the infinities and NaN is a number only beside a string in a CHOICE
        that is UNWRAPPED (X.697 7.2, 19.2.2): the JSON Schema has it as a
        number only, and the decoders of the Rust and the Python runtimes
        give those strings to the string, the number -0 being plus zero
        (X.697 23.3). A constraint with an extension marker applied to
        those is not JER-visible, and leaves them so (X.697 7.2.2 g): the
        values of the REAL are of the root of the type it is applied to
        (X.680 50.11, I.4.2.3), in a CHOICE or not."""

        import asnkitrt

        assert BINARY is not None

        specials = ["-0", "INF", "-INF", "NaN"]

        for constraint in [
            "(0)",
            "(0 | WITH COMPONENTS {..., base (10)})",
            "(WITH COMPONENTS {..., base (2)})",
            "(0 | WITH COMPONENTS {..., base (2..10)})",
            "(0 | WITH COMPONENTS {..., base (10..MAX)})",
            "(0 | WITH COMPONENTS {..., base (ten)})",
            "(WITH COMPONENTS {..., base (10)} ^ (0..1))",
            "(INCLUDES Number)",
            "Number",
            "(0 | WITH COMPONENTS {..., base (10)}) (0, ...)",
            "(0 | WITH COMPONENTS {..., base (10)}) "
            "(MINUS-INFINITY<..<PLUS-INFINITY, ...)",
            "(WITH COMPONENTS {..., base (2)}) (0..1, ..., 2)",
            "Extensible",
            "Number (1, ...)",
        ]:
            with self.subTest(constraint=constraint):
                type_ = constraint if constraint[0].isupper() else f"REAL {constraint}"
                text = (
                    "E DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n"
                    "ten INTEGER ::= 10\n"
                    "Number ::= REAL (0 | WITH COMPONENTS {..., base (10)})\n"
                    "Extensible ::= Number (0, ...)\n"
                    f"T ::= [JER:UNWRAPPED] CHOICE {{ number {type_}, text UTF8String }}\n"
                    f"A ::= {type_}\n"
                    "END\n"
                )

                with open(
                    self.compiled_schema(text, "json-schema", "-t", "T", "-t", "A")
                ) as fin:
                    document = json.load(fin)

                jsonschema.Draft202012Validator.check_schema(document)

                number, string = document["$defs"]["T"]["anyOf"]
                # With the definitions, of which it may be a reference.
                number = dict(document, **number)
                alone = dict(document, **document["$defs"]["A"])

                self.assertEqual(string, {"type": "string"})

                for value in specials:
                    self.assertFalse(
                        jsonschema.Draft202012Validator(number).is_valid(value), value
                    )
                    self.assertFalse(
                        jsonschema.Draft202012Validator(alone).is_valid(value), value
                    )

                self.assertTrue(
                    any(
                        jsonschema.Draft202012Validator(number).is_valid(value)
                        for value in [0, 0.5]
                    )
                )

                source = os.path.join(self.directory.name, "spec.asn")
                asni = os.path.join(self.directory.name, "spec.asni")

                subprocess.run(
                    [BINARY, "compile", "--quiet", "-o", asni, source],
                    check=True,
                    capture_output=True,
                )

                with open(asni, "rb") as fin:
                    python = asnkitrt.load_asni(fin.read(), "jer")

                for value in specials:
                    encoded = json.dumps(value).encode()

                    self.assertEqual(python.decode("T", encoded), ("text", value))
                    self.assertEqual(
                        self.convert(text, "T", value, "xer"),
                        f"<T><text>{value}</text></T>\n".encode(),
                    )

                name, zero = python.decode("T", b"-0")

                self.assertEqual((name, zero), ("number", 0.0))
                self.assertEqual(math.copysign(1.0, zero), 1.0)
                self.assertEqual(
                    self.convert(text, "T", -0.0, "xer"),
                    b"<T><number>0</number></T>\n",
                )

    def test_defaults_are_values_of_their_members(self) -> None:
        """The default of a member is in the JSON Schema as its JER, an
        annotation that is a value of the schema of the member, and that
        changes nothing of what is valid."""

        text = (
            "Defaults DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n"
            "Frame ::= SEQUENCE { at INTEGER, label UTF8String OPTIONAL }\n"
            "JsonMember ::= SEQUENCE { key UTF8String, value UTF8String }\n"
            "JsonObject ::= SEQUENCE OF JsonMember\n"
            "Colour ::= ENUMERATED { red, green, blue }\n"
            "Positive ::= REAL (0<..<PLUS-INFINITY)\n"
            "Point ::= SEQUENCE { x INTEGER, y INTEGER DEFAULT 0 }\n"
            "Shape ::= CHOICE { circle INTEGER, square Point }\n"
            "Unread ::= REAL (CONSTRAINED BY {})\n"
            "Doc ::= SEQUENCE {\n"
            "    frames SEQUENCE OF Frame DEFAULT {},\n"
            "    meta JsonObject DEFAULT {},\n"
            '    title UTF8String DEFAULT "",\n'
            "    multiple BOOLEAN DEFAULT FALSE,\n"
            "    shown BOOLEAN DEFAULT TRUE,\n"
            "    count INTEGER (0..100) DEFAULT 7,\n"
            "    colour Colour DEFAULT green,\n"
            "    weight Positive DEFAULT 1.5,\n"
            "    zero REAL DEFAULT -0,\n"
            "    infinite REAL DEFAULT PLUS-INFINITY,\n"
            "    nothing NULL DEFAULT NULL,\n"
            "    flags BIT STRING DEFAULT '101'B,\n"
            "    byte BIT STRING (SIZE (8)) DEFAULT 'A5'H,\n"
            "    data OCTET STRING DEFAULT 'CAFE'H,\n"
            "    origin Point DEFAULT { x 1 },\n"
            "    shape Shape DEFAULT circle : 3,\n"
            "    ids SET OF INTEGER DEFAULT { 3, 1, 2 },\n"
            # Of a REAL with constraints, of which the values the schema
            # has may be more, but never fewer.
            "    half REAL (0<..1) DEFAULT 0.5,\n"
            "    special REAL (0..10 | PLUS-INFINITY) DEFAULT PLUS-INFINITY,\n"
            "    below REAL (MIN..<0) DEFAULT -0,\n"
            "    kept REAL (0..10 EXCEPT 5) DEFAULT 2,\n"
            "    parts REAL (WITH COMPONENTS { ..., base (2) })\n"
            "        DEFAULT { mantissa 3, base 2, exponent 1 },\n"
            "    unread REAL (0..10 EXCEPT (5 ^ INCLUDES Unread)) DEFAULT 1\n"
            "}\n"
            "END\n"
        )

        with open(self.compiled_schema(text, "json-schema")) as fin:
            document = json.load(fin)

        definitions = document["$defs"]
        defaults = {}

        for name, definition in definitions.items():
            for member, schema in definition.get("properties", {}).items():
                if "default" not in schema:
                    continue

                validator = jsonschema.Draft202012Validator(
                    {"$defs": definitions, **schema}
                )
                errors = list(validator.iter_errors(schema["default"]))

                self.assertEqual(errors, [], f"{name}.{member}")

                if name == "Doc":
                    defaults[member] = schema["default"]

        self.assertEqual(len(defaults), 23)
        self.assertEqual(defaults["frames"], [])
        self.assertEqual(defaults["meta"], [])
        self.assertEqual(defaults["title"], "")
        self.assertIs(defaults["multiple"], False)
        self.assertEqual(defaults["zero"], "-0")
        self.assertEqual(defaults["infinite"], "INF")
        self.assertEqual(defaults["special"], "INF")
        self.assertEqual(defaults["below"], "-0")
        self.assertEqual(defaults["parts"], 6)

        doc = jsonschema.Draft202012Validator(dict(document, **{"$ref": "#/$defs/Doc"}))

        # A member with a default may be left out, and the defaults are a
        # value, as the runtime writes it.
        self.assertTrue(doc.is_valid({}))
        self.assertTrue(doc.is_valid(defaults))
        self.assertTrue(
            doc.is_valid(json.loads(self.convert(text, "Doc", defaults, "jer")))
        )
        self.assertFalse(doc.is_valid({"count": 101}))

    def test_a_real_of_an_earlier_version_resaved(self) -> None:
        """A file of 2.0.0-rc9 has the constraints of a REAL as they are
        written, and not their values, which its schema does not tell.
        Saved again by the Python runtime, it is still of its version, and
        its schema is the same."""

        from asnkitrt.syntax import container

        assert BINARY is not None

        old = os.path.join(HERE, "files", "reals_rc9.asni")

        with open(old, "rb") as fin:
            data = fin.read()

        header = container.read_header(data)

        self.assertEqual(header.version, (2, 0))

        resaved = os.path.join(self.directory.name, "resaved.asni")

        with open(resaved, "wb") as fout:
            fout.write(container.to_asni(container.from_asni(data), header.metadata))

        with open(resaved, "rb") as fin:
            self.assertEqual(container.read_header(fin.read()).version, (2, 0))

        def schema(path: str, form: str) -> tuple[str, str]:
            output = os.path.join(self.directory.name, f"schema.{form}")
            done = subprocess.run(
                [BINARY, "schema", "--quiet", "--format", form, "-o", output, path],
                capture_output=True,
                text=True,
                check=True,
            )

            with open(output) as fin:
                return fin.read(), done.stderr

        for form in ["json-schema", "xsd", "dtd"]:
            before = schema(old, form)

            self.assertEqual(schema(resaved, form), before, form)

        # What it does not tell, which compiling again would.
        text, told = schema(old, "json-schema")

        self.assertIn("B: the JSON Schema does not tell the values of the REAL", told)
        self.assertIn("compile it again", told)
        self.assertNotIn("minimum", text)

    def test_xsd_of_a_choice_that_is_an_item_of_itself(self) -> None:
        """A CHOICE that is an item has no element of its own in XER, and
        is a model group, which may have itself in it."""

        assert BINARY is not None

        tree = os.path.join(self.directory.name, "tree.asn")
        output = os.path.join(self.directory.name, "tree.xsd")

        with open(tree, "w") as fout:
            fout.write(
                "Tree DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n"
                "Node ::= CHOICE { leaf INTEGER, group SEQUENCE SIZE (1..MAX) OF Node }\n"
                "Forest ::= SEQUENCE OF Node\n"
                "END\n"
            )

        subprocess.run(
            [BINARY, "schema", "--format", "xsd", "-o", output, tree], check=True
        )
        xsd = etree.XMLSchema(file=output)
        # What the runtime writes, of a group in a group.
        encoded = subprocess.run(
            [BINARY, "convert", "-t", "Forest", "--from", "jer", "--to", "xer", tree],
            input=b'[{"leaf": 1}, {"group": [{"leaf": 2}, {"group": [{"leaf": 3}]}]}]',
            capture_output=True,
            check=True,
        ).stdout

        self.assertIn(b"<group><leaf>2</leaf><group>", encoded)
        self.assertTrue(
            xsd.validate(etree.fromstring(encoded)), xsd.error_log.last_error
        )

        for wrong in [
            b"<Forest><group /></Forest>",
            b"<Forest><group><leaf>1</leaf><nope /></group></Forest>",
            b"<Forest><Node><leaf>1</leaf></Node></Forest>",
        ]:
            self.assertFalse(xsd.validate(etree.fromstring(wrong)), wrong)

    def test_null_for_a_member_that_is_not_there(self) -> None:
        """An OPTIONAL or DEFAULT member may be given as null for not being
        there, unless its type has a value that is null, a NULL or an open
        type (X.697 27.3.4): the JSON Schema takes what the decoders of
        the Rust and the Python runtimes take, and refuses what they
        refuse."""

        import asnkitrt

        assert BINARY is not None

        text = (
            "Absent DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n"
            "Colour ::= ENUMERATED { red, green }\n"
            "Nothing ::= NULL\n"
            "Shape ::= CHOICE { circle INTEGER, square BOOLEAN }\n"
            "S ::= SEQUENCE {\n"
            "    p INTEGER,\n"
            "    q BOOLEAN OPTIONAL,\n"
            "    r INTEGER (0..7 | 10) OPTIONAL,\n"
            "    t Colour DEFAULT green,\n"
            "    v NULL OPTIONAL,\n"
            "    w Nothing DEFAULT NULL,\n"
            "    x Shape OPTIONAL,\n"
            "    z REAL OPTIONAL,\n"
            "    o SEQUENCE { i INTEGER } OPTIONAL,\n"
            "    l SEQUENCE OF INTEGER DEFAULT {}\n"
            "}\n"
            "P ::= SET { left INTEGER, right BOOLEAN OPTIONAL }\n"
            "T ::= SEQUENCE { a INTEGER, ...,\n"
            "    [[ b INTEGER, c BOOLEAN OPTIONAL ]], d NULL OPTIONAL, e INTEGER OPTIONAL }\n"
            "END\n"
        )

        with open(self.compiled_schema(text, "json-schema")) as fin:
            document = json.load(fin)

        # Compiled here and not as a fixture of tests/fixtures, as this
        # test is skipped where the fixtures are made again.
        source = os.path.join(self.directory.name, "spec.asn")
        asni = os.path.join(self.directory.name, "spec.asni")
        subprocess.run(
            [BINARY, "compile", "-o", asni, source], check=True, capture_output=True
        )
        python = asnkitrt.load_asni_file(asni, "jer")
        values: list[tuple[str, Any, bool]] = [
            ("S", {"p": 1, "q": None}, True),
            ("S", {"p": None}, False),
            ("S", {"p": 1, "r": None, "t": None, "x": None, "z": None}, True),
            ("S", {"p": 1, "o": None, "l": None}, True),
            ("S", {"p": 1, "o": {"i": None}}, False),
            ("S", {"p": 1, "v": None, "w": None}, True),
            ("P", {"left": 1, "right": None}, True),
            ("P", {"left": None}, False),
            # An addition given as null is not there, and needs none
            # before it, but one of a NULL is there.
            ("T", {"a": 1, "c": None, "e": None}, True),
            ("T", {"a": 1, "c": True}, False),
            ("T", {"a": 1, "e": 1}, False),
            ("T", {"a": 1, "d": None}, False),
            ("T", {"a": 1, "b": None}, False),
            ("T", {"a": 1, "b": 2, "c": None, "d": None, "e": None}, True),
        ]

        for name, value, valid in values:
            encoded = json.dumps(value).encode()
            schema: dict[str, Any] = dict(document, **{"$ref": f"#/$defs/{name}"})

            self.assertEqual(
                jsonschema.Draft202012Validator(schema).is_valid(value),
                valid,
                f"{name} {encoded.decode()}",
            )

            rust = subprocess.run(
                [BINARY, "convert", "--quiet", "-t", name, "--from", "jer"]
                + ["--to", "jer", source],
                input=encoded,
                capture_output=True,
            )

            self.assertEqual(rust.returncode == 0, valid, f"{name} {encoded.decode()}")

            if valid:
                python.decode(name, encoded)
            else:
                with self.assertRaises(asnkitrt.DecodeError):
                    python.decode(name, encoded)

    def test_jer_encoding_instructions(self) -> None:
        """The JSON Schema of types with JER encoding instructions takes
        what the decoders of the Rust and the Python runtimes take of
        tests/files/jer_instructions.json, and refuses what they refuse,
        but for a name given twice in an object and a value nested too
        deep, which a JSON Schema does not see, and what a decoder takes
        only when it is lenient. The XML
        Schema and the DTD are of XER, which has no JER encoding
        instructions (X.697 9.1): they do not change."""

        import asnkitrt

        assert BINARY is not None

        files = os.path.join(HERE, "files")
        source = os.path.join(files, "jer_instructions.asni")
        output = os.path.join(self.directory.name, "schema.json")

        subprocess.run(
            [BINARY, "schema", "--quiet", "--format", "json-schema", "-o", output]
            + [source],
            check=True,
            capture_output=True,
        )

        with open(output) as fin:
            document = json.load(fin)

        jsonschema.Draft202012Validator.check_schema(document)

        with open(os.path.join(files, "jer_instructions.json")) as fin:
            cases = json.load(fin)

        def valid(name: str, value: Any) -> bool:
            schema: dict[str, Any] = dict(document, **{"$ref": f"#/$defs/{name}"})

            return bool(jsonschema.Draft202012Validator(schema).is_valid(value))

        for case in cases["decodes"]:
            if not case.get("lenient"):
                self.assertTrue(valid(case["type"], json.loads(case["jer"])), case)

        unseen = [
            "The name is given more than once in the object.",
            "The data is nested too deeply.",
        ]

        for case in cases["errors"]:
            if not case.get("lenient") and case["message"] not in unseen:
                self.assertFalse(valid(case["type"], json.loads(case["jer"])), case)

        # Documents of the shape of any JSON value, and others, each taken
        # or refused by the schema and the decoders alike, and written
        # again, which a value of an alternative of a later version is not.
        with open(source, "rb") as fin:
            python = asnkitrt.load_asni(fin.read(), "jer")

        values: list[tuple[str, Any, bool]] = [
            ("JsonValue", {"a": [1, "b", None, {"c": False}], "d": {}}, True),
            ("JsonValue", [[[]], -1.5e300, ""], True),
            ("Holder", {"maybe": {"x": None}, "shape": "s", "data": "AA=="}, True),
            ("Holder", {"maybe": None, "color": None}, True),
            ("Holder", {"data": "AB=="}, False),
            ("Holder", {"data": "00"}, False),
            ("Point", [1, 2, None, None, "later"], True),
            ("Point", ["1", 2], False),
            ("Pair", [None, None], True),
            ("Pair", [], False),
            ("Person", {"givenName": "A", "surname": None}, True),
            ("Person", {"givenName": "A", "family-name": "B"}, False),
            ("Keyed", {"Rouge": True, "DarkBlue": False}, True),
            ("Level", "HIGH", True),
            ("Level", "high", False),
            ("Figure", {"circle": {"radius": 1}}, False),
            ("Shape", {"width": 1, "height": "2"}, False),
            ("Figure", {"side": 1}, True),
            ("Figure", [], False),
            ("UsesImported", {"imported": {"number": 1}}, False),
            ("Imported", {"number": 1}, True),
            ("Imported", 1, False),
        ]

        for name, value, ok in values:
            encoded = json.dumps(value).encode()

            self.assertEqual(valid(name, value), ok, f"{name} {encoded.decode()}")

            rust = subprocess.run(
                [BINARY, "convert", "--quiet", "-t", name, "--from", "jer"]
                + ["--to", "jer", source],
                input=encoded,
                capture_output=True,
            )

            self.assertEqual(rust.returncode == 0, ok, f"{name} {encoded.decode()}")

            if ok:
                python.decode(name, encoded)
            else:
                with self.assertRaises(asnkitrt.DecodeError):
                    python.decode(name, encoded)

        # The schemas of XER have the identifiers, and no instruction of
        # JER. A DTD has one declaration of each name, which <value> of
        # Attributes and of JsonValue are not of the same: it is of some of
        # the types.
        some = ["-t", "Person", "-t", "Choice", "-t", "Color"]

        for form, types in [("xsd", []), ("dtd", some)]:
            output = os.path.join(self.directory.name, f"schema.{form}")

            subprocess.run(
                [BINARY, "schema", "--quiet", "--format", form, "-o", output]
                + types
                + [source],
                check=True,
                capture_output=True,
            )

            with open(output) as fin:
                text = fin.read()

            for name in ["given-name", "family-name", "first-one", "light-green"]:
                self.assertIn(name, text, form)

            for name in ["givenName", "surname", "First-one", "LightGreen", "Rouge"]:
                self.assertNotIn(name, text, form)


if __name__ == "__main__":
    unittest.main()
