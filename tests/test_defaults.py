# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: Apache-2.0

"""Defaults as every codec uses them, of a NULL, and given by reference
and with names in them, as the compiler writes them: a member left out
of an encoding
has its default when decoded, and a value equal to its default is left
out when encoded (X.690 11.5, X.691 19.5, X.696 16.3). The encodings are
worked out of the standards.

"""

import json
import os
import unittest

import asnkitrt
from tests import compiled as fixtures
from tests.vectors.values import from_json, to_json

FILES = os.path.join(os.path.dirname(__file__), "files")

SPECIFICATION = """
D DEFINITIONS AUTOMATIC TAGS ::= BEGIN
S ::= SEQUENCE {
    m INTEGER,
    b1 NULL DEFAULT NULL
}
END
"""

# The value of a NULL is its default, as `NULL DEFAULT NULL` has it.
DEFAULTS = {
    "b1": None,
}

# The value { m 1 } with b1 left out. BER and DER: a SEQUENCE of m alone,
# [0] IMPLICIT INTEGER 1 (X.690 8.3, 8.9, 11.5). PER and UPER: one bit of
# presence, 0 (X.691 19.2), then m, unconstrained, as a length of one
# octet and the octet 01 (12.2.6, 11.9), which ALIGNED PER puts on an
# octet: 0 and 7 bits of padding, then 01 01, and UNALIGNED PER right
# after the bit: 0 00000001 00000001 and 7 bits of padding. OER: the
# presence bit in an octet, the last seven bits 0 (X.696 16.2.3), then m
# as a length and its octet (10.4).
ENCODED = {
    "ber": "3003800101",
    "der": "3003800101",
    "per": "000101",
    "uper": "008080",
    "oer": "000101",
}


class DefaultsTest(unittest.TestCase):
    maxDiff = None

    def test_a_member_left_out_has_its_default(self):
        for codec, encoded in ENCODED.items():
            spec = fixtures.compile_string(SPECIFICATION, codec)

            with self.subTest(codec=codec):
                self.assertEqual(
                    spec.decode("S", bytes.fromhex(encoded)), {"m": 1, **DEFAULTS}
                )

        spec = fixtures.compile_string(SPECIFICATION, "jer")

        self.assertEqual(spec.decode("S", b'{"m":1}'), {"m": 1, **DEFAULTS})

    def test_a_value_equal_to_its_default_is_left_out(self):
        for codec, encoded in ENCODED.items():
            spec = fixtures.compile_string(SPECIFICATION, codec)

            with self.subTest(codec=codec):
                self.assertEqual(spec.encode("S", {"m": 1, **DEFAULTS}).hex(), encoded)
                self.assertEqual(spec.encode("S", {"m": 1}).hex(), encoded)


REFERENCES = """
D DEFINITIONS AUTOMATIC TAGS ::= BEGIN
IMPORTS ov FROM N;
E ::= ENUMERATED { a, b }
e E ::= b
Q ::= SEQUENCE { x INTEGER, y E }
q Q ::= { x 1, y b }
oid OBJECT IDENTIFIER ::= { 1 2 3 }
i INTEGER ::= 7
o OBJECT IDENTIFIER ::= { 1 3 6 }
v CHARACTER STRING ::= { identification syntax : o, string-value '00'H }
S ::= SEQUENCE {
    m INTEGER,
    a1 OBJECT IDENTIFIER DEFAULT { iso standard 8571 },
    a2 OBJECT IDENTIFIER DEFAULT { iso(1) standard(0) 8571 },
    a3 OBJECT IDENTIFIER DEFAULT oid,
    a4 OBJECT IDENTIFIER DEFAULT { oid 9 },
    a5 OBJECT IDENTIFIER DEFAULT ov,
    a6 CHARACTER STRING DEFAULT v,
    a7 E DEFAULT e,
    a8 Q DEFAULT q,
    a9 Q DEFAULT { x i, y e },
    b1 NULL DEFAULT NULL,
    b2 SEQUENCE OF E DEFAULT { a, e }
}
END
N DEFINITIONS ::= BEGIN
EXPORTS ov;
ov OBJECT IDENTIFIER ::= { 2 5 }
END
"""

# Each default as its value: the names of X.660 arcs and the numbers of
# name(number) are the arcs they name (X.680 32.7, 32.3), a value of an
# OBJECT IDENTIFIER first is its arcs (32.3), and a reference is the
# value it names, also in braces and through an import.
REFERENCE_DEFAULTS = {
    "a1": "1.0.8571",
    "a2": "1.0.8571",
    "a3": "1.2.3",
    "a4": "1.2.3.9",
    "a5": "2.5",
    "a6": {"identification": ("syntax", "1.3.6"), "string-value": b"\x00"},
    "a7": "b",
    "a8": {"x": 1, "y": "b"},
    "a9": {"x": 7, "y": "b"},
    "b1": None,
    "b2": ["a", "b"],
}

# The value { m 1 } with every other member left out, which each is in
# a value equal to its default. BER and DER: a SEQUENCE of m alone, [0]
# IMPLICIT INTEGER 1 (X.690 8.3, 8.9, 11.5). PER and UPER: eleven bits
# of presence, all 0 (X.691 19.2), then m, unconstrained, as a length of
# one octet and the octet 01 (12.2.6, 11.9), which ALIGNED PER puts on an
# octet: 00000000 000 then 00000 01 01, and UNALIGNED PER right after the
# bits: 00000000 000 00000001 00000001 and 5 bits of padding. OER: the
# presence bits in two octets, the last five bits 0 (X.696 16.2.3), then
# m as a length and its octet (10.4).
REFERENCE_ENCODED = {
    "ber": "3003800101",
    "der": "3003800101",
    "per": "00000101",
    "uper": "00002020",
    "oer": "00000101",
}


class ReferencesTest(unittest.TestCase):
    """Defaults given by reference, with names in them, through an import,
    which the compiler writes as their values."""

    maxDiff = None

    def test_a_member_left_out_has_its_default(self):
        for codec, encoded in REFERENCE_ENCODED.items():
            spec = fixtures.compile_string(REFERENCES, codec)

            with self.subTest(codec=codec):
                self.assertEqual(
                    spec.decode("S", bytes.fromhex(encoded)),
                    {"m": 1, **REFERENCE_DEFAULTS},
                )

        spec = fixtures.compile_string(REFERENCES, "jer")

        self.assertEqual(spec.decode("S", b'{"m":1}'), {"m": 1, **REFERENCE_DEFAULTS})

    def test_a_value_equal_to_its_default_is_left_out(self):
        for codec, encoded in REFERENCE_ENCODED.items():
            spec = fixtures.compile_string(REFERENCES, codec)

            with self.subTest(codec=codec):
                self.assertEqual(
                    spec.encode("S", {"m": 1, **REFERENCE_DEFAULTS}).hex(), encoded
                )
                self.assertEqual(spec.encode("S", {"m": 1}).hex(), encoded)

    def test_a_value_not_its_default_is_written(self):
        # a3 given as 1.2.4: [3] IMPLICIT OBJECT IDENTIFIER, 2A 04 (X.690
        # 8.19), after m.
        spec = fixtures.compile_string(REFERENCES, "der")

        self.assertEqual(
            spec.encode("S", {"m": 1, "a3": "1.2.4"}).hex(), "300780010183022a04"
        )


class OpenTypesTest(unittest.TestCase):
    """The defaults of RFC 3447 have values of open types in them, as
    ``parameters SHA1Parameters : NULL`` (X.681 14.6), which are the bytes
    of the encodings of those values: DER 30 00, the usual parameters of
    RSASSA-PSS, decodes to them, and they are left out (X.690 11.5)."""

    def test_der_of_no_member_is_the_defaults(self):
        spec = fixtures.compile_files("tests/files/ietf/rfc3447.asn", "der")
        # sha1 is { id-sha1, SHA1Parameters : NULL }: 1.3.14.3.2.26 and the
        # DER of NULL, 05 00. mgf1SHA1 is { id-mgf1, HashAlgorithm : sha1 }:
        # 1.2.840.113549.1.1.8 and the DER of sha1, 30 09 { 06 05 2B 0E 03
        # 02 1A, 05 00 } (X.690 8.19, 8.9).
        expected = {
            "hashAlgorithm": {
                "algorithm": "1.3.14.3.2.26",
                "parameters": bytes.fromhex("0500"),
            },
            "maskGenAlgorithm": {
                "algorithm": "1.2.840.113549.1.1.8",
                "parameters": bytes.fromhex("300906052b0e03021a0500"),
            },
            "saltLength": 20,
            "trailerField": 1,
        }

        self.assertEqual(spec.decode("RSASSA-PSS-params", b"\x30\x00"), expected)
        self.assertEqual(spec.encode("RSASSA-PSS-params", expected), b"\x30\x00")


def read(name):
    with open(os.path.join(FILES, name), "rb") as fin:
        return fin.read()


def encoding_of(codec, written):
    if codec in ["jer", "xer"]:
        return written.encode("utf-8")

    return bytes.fromhex(written)


class FileTest(unittest.TestCase):
    """The types of tests/files/defaults.asn, held to what
    tests/files/defaults.json says each codec makes of them, which was
    worked out of the standards and not taken from a runtime."""

    maxDiff = None
    CODECS = ["ber", "der", "oer", "per", "uper", "jer", "xer"]

    def setUp(self):
        self.cases = json.loads(read("defaults.json"))

    def load(self, codec):
        return asnkitrt.runtime.load(read("defaults.asni"), codec)

    def test_the_file_is_what_the_compiler_makes(self):
        compiled = asnkitrt.syntax.from_asni(
            fixtures.compile_files_to_asni("tests/files/defaults.asn")
        )

        self.assertEqual(
            asnkitrt.syntax.from_asni(read("defaults.asni")).modules,
            compiled.modules,
        )

    def test_values_are_encoded_and_decoded_as_the_standards_say(self):
        tried = 0

        for codec in self.CODECS:
            spec = self.load(codec)

            for case in self.cases["cases"]:
                if codec not in case:
                    continue

                type_name = case["type"]
                expected = encoding_of(codec, case[codec])

                with self.subTest(codec=codec, type=type_name, value=case["value"]):
                    self.assertEqual(
                        spec.encode(type_name, from_json(case["value"])), expected
                    )
                    # As JSON, in which NOT-A-NUMBER is the same as itself.
                    self.assertEqual(
                        to_json(spec.decode(type_name, expected)),
                        to_json(from_json(case.get("decoded", case["value"]))),
                    )
                    tried += 1

        self.assertGreater(tried, 0)

    def test_encodings_of_others_are_decoded(self):
        for case in self.cases.get("decodes", []):
            with self.subTest(case=case):
                spec = self.load(case["codec"])

                self.assertEqual(
                    to_json(
                        spec.decode(
                            case["type"], encoding_of(case["codec"], case["encoded"])
                        )
                    ),
                    to_json(from_json(case["value"])),
                )

    def test_what_is_wrong_is_an_error(self):
        for case in self.cases.get("errors", []):
            with self.subTest(case=case):
                spec = self.load(case["codec"])

                with self.assertRaises(asnkitrt.DecodeError):
                    spec.decode(
                        case["type"], encoding_of(case["codec"], case["encoded"])
                    )


if __name__ == "__main__":
    unittest.main()
