#!/usr/bin/env python
# -*- coding: utf-8 -*-
# Copyright (c) 2025 BoxTheta
# Copyright (c) 2017-2019 Erik Moqvist
#
# SPDX-License-Identifier: Apache-2.0


import json
import math
import os
import unittest

import asnkitrt
from .utils import BaseTest
from tests import compiled as fixtures
from tests.vectors.values import to_json
import sys
from asnkitrt.codecs import utc_time_to_datetime as ut2dt
from asnkitrt.codecs import generalized_time_to_datetime as gt2dt

sys.path.append("tests/files/3gpp")


class XerTest(BaseTest):
    maxDiff = None

    def test_real(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= REAL END", "xer"
        )

        datas = [
            ("A", 1.0, b"<A>1.0E0</A>"),
            ("A", 10.0, b"<A>1.0E1</A>"),
            ("A", -1.0, b"<A>-1.0E0</A>"),
            ("A", -2, b"<A>-2.0E0</A>"),
            ("A", -9.99, b"<A>-9.99E0</A>"),
            ("A", -10.0, b"<A>-1.0E1</A>"),
            ("A", 0.31, b"<A>0.31E0</A>"),
            ("A", 2000.0, b"<A>2.0E3</A>"),
            # The digits of the float, so it reads back the same.
            ("A", 12345.0, b"<A>1.2345E4</A>"),
            ("A", 123456789.123, b"<A>1.23456789123E8</A>"),
            ("A", 1e-5, b"<A>1.0E-5</A>"),
            ("A", -1.5e-300, b"<A>-1.5E-300</A>"),
            ("A", 0.001, b"<A>0.001E0</A>"),
            # The special values are empty elements (X.680 21.9).
            ("A", float("inf"), b"<A><PLUS-INFINITY /></A>"),
            ("A", float("-inf"), b"<A><MINUS-INFINITY /></A>"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        self.assertEqual(foo.encode("A", float("nan")), b"<A><NOT-A-NUMBER /></A>")
        self.assertTrue(math.isnan(foo.decode("A", b"<A><NOT-A-NUMBER/></A>")))

        # Only a realnumber of X.680 is a real, not what Python reads as one.
        for encoded in [b"<A>inf</A>", b"<A>NaN</A>", b"<A>+1</A>", b"<A>.5</A>"]:
            with self.assertRaises(asnkitrt.DecodeError):
                foo.decode("A", encoded)

    def test_null(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= NULL "
            "B ::= SEQUENCE OF NULL "
            "C ::= SEQUENCE { a NULL } "
            "END",
            "xer",
        )

        datas = [
            ("A", None, b"<A />"),
            ("B", [None, None], b"<B><NULL /><NULL /></B>"),
            ("C", {"a": None}, b"<C><a /></C>"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_boolean(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= BOOLEAN "
            "B ::= SEQUENCE OF BOOLEAN "
            "END",
            "xer",
        )

        datas = [
            ("A", True, b"<A><true /></A>"),
            ("A", False, b"<A><false /></A>"),
            ("B", [True, False], b"<B><true /><false /></B>"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        self.assertEqual(foo.decode("A", b"<A>\n  <true/>\n</A>"), True)

        # Anything else is an error, not false.
        for type_name, encoded in [
            ("A", b"<A>true</A>"),
            ("A", b"<A />"),
            ("A", b"<A><yes /></A>"),
            ("A", b"<A><true>x</true></A>"),
            ("A", b"<A><true /><false /></A>"),
            ("A", b"<A><true />x</A>"),
            ("B", b"<B><yes /></B>"),
        ]:
            with self.assertRaises(fixtures.DecodeError):
                foo.decode(type_name, encoded)

    def test_bit_string(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= BIT STRING END", "xer"
        )

        datas = [
            ("A", (b"", 0), b"<A />"),
            ("A", (b"\x00", 2), b"<A>00</A>"),
            ("A", (b"\x40", 4), b"<A>0100</A>"),
            ("A", (b"\x40\x80", 9), b"<A>010000001</A>"),
            (
                "A",
                (b"\x11\x22\x33\x44\x55\x66\x76", 55),
                b"<A>0001000100100010001100110100010001010101011001100111011</A>",
            ),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        # Space is allowed in an xmlbstring (X.680 12.10).
        self.assertEqual(foo.decode("A", b"<A> 01\n00\t1 </A>"), (b"\x48", 5))
        self.assertEqual(foo.decode("A", b"<A>\n</A>"), (b"", 0))

        for encoded in [b"<A>012</A>", b"<A>0b1</A>", b"<A>1_0</A>", b"<A>+1</A>"]:
            with self.assertRaises(fixtures.DecodeError):
                foo.decode("A", encoded)

    def test_octet_string(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= OCTET STRING END", "xer"
        )

        datas = [
            ("A", b"", b"<A />"),
            ("A", b"\x01\x23", b"<A>0123</A>"),
            ("A", b"\x40\x80", b"<A>4080</A>"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        # An odd number of digits is ended by a zero (X.680 22.3), and
        # space is allowed in an xmlhstring (X.680 12.12).
        self.assertEqual(b"\x12\x30", foo.decode("A", b"<A>123</A>"))
        self.assertEqual(b"\xab\xcd", foo.decode("A", b"<A> ab\ncd </A>"))

        for encoded in [b"<A>0G</A>", b"<A>0x12</A>"]:
            with self.assertRaises(fixtures.DecodeError):
                foo.decode("A", encoded)

    def test_object_identifier(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= OBJECT IDENTIFIER END",
            "xer",
        )

        datas = [("A", "1.2.3", b"<A>1.2.3</A>")]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        with self.assertRaises(fixtures.DecodeError) as cm:
            foo.decode("A", b"<A></A>")

        self.assertEqual(str(cm.exception), "A: Expected an OBJECT IDENTIFIER.")

    def test_external(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= EXTERNAL "
            "L ::= SEQUENCE OF EXTERNAL END",
            "xer",
        )

        datas = [
            (
                "A",
                {"encoding": ("octet-aligned", b"\x12")},
                b"<A><encoding><octet-aligned>12</octet-aligned></encoding></A>",
            ),
            # An element of no name is named after the xmlasn1typename of
            # its type, SEQUENCE for ExternalType (X.680 12.36, Table 4).
            (
                "L",
                [{"encoding": ("octet-aligned", b"\x12")}],
                b"<L><SEQUENCE><encoding><octet-aligned>12</octet-aligned></encoding>"
                b"</SEQUENCE></L>",
            ),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode(foo, type_name, decoded, encoded)

    def test_enumerated(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= ENUMERATED { r(5), t(10) } "
            "B ::= SEQUENCE OF ENUMERATED { a(0) } "
            "END",
            "xer",
        )

        datas = [("A", "r", b"<A><r /></A>"), ("A", "t", b"<A><t /></A>")]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode(foo, type_name, decoded, encoded)

        # Encode error.
        with self.assertRaises(fixtures.EncodeError) as cm:
            foo.encode("A", "foo")

        self.assertEqual(
            str(cm.exception),
            "A: Expected enumeration value 'r' or 't', but got 'foo'.",
        )

        # Decode error.
        with self.assertRaises(fixtures.DecodeError) as cm:
            foo.decode("A", b"<A><bar /></A>")

        self.assertEqual(str(cm.exception), "A: Expected an enumeration value.")

        # Encode of error.
        with self.assertRaises(fixtures.EncodeError) as cm:
            foo.encode("B", ["foo"])

        self.assertEqual(
            str(cm.exception), "B[0]: Expected enumeration value 'a', but got 'foo'."
        )

        # Decode of error.
        with self.assertRaises(fixtures.DecodeError) as cm:
            foo.decode("B", b"<B><bar /></B>")

        self.assertEqual(str(cm.exception), "B[0]: Expected an enumeration value.")

    def test_sequence(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= SEQUENCE { "
            "  a SEQUENCE OF A OPTIONAL "
            "} "
            "B ::= SEQUENCE { "
            "  a INTEGER DEFAULT 4 "
            "} "
            "END",
            "xer",
        )

        datas = [
            ("A", {}, b"<A />"),
            ("A", {"a": [{}]}, b"<A><a><A /></a></A>"),
            ("A", {"a": [{"a": []}]}, b"<A><a><A><a /></A></a></A>"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        # Non-symmetrical encoding and decoding.
        self.assertEqual(foo.encode("B", {}), b"<B />")
        self.assertEqual(foo.decode("B", b"<B />"), {"a": 4})

    def test_sequence_of(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= SEQUENCE OF INTEGER "
            "B ::= SEQUENCE OF A "
            "C ::= SEQUENCE OF BOOLEAN "
            "D ::= SEQUENCE OF E "
            "E ::= BOOLEAN "
            "F ::= SEQUENCE OF CHOICE { a BOOLEAN, b INTEGER } "
            "G ::= SEQUENCE OF ENUMERATED { one } "
            "H ::= SEQUENCE OF SEQUENCE { a INTEGER } "
            "I ::= SEQUENCE OF BIT STRING "
            "J ::= SEQUENCE OF OCTET STRING "
            "K ::= SEQUENCE OF OBJECT IDENTIFIER "
            "L ::= SEQUENCE OF SEQUENCE OF NULL "
            "M ::= SEQUENCE OF SET OF NULL "
            "N ::= SEQUENCE OF a INTEGER "
            "O ::= SET OF a INTEGER "
            "END",
            "xer",
        )

        datas = [
            ("A", [], b"<A />"),
            ("A", [1, 4], b"<A><INTEGER>1</INTEGER><INTEGER>4</INTEGER></A>"),
            ("B", [[5]], b"<B><A><INTEGER>5</INTEGER></A></B>"),
            ("C", [True, False], b"<C><true /><false /></C>"),
            ("D", [True], b"<D><true /></D>"),
            ("F", [("a", True), ("b", 1)], b"<F><a><true /></a><b>1</b></F>"),
            ("G", ["one"], b"<G><one /></G>"),
            ("H", [{"a": 1}], b"<H><SEQUENCE><a>1</a></SEQUENCE></H>"),
            ("I", [(b"\x80", 1)], b"<I><BIT_STRING>1</BIT_STRING></I>"),
            ("J", [b"\x12"], b"<J><OCTET_STRING>12</OCTET_STRING></J>"),
            ("K", ["1.2.30"], b"<K><OBJECT_IDENTIFIER>1.2.30</OBJECT_IDENTIFIER></K>"),
            (
                "L",
                [[None], []],
                b"<L><SEQUENCE_OF><NULL /></SEQUENCE_OF><SEQUENCE_OF /></L>",
            ),
            ("M", [[None], []], b"<M><SET_OF><NULL /></SET_OF><SET_OF /></M>"),
            ("N", [], b"<N />"),
            ("N", [1, 4], b"<N><a>1</a><a>4</a></N>"),
            ("O", [], b"<O />"),
            ("O", [1, 4], b"<O><a>1</a><a>4</a></O>"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_choice(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= CHOICE { "
            "  a BOOLEAN, "
            "  b INTEGER, "
            "  c CHOICE { "
            "    a INTEGER "
            "  } "
            "} "
            "B ::= SEQUENCE OF A "
            "END",
            "xer",
        )

        datas = [
            ("A", ("a", True), b"<A><a><true /></a></A>"),
            ("A", ("b", 1), b"<A><b>1</b></A>"),
            ("A", ("c", ("a", 534)), b"<A><c><a>534</a></c></A>"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        # Encode error.
        with self.assertRaises(fixtures.EncodeError) as cm:
            foo.encode("A", ("d", None))

        self.assertEqual(
            str(cm.exception), "A: Expected choice 'a', 'b' or 'c', but got 'd'."
        )

        # Decode error.
        with self.assertRaises(fixtures.DecodeError) as cm:
            foo.decode("A", b"<A><d><true /></d></A>")

        self.assertEqual(
            str(cm.exception), "A: Expected a name of an alternative of the CHOICE."
        )

        # Encode of error.
        with self.assertRaises(fixtures.EncodeError) as cm:
            foo.encode("B", [("d", None)])

        self.assertEqual(
            str(cm.exception), "B: Expected choice 'a', 'b' or 'c', but got 'd'."
        )

        # Decode of error.
        with self.assertRaises(fixtures.DecodeError) as cm:
            foo.decode("B", b"<B><d><true /></d></B>")

        self.assertEqual(
            str(cm.exception),
            "B[0]: Expected a name of an alternative of the CHOICE.",
        )

    def test_utf8_string(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= UTF8String END", "xer"
        )

        datas = [
            ("A", "", b"<A />"),
            ("A", "bar", b"<A>bar</A>"),
            ("A", "a\u1010c", b"<A>a&#4112;c</A>"),
            ("A", "f → ∝", b"<A>f &#8594; &#8733;</A>"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_universal_string(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= UniversalString END", "xer"
        )

        datas = [("A", "bar", b"<A>bar</A>")]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode(foo, type_name, decoded, encoded)

    def test_utc_time(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= UTCTime END", "xer"
        )

        datas = [
            ("A", ut2dt("9205210000Z"), b"<A>920521000000Z</A>"),
            ("A", ut2dt("920622123421Z"), b"<A>920622123421Z</A>"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_control_characters(self):
        """The control characters but tab, line feed and carriage return are
        empty elements, with no space in them (X.680 12.15.5).

        """

        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= SEQUENCE { a UTF8String, bel NULL } "
            "END",
            "xer",
        )

        datas = [
            (
                "A",
                {"a": "x\x07y\x00\tz\x1f", "bel": None},
                b"<A><a>x<bel/>y<nul/>\tz<is1/></a><bel /></A>",
            ),
            # A carriage return is a reference, as a reader makes one that
            # is written as it is a line feed.
            (
                "A",
                {"a": "x\r\ny\r", "bel": None},
                b"<A><a>x&#13;\ny&#13;</a><bel /></A>",
            ),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_generalized_time(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= GeneralizedTime END", "xer"
        )

        datas = [
            ("A", gt2dt("199205210000Z"), b"<A>19920521000000Z</A>"),
            ("A", gt2dt("19920622123421Z"), b"<A>19920622123421Z</A>"),
            ("A", gt2dt("19920722132100.3Z"), b"<A>19920722132100.3Z</A>"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_time_seconds_are_written(self):
        """The seconds of a UTCTime and a GeneralizedTime are written, if
        they are 00, and the short form is still read.

        """

        for type_name, short, full in [
            ("UTCTime", "2612130351Z", "261213035100Z"),
            ("GeneralizedTime", "202612130351Z", "20261213035100Z"),
            ("GeneralizedTime", "202612130351+0200", "20261213035100+0200"),
        ]:
            foo = fixtures.compile_string(
                f"Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= {type_name} END",
                "xer",
            )
            to_datetime = ut2dt if type_name == "UTCTime" else gt2dt
            decoded = to_datetime(full)

            self.assertEqual(to_datetime(short), decoded)
            self.assertEqual(foo.encode("A", decoded), f"<A>{full}</A>".encode("ascii"))
            self.assertEqual(
                foo.decode("A", f"<A>{short}</A>".encode("ascii")), decoded
            )
            self.assertEqual(foo.decode("A", f"<A>{full}</A>".encode("ascii")), decoded)

    def test_any(self):
        """The value of an ANY is that of the type it is (X.693 8.5), which only
        an ANY DEFINED BY with choices tells.

        """

        foo = fixtures.compile_string("Foo DEFINITIONS ::= BEGIN A ::= ANY END", "xer")

        with self.assertRaises(NotImplementedError) as cm:
            foo.encode("A", b"")

        self.assertEqual(
            str(cm.exception),
            "XER needs the type of the value of an ANY or an open type.",
        )

        with self.assertRaises(NotImplementedError) as cm:
            foo.decode("A", b"<A />")

        self.assertEqual(
            str(cm.exception),
            "XER needs the type of the value of an ANY or an open type.",
        )

        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "Fie ::= SEQUENCE { bar INTEGER, fum ANY DEFINED BY bar } "
            "END",
            "xer",
            any_defined_by_choices={("Foo", "Fie", "fum"): {0: "NULL", 1: "INTEGER"}},
        )

        datas = [
            ("Fie", {"bar": 0, "fum": None}, b"<Fie><bar>0</bar><fum /></Fie>"),
            ("Fie", {"bar": 1, "fum": 5}, b"<Fie><bar>1</bar><fum>5</fum></Fie>"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        with self.assertRaises(fixtures.EncodeError) as cm:
            foo.encode("Fie", {"bar": 2, "fum": 5})

        self.assertEqual(str(cm.exception), "Fie.fum: Bad AnyDefinedBy choice 2.")

    def test_foo(self):
        foo = fixtures.compile_files(["tests/files/foo.asn"], "xer")

        self.assertEqual(len(foo.types), 2)
        self.assertTrue(foo.types["Question"] is not None)
        self.assertTrue(foo.types["Answer"] is not None)
        self.assertEqual(len(foo.modules), 1)
        self.assertTrue(foo.modules["Foo"] is not None)

        # Question.
        decoded_message = {"id": 1, "question": "Is 1+1=3?"}
        encoded_message = (
            b"<Question><id>1</id><question>Is 1+1=3?</question></Question>"
        )

        encoded = foo.encode("Question", decoded_message)
        self.assertEqual(encoded, encoded_message)
        decoded = foo.decode("Question", encoded)
        self.assertEqual(decoded, decoded_message)

        # Answer.
        decoded_message = {"id": 1, "answer": False}
        encoded_message = b"<Answer><id>1</id><answer><false /></answer></Answer>"

        encoded = foo.encode("Answer", decoded_message)
        self.assertEqual(encoded, encoded_message)
        decoded = foo.decode("Answer", encoded)
        self.assertEqual(decoded, decoded_message)

        # Encode a question with missing field 'id'.
        with self.assertRaises(fixtures.EncodeError) as cm:
            encoded = foo.encode("Question", {"question": "Is 1+1=3?"})

        self.assertEqual(
            str(cm.exception),
            "Question: Sequence member 'id' not found in {'question': 'Is 1+1=3?'}.",
        )

    def test_decode_length(self):
        foo = fixtures.compile_files("tests/files/foo.asn", "xer")

        with self.assertRaises(fixtures.DecodeError) as cm:
            foo.decode_length(b"")

        self.assertEqual(
            str(cm.exception), "Decode length is not supported for this codec."
        )

    def test_rrc_8_6_0(self):
        rrc = fixtures.compile_files("tests/files/3gpp/rrc_8_6_0.asn", "xer")

        # Message 1.
        decoded = {
            "message": (
                "c1",
                (
                    "paging",
                    {"systemInfoModification": "true", "nonCriticalExtension": {}},
                ),
            )
        }

        encoded = (
            b"<PCCH-Message><message><c1><paging><systemInfoModification><"
            b"true /></systemInfoModification><nonCriticalExtension /></pa"
            b"ging></c1></message></PCCH-Message>"
        )

        self.assert_encode_decode_string(rrc, "PCCH-Message", decoded, encoded)

        # Message 2.
        decoded = {
            "message": {
                "dl-Bandwidth": "n6",
                "phich-Config": {"phich-Duration": "normal", "phich-Resource": "half"},
                "systemFrameNumber": (b"\x12", 8),
                "spare": (b"\x34\x40", 10),
            }
        }

        encoded = (
            b"<BCCH-BCH-Message><message><dl-Bandwidth><n6 /></dl-Bandwidt"
            b"h><phich-Config><phich-Duration><normal /></phich-Duration><"
            b"phich-Resource><half /></phich-Resource></phich-Config><syst"
            b"emFrameNumber>00010010</systemFrameNumber><spare>0011010001<"
            b"/spare></message></BCCH-BCH-Message>"
        )

        self.assert_encode_decode_string(rrc, "BCCH-BCH-Message", decoded, encoded)

        # Message 3.
        decoded = {
            "message": (
                "c1",
                (
                    "systemInformation",
                    {
                        "criticalExtensions": (
                            "systemInformation-r8",
                            {
                                "sib-TypeAndInfo": [
                                    (
                                        "sib2",
                                        {
                                            "ac-BarringInfo": {
                                                "ac-BarringForEmergency": True,
                                                "ac-BarringForMO-Data": {
                                                    "ac-BarringFactor": "p95",
                                                    "ac-BarringTime": "s128",
                                                    "ac-BarringForSpecialAC": (
                                                        b"\xf0",
                                                        5,
                                                    ),
                                                },
                                            },
                                            "radioResourceConfigCommon": {
                                                "rach-ConfigCommon": {
                                                    "preambleInfo": {
                                                        "numberOfRA-Preambles": "n24",
                                                        "preamblesGroupAConfig": {
                                                            "sizeOfRA-PreamblesGroupA": "n28",
                                                            "messageSizeGroupA": "b144",
                                                            "messagePowerOffsetGroupB": "minusinfinity",
                                                        },
                                                    },
                                                    "powerRampingParameters": {
                                                        "powerRampingStep": "dB0",
                                                        "preambleInitialReceivedTargetPower": "dBm-102",
                                                    },
                                                    "ra-SupervisionInfo": {
                                                        "preambleTransMax": "n8",
                                                        "ra-ResponseWindowSize": "sf6",
                                                        "mac-ContentionResolutionTimer": "sf48",
                                                    },
                                                    "maxHARQ-Msg3Tx": 8,
                                                },
                                                "bcch-Config": {
                                                    "modificationPeriodCoeff": "n2"
                                                },
                                                "pcch-Config": {
                                                    "defaultPagingCycle": "rf256",
                                                    "nB": "twoT",
                                                },
                                                "prach-Config": {
                                                    "rootSequenceIndex": 836,
                                                    "prach-ConfigInfo": {
                                                        "prach-ConfigIndex": 33,
                                                        "highSpeedFlag": False,
                                                        "zeroCorrelationZoneConfig": 10,
                                                        "prach-FreqOffset": 64,
                                                    },
                                                },
                                                "pdsch-ConfigCommon": {
                                                    "referenceSignalPower": -60,
                                                    "p-b": 2,
                                                },
                                                "pusch-ConfigCommon": {
                                                    "pusch-ConfigBasic": {
                                                        "n-SB": 1,
                                                        "hoppingMode": "interSubFrame",
                                                        "pusch-HoppingOffset": 10,
                                                        "enable64QAM": False,
                                                    },
                                                    "ul-ReferenceSignalsPUSCH": {
                                                        "groupHoppingEnabled": True,
                                                        "groupAssignmentPUSCH": 22,
                                                        "sequenceHoppingEnabled": False,
                                                        "cyclicShift": 5,
                                                    },
                                                },
                                                "pucch-ConfigCommon": {
                                                    "deltaPUCCH-Shift": "ds1",
                                                    "nRB-CQI": 98,
                                                    "nCS-AN": 4,
                                                    "n1PUCCH-AN": 2047,
                                                },
                                                "soundingRS-UL-ConfigCommon": (
                                                    "setup",
                                                    {
                                                        "srs-BandwidthConfig": "bw0",
                                                        "srs-SubframeConfig": "sc4",
                                                        "ackNackSRS-SimultaneousTransmission": True,
                                                    },
                                                ),
                                                "uplinkPowerControlCommon": {
                                                    "p0-NominalPUSCH": -126,
                                                    "alpha": "al0",
                                                    "p0-NominalPUCCH": -127,
                                                    "deltaFList-PUCCH": {
                                                        "deltaF-PUCCH-Format1": "deltaF-2",
                                                        "deltaF-PUCCH-Format1b": "deltaF1",
                                                        "deltaF-PUCCH-Format2": "deltaF0",
                                                        "deltaF-PUCCH-Format2a": "deltaF-2",
                                                        "deltaF-PUCCH-Format2b": "deltaF0",
                                                    },
                                                    "deltaPreambleMsg3": -1,
                                                },
                                                "ul-CyclicPrefixLength": "len1",
                                            },
                                            "ue-TimersAndConstants": {
                                                "t300": "ms100",
                                                "t301": "ms200",
                                                "t310": "ms50",
                                                "n310": "n2",
                                                "t311": "ms30000",
                                                "n311": "n2",
                                            },
                                            "freqInfo": {
                                                "additionalSpectrumEmission": 3
                                            },
                                            "timeAlignmentTimerCommon": "sf500",
                                        },
                                    ),
                                    (
                                        "sib3",
                                        {
                                            "cellReselectionInfoCommon": {
                                                "q-Hyst": "dB0",
                                                "speedStateReselectionPars": {
                                                    "mobilityStateParameters": {
                                                        "t-Evaluation": "s180",
                                                        "t-HystNormal": "s180",
                                                        "n-CellChangeMedium": 1,
                                                        "n-CellChangeHigh": 16,
                                                    },
                                                    "q-HystSF": {
                                                        "sf-Medium": "dB-6",
                                                        "sf-High": "dB-4",
                                                    },
                                                },
                                            },
                                            "cellReselectionServingFreqInfo": {
                                                "threshServingLow": 7,
                                                "cellReselectionPriority": 3,
                                            },
                                            "intraFreqCellReselectionInfo": {
                                                "q-RxLevMin": -33,
                                                "s-IntraSearch": 0,
                                                "presenceAntennaPort1": False,
                                                "neighCellConfig": (b"\x80", 2),
                                                "t-ReselectionEUTRA": 4,
                                            },
                                        },
                                    ),
                                    ("sib4", {}),
                                    (
                                        "sib5",
                                        {
                                            "interFreqCarrierFreqList": [
                                                {
                                                    "dl-CarrierFreq": 1,
                                                    "q-RxLevMin": -45,
                                                    "t-ReselectionEUTRA": 0,
                                                    "threshX-High": 31,
                                                    "threshX-Low": 29,
                                                    "allowedMeasBandwidth": "mbw6",
                                                    "presenceAntennaPort1": True,
                                                    "neighCellConfig": (b"\x00", 2),
                                                    "q-OffsetFreq": "dB0",
                                                }
                                            ]
                                        },
                                    ),
                                    ("sib6", {"t-ReselectionUTRA": 3}),
                                    ("sib7", {"t-ReselectionGERAN": 3}),
                                    (
                                        "sib8",
                                        {
                                            "parameters1XRTT": {
                                                "longCodeState1XRTT": (
                                                    b"\x01#Eg\x89\x00",
                                                    42,
                                                )
                                            }
                                        },
                                    ),
                                    ("sib9", {"hnb-Name": b"4"}),
                                    (
                                        "sib10",
                                        {
                                            "messageIdentifier": (b"#4", 16),
                                            "serialNumber": (b"\x124", 16),
                                            "warningType": b"2\x12",
                                        },
                                    ),
                                    (
                                        "sib11",
                                        {
                                            "messageIdentifier": (b"g\x88", 16),
                                            "serialNumber": (b"T5", 16),
                                            "warningMessageSegmentType": "notLastSegment",
                                            "warningMessageSegmentNumber": 19,
                                            "warningMessageSegment": b"\x12",
                                        },
                                    ),
                                ]
                            },
                        )
                    },
                ),
            )
        }

        encoded = (
            b"<BCCH-DL-SCH-Message><message><c1><systemInformation><critic"
            b"alExtensions><systemInformation-r8><sib-TypeAndInfo><sib2><a"
            b"c-BarringInfo><ac-BarringForEmergency><true /></ac-BarringFo"
            b"rEmergency><ac-BarringForMO-Data><ac-BarringFactor><p95 /></"
            b"ac-BarringFactor><ac-BarringTime><s128 /></ac-BarringTime><a"
            b"c-BarringForSpecialAC>11110</ac-BarringForSpecialAC></ac-Bar"
            b"ringForMO-Data></ac-BarringInfo><radioResourceConfigCommon><"
            b"rach-ConfigCommon><preambleInfo><numberOfRA-Preambles><n24 /"
            b"></numberOfRA-Preambles><preamblesGroupAConfig><sizeOfRA-Pre"
            b"amblesGroupA><n28 /></sizeOfRA-PreamblesGroupA><messageSizeG"
            b"roupA><b144 /></messageSizeGroupA><messagePowerOffsetGroupB>"
            b"<minusinfinity /></messagePowerOffsetGroupB></preamblesGroup"
            b"AConfig></preambleInfo><powerRampingParameters><powerRamping"
            b"Step><dB0 /></powerRampingStep><preambleInitialReceivedTarge"
            b"tPower><dBm-102 /></preambleInitialReceivedTargetPower></pow"
            b"erRampingParameters><ra-SupervisionInfo><preambleTransMax><n"
            b"8 /></preambleTransMax><ra-ResponseWindowSize><sf6 /></ra-Re"
            b"sponseWindowSize><mac-ContentionResolutionTimer><sf48 /></ma"
            b"c-ContentionResolutionTimer></ra-SupervisionInfo><maxHARQ-Ms"
            b"g3Tx>8</maxHARQ-Msg3Tx></rach-ConfigCommon><bcch-Config><mod"
            b"ificationPeriodCoeff><n2 /></modificationPeriodCoeff></bcch-"
            b"Config><pcch-Config><defaultPagingCycle><rf256 /></defaultPa"
            b"gingCycle><nB><twoT /></nB></pcch-Config><prach-Config><root"
            b"SequenceIndex>836</rootSequenceIndex><prach-ConfigInfo><prac"
            b"h-ConfigIndex>33</prach-ConfigIndex><highSpeedFlag><false />"
            b"</highSpeedFlag><zeroCorrelationZoneConfig>10</zeroCorrelati"
            b"onZoneConfig><prach-FreqOffset>64</prach-FreqOffset></prach-"
            b"ConfigInfo></prach-Config><pdsch-ConfigCommon><referenceSign"
            b"alPower>-60</referenceSignalPower><p-b>2</p-b></pdsch-Config"
            b"Common><pusch-ConfigCommon><pusch-ConfigBasic><n-SB>1</n-SB>"
            b"<hoppingMode><interSubFrame /></hoppingMode><pusch-HoppingOf"
            b"fset>10</pusch-HoppingOffset><enable64QAM><false /></enable6"
            b"4QAM></pusch-ConfigBasic><ul-ReferenceSignalsPUSCH><groupHop"
            b"pingEnabled><true /></groupHoppingEnabled><groupAssignmentPU"
            b"SCH>22</groupAssignmentPUSCH><sequenceHoppingEnabled><false "
            b"/></sequenceHoppingEnabled><cyclicShift>5</cyclicShift></ul-"
            b"ReferenceSignalsPUSCH></pusch-ConfigCommon><pucch-ConfigComm"
            b"on><deltaPUCCH-Shift><ds1 /></deltaPUCCH-Shift><nRB-CQI>98</"
            b"nRB-CQI><nCS-AN>4</nCS-AN><n1PUCCH-AN>2047</n1PUCCH-AN></puc"
            b"ch-ConfigCommon><soundingRS-UL-ConfigCommon><setup><srs-Band"
            b"widthConfig><bw0 /></srs-BandwidthConfig><srs-SubframeConfig"
            b"><sc4 /></srs-SubframeConfig><ackNackSRS-SimultaneousTransmi"
            b"ssion><true /></ackNackSRS-SimultaneousTransmission></setup>"
            b"</soundingRS-UL-ConfigCommon><uplinkPowerControlCommon><p0-N"
            b"ominalPUSCH>-126</p0-NominalPUSCH><alpha><al0 /></alpha><p0-"
            b"NominalPUCCH>-127</p0-NominalPUCCH><deltaFList-PUCCH><deltaF"
            b"-PUCCH-Format1><deltaF-2 /></deltaF-PUCCH-Format1><deltaF-PU"
            b"CCH-Format1b><deltaF1 /></deltaF-PUCCH-Format1b><deltaF-PUCC"
            b"H-Format2><deltaF0 /></deltaF-PUCCH-Format2><deltaF-PUCCH-Fo"
            b"rmat2a><deltaF-2 /></deltaF-PUCCH-Format2a><deltaF-PUCCH-For"
            b"mat2b><deltaF0 /></deltaF-PUCCH-Format2b></deltaFList-PUCCH>"
            b"<deltaPreambleMsg3>-1</deltaPreambleMsg3></uplinkPowerContro"
            b"lCommon><ul-CyclicPrefixLength><len1 /></ul-CyclicPrefixLeng"
            b"th></radioResourceConfigCommon><ue-TimersAndConstants><t300>"
            b"<ms100 /></t300><t301><ms200 /></t301><t310><ms50 /></t310><"
            b"n310><n2 /></n310><t311><ms30000 /></t311><n311><n2 /></n311"
            b"></ue-TimersAndConstants><freqInfo><additionalSpectrumEmissi"
            b"on>3</additionalSpectrumEmission></freqInfo><timeAlignmentTi"
            b"merCommon><sf500 /></timeAlignmentTimerCommon></sib2><sib3><"
            b"cellReselectionInfoCommon><q-Hyst><dB0 /></q-Hyst><speedStat"
            b"eReselectionPars><mobilityStateParameters><t-Evaluation><s18"
            b"0 /></t-Evaluation><t-HystNormal><s180 /></t-HystNormal><n-C"
            b"ellChangeMedium>1</n-CellChangeMedium><n-CellChangeHigh>16</"
            b"n-CellChangeHigh></mobilityStateParameters><q-HystSF><sf-Med"
            b"ium><dB-6 /></sf-Medium><sf-High><dB-4 /></sf-High></q-HystS"
            b"F></speedStateReselectionPars></cellReselectionInfoCommon><c"
            b"ellReselectionServingFreqInfo><threshServingLow>7</threshSer"
            b"vingLow><cellReselectionPriority>3</cellReselectionPriority>"
            b"</cellReselectionServingFreqInfo><intraFreqCellReselectionIn"
            b"fo><q-RxLevMin>-33</q-RxLevMin><s-IntraSearch>0</s-IntraSear"
            b"ch><presenceAntennaPort1><false /></presenceAntennaPort1><ne"
            b"ighCellConfig>10</neighCellConfig><t-ReselectionEUTRA>4</t-R"
            b"eselectionEUTRA></intraFreqCellReselectionInfo></sib3><sib4 "
            b"/><sib5><interFreqCarrierFreqList><InterFreqCarrierFreqInfo>"
            b"<dl-CarrierFreq>1</dl-CarrierFreq><q-RxLevMin>-45</q-RxLevMi"
            b"n><t-ReselectionEUTRA>0</t-ReselectionEUTRA><threshX-High>31"
            b"</threshX-High><threshX-Low>29</threshX-Low><allowedMeasBand"
            b"width><mbw6 /></allowedMeasBandwidth><presenceAntennaPort1><"
            b"true /></presenceAntennaPort1><neighCellConfig>00</neighCell"
            b"Config><q-OffsetFreq><dB0 /></q-OffsetFreq></InterFreqCarrie"
            b"rFreqInfo></interFreqCarrierFreqList></sib5><sib6><t-Reselec"
            b"tionUTRA>3</t-ReselectionUTRA></sib6><sib7><t-ReselectionGER"
            b"AN>3</t-ReselectionGERAN></sib7><sib8><parameters1XRTT><long"
            b"CodeState1XRTT>000000010010001101000101011001111000100100</l"
            b"ongCodeState1XRTT></parameters1XRTT></sib8><sib9><hnb-Name>3"
            b"4</hnb-Name></sib9><sib10><messageIdentifier>001000110011010"
            b"0</messageIdentifier><serialNumber>0001001000110100</serialN"
            b"umber><warningType>3212</warningType></sib10><sib11><message"
            b"Identifier>0110011110001000</messageIdentifier><serialNumber"
            b">0101010000110101</serialNumber><warningMessageSegmentType><"
            b"notLastSegment /></warningMessageSegmentType><warningMessage"
            b"SegmentNumber>19</warningMessageSegmentNumber><warningMessag"
            b"eSegment>12</warningMessageSegment></sib11></sib-TypeAndInfo"
            b"></systemInformation-r8></criticalExtensions></systemInforma"
            b"tion></c1></message></BCCH-DL-SCH-Message>"
        )

        self.assert_encode_decode_string(rrc, "BCCH-DL-SCH-Message", decoded, encoded)

    def test_all_types(self):
        foo = fixtures.compile_files("tests/files/all_types.asn", "xer")

        datas = [
            ("Boolean", True, b"<Boolean><true /></Boolean>"),
            ("Integer", 127, b"<Integer>127</Integer>"),
            ("Integer", 0, b"<Integer>0</Integer>"),
            ("Integer", -128, b"<Integer>-128</Integer>"),
            ("Sequence", {}, b"<Sequence />"),
            ("Set", {}, b"<Set />"),
            ("Sequence2", {"a": 1}, b"<Sequence2><a>1</a></Sequence2>"),
            ("Set2", {"a": 2}, b"<Set2><a>2</a></Set2>"),
            ("Ia5string", "bar", b"<Ia5string>bar</Ia5string>"),
            ("SetOf", [], b"<SetOf />"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_repr_all_types(self):
        foo = fixtures.compile_files("tests/files/all_types.asn", "xer")

        self.assertEqual(repr(foo.types["Boolean"]), "Boolean(Boolean)")
        self.assertEqual(repr(foo.types["Integer"]), "Integer(Integer)")
        self.assertEqual(repr(foo.types["Real"]), "Real(Real)")
        self.assertEqual(repr(foo.types["Bitstring"]), "BitString(Bitstring)")
        self.assertEqual(repr(foo.types["Octetstring"]), "OctetString(Octetstring)")
        self.assertEqual(repr(foo.types["Null"]), "Null(Null)")
        self.assertEqual(
            repr(foo.types["Objectidentifier"]), "ObjectIdentifier(Objectidentifier)"
        )
        self.assertEqual(repr(foo.types["Enumerated"]), "Enumerated(Enumerated)")
        self.assertEqual(repr(foo.types["Utf8string"]), "UTF8String(Utf8string)")
        self.assertEqual(repr(foo.types["Sequence"]), "Sequence(Sequence, [])")
        self.assertEqual(repr(foo.types["Set"]), "Set(Set, [])")
        self.assertEqual(
            repr(foo.types["Sequence2"]), "Sequence(Sequence2, [Integer(a)])"
        )
        self.assertEqual(repr(foo.types["Set2"]), "Set(Set2, [Integer(a)])")
        self.assertEqual(
            repr(foo.types["Numericstring"]), "NumericString(Numericstring)"
        )
        self.assertEqual(
            repr(foo.types["Printablestring"]), "PrintableString(Printablestring)"
        )
        self.assertEqual(repr(foo.types["Ia5string"]), "IA5String(Ia5string)")
        self.assertEqual(
            repr(foo.types["Universalstring"]), "UniversalString(Universalstring)"
        )
        self.assertEqual(
            repr(foo.types["Visiblestring"]), "VisibleString(Visiblestring)"
        )
        self.assertEqual(
            repr(foo.types["Generalstring"]), "GeneralString(Generalstring)"
        )
        self.assertEqual(repr(foo.types["Bmpstring"]), "BMPString(Bmpstring)")
        self.assertEqual(
            repr(foo.types["Teletexstring"]), "TeletexString(Teletexstring)"
        )
        self.assertEqual(repr(foo.types["Utctime"]), "UTCTime(Utctime)")
        self.assertEqual(
            repr(foo.types["SequenceOf"]), "SequenceOf(SequenceOf, Integer(INTEGER))"
        )
        self.assertEqual(repr(foo.types["SetOf"]), "SetOf(SetOf, Integer(INTEGER))")
        self.assertEqual(
            repr(foo.types["GeneralizedTime1"]), "GeneralizedTime(GeneralizedTime1)"
        )
        self.assertEqual(repr(foo.types["Choice"]), "Choice(Choice, [Integer(a)])")
        self.assertEqual(repr(foo.types["Any"]), "Any(Any)")
        self.assertEqual(
            repr(foo.types["Sequence12"]),
            "Sequence(Sequence12, [SequenceOf(a, Recursive(Sequence12))])",
        )

    def test_all_types_automatic_tags(self):
        foo = fixtures.compile_files("tests/files/all_types_automatic_tags.asn", "xer")

        datas = [
            (
                "Sequence3",
                {"a": 1, "c": 2, "d": True},
                b"<Sequence3><a>1</a><c>2</c><d><true /></d></Sequence3>",
            )
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_indent_shapes(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN "
            "A ::= SEQUENCE { a INTEGER, b SEQUENCE OF BOOLEAN, c SEQUENCE {}, "
            "d UTF8String, e CHOICE { x NULL, y SEQUENCE OF INTEGER } } "
            "B ::= INTEGER "
            "C ::= SEQUENCE OF INTEGER "
            "END",
            "xer",
        )
        a = {
            "a": 1,
            "b": [True, False],
            "c": {},
            "d": 'x{"y": [1, 2]}, \\ \u00e9',
            "e": ("y", []),
        }
        # A line feed after the root only if it has children.
        datas = [
            (
                "A",
                a,
                0,
                b"<A>\n<a>1</a>\n<b>\n<true />\n<false />\n</b>\n<c />\n"
                b'<d>x{"y": [1, 2]}, \\ &#233;</d>\n<e>\n<y />\n</e>\n</A>\n',
            ),
            (
                "A",
                a,
                2,
                b"<A>\n  <a>1</a>\n  <b>\n    <true />\n    <false />\n  </b>\n"
                b'  <c />\n  <d>x{"y": [1, 2]}, \\ &#233;</d>\n'
                b"  <e>\n    <y />\n  </e>\n</A>\n",
            ),
            ("B", 5, 2, b"<B>5</B>"),
            ("C", [], 2, b"<C />"),
            (
                "C",
                [1, 2],
                3,
                b"<C>\n   <INTEGER>1</INTEGER>\n   <INTEGER>2</INTEGER>\n</C>\n",
            ),
        ]

        for type_name, decoded, indent, encoded in datas:
            self.assertEqual(foo.encode(type_name, decoded, indent=indent), encoded)
            self.assertEqual(foo.decode(type_name, encoded), decoded)

    def test_indent(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= SEQUENCE { "
            "  a SEQUENCE { "
            "    b BOOLEAN, "
            "    c INTEGER "
            "  } "
            "} "
            "END",
            "xer",
        )

        datas = [
            (
                "A",
                {"a": {"b": True, "c": 5}},
                (
                    b"<A>\n"
                    b"    <a>\n"
                    b"        <b>\n"
                    b"            <true />\n"
                    b"        </b>\n"
                    b"        <c>5</c>\n"
                    b"    </a>\n"
                    b"</A>\n"
                ),
            )
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded, indent=4)

    def test_issue_34(self):
        """Test that a choice type with a recursive member can be compiled and
        used.

        """

        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN "
            "A ::= SEQUENCE { "
            "  a B "
            "} "
            "B ::= CHOICE { "
            "  b A, "
            "  c NULL "
            "} "
            "END ",
            "xer",
        )

        decoded = {"a": ("b", {"a": ("c", None)})}
        encoded = b"<A><a><b><a><c /></a></b></a></A>"
        self.assert_encode_decode_string(foo, "A", decoded, encoded)

    def test_not_support_decode_with_length(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= OCTET STRING END", "xer"
        )

        with self.assertRaises(NotImplementedError) as cm:
            foo.decode_with_length("A", b"\x01\x23\x45\x67\x89\xab\xcd\xef")

        self.assertEqual(
            str(cm.exception), "This codec does not support decode_with_length()."
        )

    def test_open_types(self):
        """An open type needs the type of its value to be encoded with (X.697
        41, X.693 8.5), and is not supported.

        """

        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= EXTERNAL "
            "CLS ::= CLASS { &id INTEGER UNIQUE, &Type } "
            "T ::= SEQUENCE { id CLS.&id, value CLS.&Type } "
            "END",
            "xer",
        )

        with self.assertRaises(NotImplementedError):
            foo.encode(
                "A",
                {
                    "direct-reference": "1.2.3",
                    "encoding": ("single-ASN1-type", b"\x05"),
                },
            )

        with self.assertRaises(NotImplementedError):
            foo.encode("T", {"id": 1, "value": b"\x05"})


FILES = os.path.join(os.path.dirname(__file__), "files")


def read_file(name):
    with open(os.path.join(FILES, name), "rb") as fin:
        return fin.read()


def load_xer_decoding(lenient=False):
    return asnkitrt.runtime.load(read_file("xer_decoding.asni"), "xer", lenient=lenient)


class XerDecodingTest(unittest.TestCase):
    """What a decoder makes of XML given as the types of
    tests/files/xer_decoding.asn, and what it rejects, as
    tests/files/xer_decoding.json says, worked out of X.693 and X.680.

    """

    maxDiff = None
    CASES = json.loads(read_file("xer_decoding.json"))

    def test_the_file_is_what_the_compiler_makes(self):
        compiled = asnkitrt.syntax.from_asni(
            fixtures.compile_files_to_asni("tests/files/xer_decoding.asn")
        )

        self.assertEqual(
            asnkitrt.syntax.from_asni(read_file("xer_decoding.asni")).modules,
            compiled.modules,
        )

    def test_decodes(self):
        specs = {False: load_xer_decoding(), True: load_xer_decoding(lenient=True)}

        for case in self.CASES["decodes"]:
            with self.subTest(type=case["type"], xer=case["xer"]):
                spec = specs[case.get("lenient", False)]
                decoded = spec.decode(case["type"], case["xer"].encode("utf-8"))

                # 0.0 == -0.0 in Python, so the values are compared as
                # they are written, with the sign of a zero.
                self.assertEqual(to_json(decoded), case["value"])

                if "reencoded" in case:
                    self.assertEqual(
                        spec.encode(case["type"], decoded),
                        case["reencoded"].encode("utf-8"),
                    )

    def test_errors(self):
        """Each error tells where it is, in the value and in the data, and
        what is wrong.

        """

        specs = {False: load_xer_decoding(), True: load_xer_decoding(lenient=True)}

        for case in self.CASES["errors"]:
            with self.subTest(type=case["type"], xer=case["xer"]):
                spec = specs[case.get("lenient", False)]

                with self.assertRaises(asnkitrt.DecodeError) as cm:
                    spec.decode(case["type"], case["xer"].encode("utf-8"))

                self.assertEqual(cm.exception.location_str, case["location"])
                self.assertEqual(cm.exception.message, case["message"])
                self.assertEqual(cm.exception.offset, case["offset"])
                self.assertEqual(
                    str(cm.exception), case["location"] + ": " + case["message"]
                )

    def test_messages_of_reals(self):
        spec = load_xer_decoding()

        for encoded, message in [
            (
                b"<R><r>1E400</r></R>",
                "The number is too large for a REAL, a float of 64 bits here.",
            ),
            (
                b"<R><r>1E-400</r></R>",
                "The number is not 0 and too close to 0 for a REAL, a float "
                "of 64 bits here.",
            ),
        ]:
            with self.subTest(encoded=encoded):
                with self.assertRaises(asnkitrt.DecodeError) as cm:
                    spec.decode("R", encoded)

                self.assertEqual(str(cm.exception), "R.r: " + message)

    def test_a_real_is_written_as_it_was(self):
        """The special values are empty elements (X.693 8.3.8), and the
        digits those of `repr()`.

        """

        spec = load_xer_decoding()

        for value, written in [
            (float("inf"), b"<R><r><PLUS-INFINITY /></r></R>"),
            (float("-inf"), b"<R><r><MINUS-INFINITY /></r></R>"),
            (float("nan"), b"<R><r><NOT-A-NUMBER /></r></R>"),
            (-0.0, b"<R><r>-0</r></R>"),
            (0.0, b"<R><r>0</r></R>"),
            (0.1, b"<R><r>0.1E0</r></R>"),
            (40.0, b"<R><r>4.0E1</r></R>"),
            (5e-324, b"<R><r>5.0E-324</r></R>"),
            (1.5e16, b"<R><r>1.5E16</r></R>"),
            (1e-7, b"<R><r>1.0E-7</r></R>"),
            (1.7976931348623157e308, b"<R><r>1.7976931348623157E308</r></R>"),
        ]:
            with self.subTest(value=value):
                self.assertEqual(spec.encode("R", {"r": value}), written)

    def test_members_of_a_sequence_are_written_in_their_order(self):
        """The additions before the root members after them (X.680
        25.20).

        """

        spec = load_xer_decoding()

        self.assertEqual(
            spec.encode("M", {"a": 1, "b": 2, "c": 3}),
            b"<M><a>1</a><b>2</b><c>3</c></M>",
        )


# What the decoder of XER tells of what is not XML, as the runtimes for Rust
# and the JVM tell it.
ENDS = "The XML ends before the document element is closed."
END_TAG = "The XML has an end tag that does not match its start tag."
TAG = "The XML has a tag that is not well formed."
REFERENCE = "The XML has a reference that is not to a character."
CHARACTER = "The XML has a character that XML does not allow."
OUTSIDE = "The XML has something other than white-space outside the document element."
DECLARED_AGAIN = "The XML has an XML declaration that is not at its start."
MARKUP = "The XML has markup that is not well formed."


class XerOffsetsTest(unittest.TestCase):
    """The offset of an error, in bytes of the UTF-8 of the data, as the
    runtimes for Rust and the JVM have it.

    """

    def decode_error(self, spec, name, data):
        with self.assertRaises(asnkitrt.DecodeError) as cm:
            spec.decode(name, data)

        return cm.exception

    def test_the_examples_of_the_issue(self):
        spec = load_xer_decoding()
        error = self.decode_error(spec, "S", b"<S><a>1</a><zzz>2</zzz></S>")

        self.assertEqual(error.offset, 11)
        self.assertEqual(str(error), "S.zzz: The type has no member of this name.")

        error = self.decode_error(spec, "S", b"<S><a>1</a")

        self.assertEqual(error.offset, 10)
        self.assertEqual(
            str(error), "S: The XML ends before the document element is closed."
        )

    def test_an_offset_is_in_bytes(self):
        text = '<?xml version="1.0" encoding="UTF-8"?>\n<ST><s>\u00e9\U0001f600</s><zzz/></ST>'
        data = text.encode("utf-8")

        for given in [data, bytearray(data)]:
            with self.subTest(given=type(given)):
                error = self.decode_error(load_xer_decoding(), "ST", given)

                self.assertEqual(
                    str(error), "ST.zzz: The type has no member of this name."
                )
                self.assertEqual(error.offset, data.index(b"<zzz/>"))
                self.assertNotEqual(error.offset, text.index("<zzz/>"))

        # After a byte order mark, which a lenient decoder takes.
        data = "\ufeff<ST><s>\u00e9</s><s/></ST>".encode("utf-8")
        error = self.decode_error(load_xer_decoding(lenient=True), "ST", data)

        self.assertEqual(str(error), "ST.s: The member is given more than once.")
        self.assertEqual(error.offset, data.index(b"<s/>"))
        self.assertEqual(error.offset, 16)

    def test_data_that_is_not_utf8(self):
        spec = load_xer_decoding()

        for data, offset in [
            (b"<S><a>\xff</a></S>", 6),
            (b"<S><a>\xc3</a></S>", 6),
            (b"<S>\xc3\xa9<a>\xed\xa0\x80</a></S>", 8),
            (b"<S><a>\xe2\x82", 6),
        ]:
            with self.subTest(data=data):
                error = self.decode_error(spec, "S", data)

                self.assertEqual(str(error), "S: Expected UTF-8.")
                self.assertEqual(error.offset, offset)

    def test_an_error_late_in_large_data(self):
        spec = load_xer_decoding()
        items = "<INTEGER>1</INTEGER>" * 10000
        data = "<L>{}<INTEGER>x</INTEGER></L>".format(items).encode("utf-8")
        error = self.decode_error(spec, "L", data)

        self.assertEqual(str(error), "L[10000]: Expected an integer.")
        self.assertEqual(error.offset, data.index(b"<INTEGER>x"))

        error = self.decode_error(spec, "L", data[:-4])

        self.assertEqual(str(error), "L: " + ENDS)
        self.assertEqual(error.offset, len(data) - 4)

    def test_lenient_decoding(self):
        spec = load_xer_decoding(lenient=True)

        self.assertEqual(spec.decode("S", b"<S><a>1</a><zzz>2</zzz></S>"), {"a": 1})

        error = self.decode_error(spec, "S", b"<S><!-- c --><zzz/><x:a>1.5</x:a></S>")

        self.assertEqual(str(error), "S.a: Expected an integer.")
        self.assertEqual(error.offset, 19)

    def test_what_xer_does_not_have(self):
        """What XER does not have is an error where it begins."""

        spec = load_xer_decoding()

        for data, message, offset in [
            (b"<S><a>1</a><!-- c --></S>", "XER has no comments.", 11),
            (b"<S><a>1</a><?pi x?></S>", "XER has no processing instructions.", 11),
            (b"<S><a x='1'>1</a></S>", "XER has no attributes.", 3),
            (b"<S><x:a>1</x:a></S>", "XER has no namespaces.", 3),
            (
                b"<!DOCTYPE S [<!ENTITY e 'x'>]><S><a>1</a></S>",
                "A document type declaration is not supported.",
                0,
            ),
            (
                b'<?xml version="1.0" encoding="UTF-8"?>\n<!DOCTYPE S><S/>',
                "A document type declaration is not supported.",
                39,
            ),
        ]:
            with self.subTest(data=data):
                error = self.decode_error(spec, "S", data)

                self.assertEqual(error.message, message)
                self.assertEqual(error.offset, offset)

        error = self.decode_error(
            load_xer_decoding(lenient=True),
            "S",
            b"\xef\xbb\xbf<?xml version='1.1'?><S/>",
        )

        self.assertEqual(str(error), "S: The document is not of XML 1.0.")
        self.assertEqual(error.offset, 3)

    def test_what_is_not_xml_is_told_where_it_is(self):
        """What is not XML is told as the runtime for Rust tells it, and
        where, whatever expat found.

        """

        from asnkitrt.codecs import xer

        for text, message, offset in [
            ("<S><p>1</p", ENDS, 10),
            ("<S><p>1</p>", ENDS, 11),
            ("", ENDS, 0),
            ("<S", ENDS, 2),
            ("<S><!-- x", ENDS, 9),
            ("<S><![CDATA[x", ENDS, 13),
            ("<S><!-", ENDS, 6),
            ("<S a='1", ENDS, 7),
            ("<S>&amp", ENDS, 7),
            ("<S><p>1</q></S>", END_TAG, 7),
            ("<S><p>\u00e9</q></S>", END_TAG, 8),
            ("</S>", END_TAG, 0),
            ("<S/><S/>", OUTSIDE, 4),
            ("<S>x</S>y", OUTSIDE, 8),
            ("<S/>\n  y", OUTSIDE, 7),
            ("x<S/>", OUTSIDE, 0),
            ("<S/>&amp;", OUTSIDE, 4),
            ("<S a=1/>", TAG, 0),
            ("<S><p a='1' a='2'/></S>", TAG, 3),
            ("<S><p a='<'/></S>", TAG, 3),
            ("<S(/>", TAG, 0),
            ("< S/>", TAG, 0),
            ("<S><p/ ></S>", TAG, 3),
            ("<S></ S>", TAG, 3),
            ("<S><pa='1'/></S>", TAG, 3),
            ("<S>&nope;</S>", REFERENCE, 3),
            ("<S>\u00e9&nope;</S>", REFERENCE, 5),
            ("<S>&#0;</S>", REFERENCE, 3),
            ("<S>&#xZZ;</S>", REFERENCE, 3),
            ("<S>a & b</S>", REFERENCE, 5),
            ("<S><p a='&x;'/></S>", REFERENCE, 9),
            ("<S>\x01</S>", CHARACTER, 3),
            ("<S><!-- \x01 --></S>", CHARACTER, 8),
            ("<S>]]></S>", MARKUP, 3),
            ("<S><!x></S>", MARKUP, 3),
            ("<S><!-- a -- b --></S>", MARKUP, 3),
            ("<S><!-- a ---></S>", MARKUP, 3),
            ("<S>&#X41;</S>", REFERENCE, 3),
            ("<S a='&#0;'/>", REFERENCE, 6),
            ("<S a='\x01'/>", CHARACTER, 6),
            ("<S><?pi \x01?></S>", CHARACTER, 8),
            ("<S><![CDATA[\x01]]></S>", CHARACTER, 12),
            ("<S><?XML a?></S>", DECLARED_AGAIN, 3),
            ("<S/>\x00", CHARACTER, 4),
            ('<S/><?xml version="1.0"?>', DECLARED_AGAIN, 4),
            ("<!DOCTYPE S><S/>", "A document type declaration is not supported.", 0),
        ]:
            data = text.encode("utf-8")

            with self.subTest(text=text):
                self.assertEqual(
                    (xer.diagnose(data).message, xer.diagnose(data).offset),
                    (message, offset),
                )

                for lenient in [True, False]:
                    with self.assertRaises(asnkitrt.DecodeError) as cm:
                        xer.parse(data, lenient)

                    self.assertEqual(
                        (cm.exception.message, cm.exception.offset), (message, offset)
                    )

        for text in [
            "<S/>",
            "\ufeff<?xml version='1.0'?><!-- c --><?pi x?>\n"
            "<S a=\"&lt;&#65;\" b='x'>t&amp;<![CDATA[<]]><p\n/></S >\n<!---->",
            "<\u00e9:p-1._x>\u00e9</\u00e9:p-1._x>",
        ]:
            with self.subTest(text=text):
                self.assertIsNone(xer.diagnose(text.encode("utf-8")))
                xer.parse(text.encode("utf-8"), True)

        # What `diagnose()` does not tell.
        with self.assertRaises(asnkitrt.DecodeError) as cm:
            xer.parse(b"<a>" * 129, True)

        self.assertEqual(cm.exception.message, "The XML is nested too deeply.")
        self.assertEqual(cm.exception.offset, 3 * 128)


if __name__ == "__main__":
    unittest.main()
