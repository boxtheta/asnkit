# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: Apache-2.0

"""Defaults as every codec uses them: a member left out of an encoding
has its default when decoded, and a value equal to its default is left
out when encoded (X.690 11.5, X.691 19.5, X.696 16.3). The encodings are
worked out of the standards.

"""

import unittest

from tests import compiled as fixtures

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


if __name__ == "__main__":
    unittest.main()
