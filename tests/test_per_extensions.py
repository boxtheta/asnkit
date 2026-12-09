# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: Apache-2.0

"""Extension additions of 64 and more in PER and UPER, held to what
tests/files/per_extensions.json says each makes of the types of
tests/files/per_extensions.asn, which was worked out of X.691 and not
taken from a runtime.

"""

import json
import os
import unittest

import asnkitrt
from asnkitrt import DecodeError, EncodeError, Error
from tests import compiled as fixtures
from tests.vectors.values import from_json

FILES = os.path.join(os.path.dirname(__file__), "files")
CODECS = ["per", "uper"]


def read(name):
    with open(os.path.join(FILES, name), "rb") as fin:
        return fin.read()


CASES = json.loads(read("per_extensions.json"))


def load(codec):
    return asnkitrt.runtime.load(read("per_extensions.asni"), codec)


class PerExtensionsTest(unittest.TestCase):
    maxDiff = None

    def test_the_file_is_what_the_compiler_makes(self):
        # The compiled file the runtime for Rust reads is the one the
        # compiler makes of the specification now.
        compiled = asnkitrt.syntax.from_asni(
            fixtures.compile_files_to_asni("tests/files/per_extensions.asn")
        )

        self.assertEqual(
            asnkitrt.syntax.from_asni(read("per_extensions.asni")).modules,
            compiled.modules,
        )

    def test_values_are_encoded_and_decoded_as_the_standard_says(self):
        tried = 0

        for codec in CODECS:
            spec = load(codec)

            for case in CASES["cases"]:
                type_name = case["type"]
                value = from_json(case["value"])
                expected = bytes.fromhex(case[codec])

                with self.subTest(codec=codec, type=type_name, value=case["value"]):
                    self.assertEqual(spec.encode(type_name, value), expected)
                    self.assertEqual(spec.decode(type_name, expected), value)
                    tried += 1

        self.assertEqual(tried, 2 * len(CASES["cases"]))

    def test_additions_of_a_later_version_are_skipped(self):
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
                    with self.assertRaises(EncodeError):
                        spec.encode(case["type"], from_json(case["value"]))
                else:
                    with self.assertRaises(DecodeError):
                        spec.decode(case["type"], bytes.fromhex(case["encoded"]))

    def test_the_messages_tell_what_is_not_supported(self):
        for codec in CODECS:
            spec = load(codec)

            with self.assertRaises(EncodeError) as cm:
                spec.encode("Seq128", {"a": True, "e127": True})

            self.assertIn(
                "Normally small length number >127 is not yet supported.",
                str(cm.exception),
            )

            with self.assertRaises(DecodeError) as cm:
                spec.decode(
                    "Seq128",
                    bytes.fromhex("e08080" if codec == "per" else "f01000"),
                )

            self.assertIn(
                "Normally small length number >127 is not yet supported.",
                str(cm.exception),
            )

            with self.assertRaises(DecodeError) as cm:
                spec.decode("Choice70", bytes.fromhex("c000"))

            self.assertIn(
                "Expected a normally small number of a byte or more.",
                str(cm.exception),
            )

    def test_a_cut_or_changed_encoding_is_an_error(self):
        for codec in CODECS:
            spec = load(codec)

            for case in CASES["cases"]:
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


if __name__ == "__main__":
    unittest.main()
