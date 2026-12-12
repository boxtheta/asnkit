# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: Apache-2.0

"""A value is nested 128 levels deep at most, below the type encoded or
decoded, as the runtimes for Rust and the JVM have it: data nested
deeper is refused, where they refuse it. The cases here are vectors too
(see `tests/vectors/record.py`), of which the values are read as JSON
nested 128 deep at most: those of values as deep as may be, and of data
far too deep, are tried in `tests/test_depth_values.py`.

"""

import os
import re
import subprocess
import tempfile
import unittest

import asnkitrt
from asnkitrt.codecs import depth
from tests import compiled as fixtures

SPECIFICATION = """
Depth DEFINITIONS AUTOMATIC TAGS ::= BEGIN
JsonValue ::= CHOICE { number REAL, string UTF8String, array SEQUENCE OF JsonValue }
Node ::= SEQUENCE { next [5] EXPLICIT Node OPTIONAL, ..., more Node OPTIONAL }
Text ::= SEQUENCE { s OCTET STRING, ... }
Words ::= SET OF Text
END
"""

BINARY_CODECS = ["ber", "der", "oer", "per", "uper"]
CODECS = BINARY_CODECS + ["jer", "xer"]

BINARY = os.environ.get("ASNKIT_RUST_BINARY")


def arrays(count, leaf=("number", 1.0)):
    """A JsonValue of `count` arrays, one in the other, around `leaf`, or
    around nothing if it is None.

    """

    value = ("array", []) if leaf is None else leaf

    for _ in range(count - (leaf is None)):
        value = ("array", [value])

    return value


def nodes(count, more=True):
    """A Node of `count` Nodes below it, each the next, or an addition
    every other one with `more`.

    """

    value = {}

    for index in range(count):
        value = {"more" if more and index % 2 else "next": value}

    return value


def nodes_location(count):
    """Where the last Node of `nodes()` is."""

    return "Node" + "".join(
        ".more" if index % 2 else ".next" for index in reversed(range(count))
    )


def arrays_location(count, last):
    return "JsonValue" + ".array[0]" * count + "." + last


def deeper(codec, name, value):
    """`value` encoded as if no value were too deep, to try what is too
    deep on the decoders.

    """

    limit = depth.MAX_DEPTH
    depth.MAX_DEPTH = 10**6

    try:
        # Of the compiled type, which is not a vector.
        return load(codec).types[name].encode(value)
    finally:
        depth.MAX_DEPTH = limit


def load(codec, lenient=False):
    return fixtures.compile_string(SPECIFICATION, codec, lenient=lenient)


def ber_parts(count):
    """A Text of which the string is in parts nested `count` deep."""

    return (
        b"\x30\x80\xa0\x80"
        + b"\x24\x80" * count
        + b"\x04\x01x"
        + b"\x00\x00" * count
        + b"\x00\x00\x00\x00"
    )


def ber_addition(count):
    """A Text with an addition not known, of an indefinite length, nested
    `count` deep in itself.

    """

    return (
        b"\x30\x80\x80\x01x\xbf\x1f\x80"
        + b"\x30\x80" * count
        + b"\x00\x00" * count
        + b"\x00\x00\x00\x00"
    )


class DepthTest(unittest.TestCase):
    maxDiff = None

    def test_data_too_deep_is_not_decoded(self):
        """What is 129 levels below the type is refused where it begins, in
        bytes of BER, DER and XER and in bits of OER, PER and UPER. JER
        has an object for each CHOICE, and the JSON is too deep first.

        """

        offsets = {
            "ber": 130,
            "der": 130,
            "oer": 1544,
            "per": 1026,
            "uper": 642,
            "xer": 459,
        }

        with self.assertRaises(asnkitrt.DecodeError) as cm:
            load("jer").decode("JsonValue", deeper("jer", "JsonValue", arrays(64)))

        self.assertEqual(cm.exception.location_str, "JsonValue")
        self.assertEqual(cm.exception.message, "The JSON is nested too deeply.")
        self.assertEqual(cm.exception.offset, 650)

        for codec in offsets:
            with self.subTest(codec=codec):
                encoded = deeper(codec, "JsonValue", arrays(64))

                with self.assertRaises(asnkitrt.DecodeError) as cm:
                    load(codec).decode("JsonValue", encoded)

                self.assertEqual(
                    cm.exception.location_str, arrays_location(64, "number")
                )
                self.assertEqual(cm.exception.message, depth.DATA_TOO_DEEP)
                self.assertEqual(cm.exception.offset, offsets[codec])

    def test_an_explicit_tag_and_an_addition(self):
        """An explicit tag is of the level of what it is around, and an
        addition is a level as a root member is.

        """

        offsets = {"ber": 605, "der": 605, "oer": 3616, "per": 1706, "uper": 1450}

        for codec, offset in offsets.items():
            with self.subTest(codec=codec):
                with self.assertRaises(asnkitrt.DecodeError) as cm:
                    load(codec).decode("Node", deeper(codec, "Node", nodes(129)))

                self.assertEqual(cm.exception.message, depth.DATA_TOO_DEEP)
                self.assertEqual(cm.exception.location_str, nodes_location(129))
                self.assertEqual(cm.exception.offset, offset)

    def test_a_string_in_parts(self):
        """Each part of a string of BER in parts is a level below what it
        is in, the string 1 level below a Text.

        """

        spec = load("ber")
        self.assertEqual(spec.decode("Text", ber_parts(127)), {"s": b"x"})

        with self.assertRaises(asnkitrt.DecodeError) as cm:
            spec.decode("Text", ber_parts(128))

        self.assertEqual(cm.exception.location_str, "Text.s")
        self.assertEqual(cm.exception.message, depth.DATA_TOO_DEEP)
        self.assertEqual(cm.exception.offset, 260)

    def test_an_addition_skipped(self):
        """An addition not known, of an indefinite length, is skipped to the
        same depth as a value.

        """

        spec = load("ber")
        self.assertEqual(spec.decode("Text", ber_addition(127)), {"s": b"x"})

        with self.assertRaises(asnkitrt.DecodeError) as cm:
            spec.decode("Text", ber_addition(128))

        self.assertEqual(cm.exception.location_str, "Text")
        self.assertEqual(cm.exception.message, depth.DATA_TOO_DEEP)
        self.assertEqual(cm.exception.offset, 262)

    def test_a_type_too_deep_from_a_set_of(self):
        """A type that refers to no other may be too deep below another."""

        spec = load("ber")
        words = b"\x31\x80" + ber_parts(126) + b"\x00\x00"
        self.assertEqual(spec.decode("Words", words), [{"s": b"x"}])

        with self.assertRaises(asnkitrt.DecodeError) as cm:
            spec.decode("Words", b"\x31\x80" + ber_parts(127) + b"\x00\x00")

        self.assertEqual(cm.exception.location_str, "Words[0].s")
        self.assertEqual(cm.exception.offset, 260)


# What the runtime for Rust writes of an error: where, what and at what
# byte or bit.
RUST_ERROR = re.compile(
    r"error: decoding: (?:(?P<location>[^:]+): )?(?P<message>.*) "
    r"\(at (?:byte|bit) (?P<offset>\d+)\)$"
)


class Converting:
    """What ``asnkitcc convert`` makes of data, for a test case."""

    maxDiff = None

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.asni = os.path.join(directory.name, "depth.asni")

        with open(self.asni, "wb") as fout:
            fout.write(fixtures.compile_string_to_asni(SPECIFICATION))

    def convert(self, codec, name, data, lenient=False):
        """What the runtime for Rust makes of `data`: None if it decodes
        it, else where the error is, what it is and at what offset.

        """

        result = subprocess.run(
            [BINARY or "", "convert", "-t", name, "--from", codec, "--to", codec]
            + (["--lenient"] if lenient else [])
            + [self.asni],
            input=data,
            capture_output=True,
        )

        if result.returncode == 0:
            return None

        line = result.stderr.decode().strip().splitlines()[-1]
        match = RUST_ERROR.match(line)
        self.assertIsNotNone(match, line)
        assert match is not None

        return (match["location"] or "", match["message"], int(match["offset"]))

    def assert_as_rust(self, codec, name, data, lenient=False):
        try:
            load(codec, lenient).decode(name, data)
            python = None
        except asnkitrt.DecodeError as error:
            python = (error.location_str, error.message, error.offset)

        self.assertEqual(python, self.convert(codec, name, data, lenient))

        return python


@unittest.skipIf(BINARY is None, "ASNKIT_RUST_BINARY is not set.")
class DepthConvertTest(Converting, unittest.TestCase):
    """The binary codecs refuse data too deep where ``asnkitcc convert``
    does, with the same error, and decode what it decodes.

    """

    def test_arrays(self):
        for codec in BINARY_CODECS:
            for count in [64, 65, 130]:
                with self.subTest(codec=codec, count=count):
                    data = deeper(codec, "JsonValue", arrays(count))
                    self.assert_as_rust(codec, "JsonValue", data)

    def test_nodes(self):
        for codec in BINARY_CODECS:
            for count in [129, 130]:
                with self.subTest(codec=codec, count=count):
                    data = deeper(codec, "Node", nodes(count))
                    self.assert_as_rust(codec, "Node", data)

    def test_strings_in_parts_and_additions_skipped(self):
        for count in [126, 127, 128, 129, 200]:
            with self.subTest(count=count):
                self.assert_as_rust("ber", "Text", ber_parts(count))
                self.assert_as_rust("der", "Text", ber_parts(count), lenient=True)
                self.assert_as_rust("ber", "Text", ber_addition(count))
                words = b"\x31\x80" + ber_parts(count) + b"\x00\x00"
                self.assert_as_rust("ber", "Words", words)
