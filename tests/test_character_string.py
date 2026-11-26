# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: Apache-2.0

"""CHARACTER STRING (X.680 44) in every codec, held to what
tests/files/character_string.json says each makes of the types of
tests/files/character_string.asn, which was worked out of the standards
and not taken from a runtime.

"""

import json
import os
import unittest

import asnkitrt
from asnkitrt import ConstraintsError, DecodeError, EncodeError, Error
from tests import compiled as fixtures
from tests.vectors.values import from_json

FILES = os.path.join(os.path.dirname(__file__), "files")
CODECS = ["ber", "der", "oer", "per", "uper", "jer", "xer"]


def read(name):
    with open(os.path.join(FILES, name), "rb") as fin:
        return fin.read()


CASES = json.loads(read("character_string.json"))


def load(codec):
    return asnkitrt.runtime.load(read("character_string.asni"), codec)


def encoding_of(codec, written):
    if codec in ["jer", "xer", "gser"]:
        return written.encode("utf-8")

    return bytes.fromhex(written)


class CharacterStringTest(unittest.TestCase):
    maxDiff = None

    def test_the_file_is_what_the_compiler_makes(self):
        # The compiled file the runtimes in other languages read is the
        # one the compiler makes of the specification now.
        compiled = asnkitrt.syntax.from_asni(
            fixtures.compile_files_to_asni("tests/files/character_string.asn")
        )

        self.assertEqual(
            asnkitrt.syntax.from_asni(read("character_string.asni")).modules,
            compiled.modules,
        )

    def test_values_are_encoded_and_decoded_as_the_standards_say(self):
        tried = 0

        for codec in CODECS:
            spec = load(codec)

            for case in CASES["cases"]:
                if codec not in case:
                    continue

                type_name = case["type"]
                value = from_json(case["value"])
                expected = encoding_of(codec, case[codec])

                with self.subTest(codec=codec, type=type_name, value=case["value"]):
                    self.assertEqual(spec.encode(type_name, value), expected)
                    self.assertEqual(
                        spec.decode(type_name, expected),
                        from_json(case.get("decoded", case["value"])),
                    )
                    tried += 1

        self.assertGreater(tried, 100)

    def test_gser_is_encoded_as_the_standards_say(self):
        spec = load("gser")

        for case in CASES["cases"]:
            if "gser" in case:
                with self.subTest(type=case["type"], value=case["value"]):
                    self.assertEqual(
                        spec.encode(case["type"], from_json(case["value"])),
                        case["gser"].encode("utf-8"),
                    )

    def test_ber_takes_what_der_does_not(self):
        for case in CASES["decodes"]:
            with self.subTest(case=case):
                spec = load(case["codec"])

                self.assertEqual(
                    spec.decode(case["type"], bytes.fromhex(case["encoded"])),
                    from_json(case["value"]),
                )

    def test_what_is_wrong_is_an_error(self):
        for case in CASES["errors"]:
            with self.subTest(case=case):
                spec = load(case["codec"])

                if case["operation"] == "encode":
                    with self.assertRaises((EncodeError, ConstraintsError)):
                        spec.encode(case["type"], from_json(case["value"]))
                else:
                    with self.assertRaises(DecodeError):
                        spec.decode(case["type"], bytes.fromhex(case["encoded"]))

    def test_values_are_checked_against_the_constraints(self):
        spec = load("ber")

        for case in CASES["constraints"]:
            with self.subTest(case=case):
                value = from_json(case["value"])

                if case["ok"]:
                    spec.encode(case["type"], value, check_constraints=True)
                else:
                    with self.assertRaises(ConstraintsError):
                        spec.encode(case["type"], value, check_constraints=True)

    def test_a_cut_or_changed_encoding_is_an_error(self):
        for codec in ["ber", "der", "oer", "per", "uper"]:
            spec = load(codec)

            for case in CASES["cases"]:
                if codec not in case:
                    continue

                encoded = bytes.fromhex(case[codec])

                for end in range(len(encoded)):
                    with self.assertRaises(Error):
                        spec.decode(case["type"], encoded[:end])

                for index in range(len(encoded)):
                    for flip in [0x01, 0x80, 0xFF]:
                        changed = bytearray(encoded)
                        changed[index] ^= flip

                        try:
                            spec.decode(case["type"], bytes(changed))
                        except Error:
                            pass

    def test_the_messages_tell_what_is_not_written(self):
        spec = load("per")

        with self.assertRaises(EncodeError) as cm:
            spec.encode(
                "Fixed",
                {"identification": ("syntax", "1.2"), "string-value": b""},
            )

        self.assertIn(
            "The identification of a CHARACTER STRING is not the one its "
            "constraints fix, which PER and OER do not write.",
            str(cm.exception),
        )

    def test_an_object_identifier_in_braces_is_a_default(self):
        # As a CHARACTER STRING has one in its identification (X.680
        # 32.3): its text, and not the list of its arcs.
        spec = fixtures.compile_string(
            "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN "
            "S ::= SEQUENCE { o OBJECT IDENTIFIER DEFAULT { 1 2 3 }, i INTEGER } "
            "END",
            "der",
        )

        self.assertEqual(
            spec.encode("S", {"i": 1, "o": "1.2.3"}), b"\x30\x03\x81\x01\x01"
        )
        self.assertEqual(
            spec.decode("S", b"\x30\x03\x81\x01\x01"), {"i": 1, "o": "1.2.3"}
        )


if __name__ == "__main__":
    unittest.main()
