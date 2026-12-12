# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: Apache-2.0

"""Values as deep as may be are encoded and decoded, and values and
data nested deeper than 128 levels, as far as may be, are refused, and
never end in a `RecursionError`. They are not vectors, as the values
of the vectors are read as JSON nested 128 deep at most and data far
too deep is large: see `tests/test_depth.py` for those.

"""

import threading
import unittest

import asnkitrt
from asnkitrt.codecs import depth
from tests.test_depth import (
    BINARY_CODECS,
    BINARY,
    CODECS,
    Converting,
    arrays,
    arrays_location,
    ber_addition,
    ber_parts,
    deeper,
    load,
    nodes,
)

FAR = 10_000

LOCATION = arrays_location(64, "array")


class DepthValuesTest(unittest.TestCase):
    maxDiff = None

    def test_a_value_as_deep_as_may_be(self):
        """The deepest REAL of a JsonValue is 127 levels below it, and the
        deepest SEQUENCE OF of one too.

        """

        for codec in CODECS + ["gser"]:
            spec = load(codec)

            for value in [arrays(63), arrays(64, None)]:
                with self.subTest(codec=codec, value=value[0]):
                    encoded = spec.encode("JsonValue", value)

                    if codec != "gser":
                        self.assertEqual(spec.decode("JsonValue", encoded), value)

    def test_a_value_too_deep_is_not_encoded(self):
        """The REAL in 64 arrays is 129 levels below the type: the encoders
        and the checker of constraints refuse it where it is, and the
        checker of types leaves it to them.

        """

        location = arrays_location(64, "number")

        for codec in CODECS + ["gser"]:
            spec = load(codec)

            for check_types in [True, False]:
                with self.subTest(codec=codec, check_types=check_types):
                    with self.assertRaises(asnkitrt.EncodeError) as cm:
                        spec.encode("JsonValue", arrays(64), check_types=check_types)

                    self.assertEqual(cm.exception.location_str, location)
                    self.assertEqual(cm.exception.message, depth.VALUE_TOO_DEEP)

            with self.subTest(codec=codec, check_constraints=True):
                with self.assertRaises(asnkitrt.ConstraintsError) as cm:
                    spec.encode("JsonValue", arrays(64), check_constraints=True)

                self.assertEqual(cm.exception.location_str, location)
                self.assertEqual(cm.exception.message, depth.VALUE_TOO_DEEP)

    def test_an_explicit_tag_and_an_addition(self):
        """An explicit tag is of the level of what it is around, and an
        addition is a level as a root member is. An addition that is not
        encoded, as it is too deep, is left out, as an addition the
        runtime for Rust does not encode is.

        """

        for codec in BINARY_CODECS:
            spec = load(codec)

            with self.subTest(codec=codec):
                self.assertEqual(
                    spec.decode("Node", spec.encode("Node", nodes(128))), nodes(128)
                )

                with self.assertRaises(asnkitrt.EncodeError) as cm:
                    spec.encode("Node", nodes(129, more=False))

                self.assertEqual(cm.exception.message, depth.VALUE_TOO_DEEP)
                self.assertEqual(cm.exception.location_str, "Node" + ".next" * 129)

                # The addition with the Node too deep in it is left out.
                self.assertEqual(
                    spec.decode("Node", spec.encode("Node", nodes(129))), nodes(127)
                )

    def test_a_value_far_too_deep_is_not_encoded(self):
        value = arrays(FAR)

        for codec in ["ber", "der", "oer", "per", "uper", "jer", "xer", "gser"]:
            spec = load(codec)

            for check_types in [True, False]:
                with self.subTest(codec=codec, check_types=check_types):
                    with self.assertRaises(asnkitrt.EncodeError) as cm:
                        spec.encode("JsonValue", value, check_types=check_types)

                    self.assertEqual(cm.exception.location_str, LOCATION)
                    self.assertEqual(cm.exception.message, depth.VALUE_TOO_DEEP)

            with self.subTest(codec=codec, check_constraints=True):
                with self.assertRaises(asnkitrt.ConstraintsError) as cm:
                    spec.encode("JsonValue", value, check_constraints=True)

                self.assertEqual(cm.exception.location_str, LOCATION)

    def test_data_far_too_deep_is_not_decoded(self):
        """Each SEQUENCE OF is an alternative of a CHOICE, of which each is
        written as the codec writes it, and so on, far too deep.

        """

        datas = {
            "ber": (b"\xa2\x80" * FAR + b"\x00\x00" * FAR, LOCATION, 128),
            "der": (b"\xa2\x02" * FAR, LOCATION, 128),
            "oer": (b"\x82\x01\x01" * FAR + b"\x82\x01\x00", LOCATION, 1544),
            "per": (b"\x80\x01" * FAR + b"\x80\x00", LOCATION, 1026),
            "uper": (b"\x80\x60\x18\x06\x01" * (FAR // 4), LOCATION, 642),
            "jer": (
                b'{"array":[' * FAR + b"]}" * FAR,
                "JsonValue",
                649,
            ),
            "xer": (
                b"<JsonValue>" + b"<array>" * FAR,
                "JsonValue",
                900,
            ),
        }
        messages = {
            "jer": "The JSON is nested too deeply.",
            "xer": "The XML is nested too deeply.",
        }

        for codec, (data, location, offset) in datas.items():
            with self.subTest(codec=codec):
                with self.assertRaises(asnkitrt.DecodeError) as cm:
                    load(codec).decode("JsonValue", data)

                self.assertEqual(cm.exception.location_str, location)
                self.assertEqual(
                    cm.exception.message, messages.get(codec, depth.DATA_TOO_DEEP)
                )
                self.assertEqual(cm.exception.offset, offset)

    def test_strings_and_additions_far_too_deep(self):
        spec = load("ber")

        for data, location, offset in [
            (ber_parts(FAR), "Text.s", 260),
            (ber_addition(FAR), "Text", 262),
        ]:
            with self.subTest(location=location):
                with self.assertRaises(asnkitrt.DecodeError) as cm:
                    spec.decode("Text", data)

                self.assertEqual(cm.exception.location_str, location)
                self.assertEqual(cm.exception.offset, offset)

    def test_each_thread_counts_its_own_levels(self):
        """Threads that decode at once each count the levels of their own
        value.

        """

        spec = load("ber")
        deep = spec.encode("JsonValue", arrays(63))
        too_deep = b"\xa2\x80" * 65 + b"\x00\x00" * 65
        failures = []

        def decode():
            for _ in range(50):
                if spec.decode("JsonValue", deep) != arrays(63):
                    failures.append("decoded")

                try:
                    spec.decode("JsonValue", too_deep)
                    failures.append("not refused")
                except asnkitrt.DecodeError as error:
                    if error.offset != 128:
                        failures.append(error.offset)

        threads = [threading.Thread(target=decode) for _ in range(8)]

        for thread in threads:
            thread.start()

        for thread in threads:
            thread.join()

        self.assertEqual(failures, [])


@unittest.skipIf(BINARY is None, "ASNKIT_RUST_BINARY is not set.")
class DepthValuesConvertTest(Converting, unittest.TestCase):
    """The binary codecs decode data as deep as may be as ``asnkitcc
    convert`` does.

    """

    def test_arrays(self):
        for codec in BINARY_CODECS:
            with self.subTest(codec=codec):
                data = deeper(codec, "JsonValue", arrays(63))
                self.assertIsNone(self.assert_as_rust(codec, "JsonValue", data))

    def test_nodes(self):
        for codec in BINARY_CODECS:
            with self.subTest(codec=codec):
                data = deeper(codec, "Node", nodes(128))
                self.assertIsNone(self.assert_as_rust(codec, "Node", data))
