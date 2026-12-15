# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: Apache-2.0

"""The restricted character strings that BER, DER, OER, PER and UPER
decode, and those they reject, held to what
tests/files/string_decoding.json says of the types of
tests/files/string_decoding.asn: each error with the location, the
message and the offset the runtime for Rust gives.

"""

import json
import os
import unittest

import asnkitrt
from asnkitrt import DecodeError
from tests import compiled as fixtures
from tests.vectors.values import from_json

FILES = os.path.join(os.path.dirname(__file__), "files")


def read(name):
    with open(os.path.join(FILES, name), "rb") as fin:
        return fin.read()


CASES = json.loads(read("string_decoding.json"))


def load(codec):
    return asnkitrt.runtime.load(read("string_decoding.asni"), codec)


class StringDecodingTest(unittest.TestCase):
    maxDiff = None

    def test_the_file_is_what_the_compiler_makes(self):
        compiled = asnkitrt.syntax.from_asni(
            fixtures.compile_files_to_asni("tests/files/string_decoding.asn")
        )

        self.assertEqual(
            asnkitrt.syntax.from_asni(read("string_decoding.asni")).modules,
            compiled.modules,
        )

    def test_the_characters_of_a_string_are_decoded(self):
        for case in CASES["decodes"]:
            with self.subTest(case=case):
                self.assertEqual(
                    load(case["codec"]).decode(
                        case["type"], bytes.fromhex(case["encoded"])
                    ),
                    from_json(case["value"]),
                )

    def test_what_is_not_the_characters_is_an_error_where_it_is(self):
        codecs = set()

        for case in CASES["errors"]:
            with self.subTest(case=case):
                with self.assertRaises(DecodeError) as cm:
                    load(case["codec"]).decode(
                        case["type"], bytes.fromhex(case["encoded"])
                    )

                error = cm.exception
                self.assertEqual(error.location_str, case["location"])
                self.assertEqual(error.message, case["message"])
                self.assertEqual(error.offset, case["offset"])
                self.assertEqual(
                    str(error),
                    "{}: {} (At offset: {})".format(
                        case["location"], case["message"], case["offset"]
                    ),
                )
                codecs.add(case["codec"])

        self.assertEqual(codecs, {"ber", "der", "oer", "per", "uper"})

    def test_a_character_beyond_the_bmp_is_not_written(self):
        # Not as a pair of surrogates, which are not characters of a
        # BMPString, in DER as in the other codecs.
        for codec in ["ber", "der", "oer", "per", "uper"]:
            with self.subTest(codec=codec):
                with self.assertRaises(asnkitrt.EncodeError) as cm:
                    load(codec).encode("BMP", {"id": 1, "s": "\U0001f600"})

                self.assertEqual(cm.exception.location_str, "BMP.s")

    def test_the_offset_of_a_string_in_parts_is_after_them_all(self):
        # Of more than 16K octets, a string of PER is in fragments, each a
        # length and its octets, and what is wrong is found after the last,
        # as the runtime for Rust has it.
        text = "a" * 20000
        encoded = load("per").encode("U8", {"id": 1, "s": text})
        changed = encoded[:-1] + b"\xff"

        for codec in ["per", "uper"]:
            with self.subTest(codec=codec):
                with self.assertRaises(DecodeError) as cm:
                    load(codec).decode("U8", changed)

                self.assertEqual(cm.exception.location_str, "U8.s")
                self.assertEqual(cm.exception.message, "The string is not UTF-8.")
                self.assertEqual(cm.exception.offset, 8 * len(changed))


if __name__ == "__main__":
    unittest.main()
