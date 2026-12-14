#!/usr/bin/env python
# -*- coding: utf-8 -*-
# Copyright (c) 2025 BoxTheta
# Copyright (c) 2017-2019 Erik Moqvist
#
# SPDX-License-Identifier: Apache-2.0


import json
import os
import unittest

import asnkitrt
from tests import compiled as fixtures
from tests.vectors.values import from_json, to_json
import sys
import math
from asnkitrt.codecs import utc_time_to_datetime as ut2dt
from asnkitrt.codecs import generalized_time_to_datetime as gt2dt

sys.path.append("tests/files")
sys.path.append("tests/files/3gpp")


def loadb(encoded):
    return json.loads(encoded.decode("utf-8"))


class JerTest(unittest.TestCase):
    maxDiff = None

    def assert_encode_decode_string(self, foo, type_name, decoded, encoded):
        self.assertEqual(loadb(foo.encode(type_name, decoded)), loadb(encoded))
        self.assertEqual(foo.decode(type_name, encoded), decoded)

    def test_real(self):
        foo = fixtures.compile_string("Foo DEFINITIONS ::= BEGIN A ::= REAL END", "jer")

        datas = [
            ("A", 1.0, b"1.0"),
            ("A", -2.0, b"-2.0"),
            ("A", float("inf"), b'"INF"'),
            ("A", float("-inf"), b'"-INF"'),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        self.assertEqual(foo.encode("A", float("nan")), b'"NaN"')
        self.assertTrue(math.isnan(foo.decode("A", b'"NaN"')))

        # Minus zero is a string (X.697 23.2).
        self.assertEqual(foo.encode("A", -0.0), b'"-0"')
        self.assertEqual(math.copysign(1.0, foo.decode("A", b'"-0"')), -1.0)
        self.assertEqual(foo.encode("A", 0.0), b"0.0")

    def test_bit_string(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= BIT STRING "
            "B ::= BIT STRING (SIZE (6)) "
            "END",
            "jer",
        )

        datas = [
            ("A", (b"\x40", 4), b'{"value": "40", "length": 4}'),
            ("A", (b"\xab", 8), b'{"value": "AB", "length": 8}'),
            ("B", (b"\xac", 6), b'"AC"'),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_bit_string_bytes_of_the_bits(self):
        """The hexadecimal digits are those of the bits, with the bits past
        them 0, and with named bits and a size, trailing 0 bits make the
        size (X.697 24.2).

        """

        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= BIT STRING "
            "B ::= BIT STRING (SIZE (6)) "
            "C ::= BIT STRING { a(0), b(1) } (SIZE (4)) "
            "END",
            "jer",
        )

        self.assertEqual(
            json.loads(foo.encode("A", (b"\x4f\xff", 4))), {"value": "40", "length": 4}
        )
        self.assertEqual(foo.encode("B", (b"\xaf", 6)), b'"AC"')
        self.assertEqual(foo.encode("C", (b"\x40", 2)), b'"40"')

        with self.assertRaises(fixtures.EncodeError):
            foo.encode("B", (b"\xac", 5))

    def test_octet_string(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= OCTET STRING END", "jer"
        )

        datas = [("A", b"\x01\x23\x45\x67\x89\xab\xcd\xef", b'"0123456789ABCDEF"')]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_object_identifier(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS ::= BEGIN A ::= OBJECT IDENTIFIER END", "jer"
        )

        datas = [("A", "1.2.3", b'"1.2.3"')]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_external(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= EXTERNAL END", "jer"
        )

        datas = [
            (
                "A",
                {"encoding": ("octet-aligned", b"\x12")},
                b'{"encoding": {"octet-aligned": "12"}}',
            )
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_enumerated(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= ENUMERATED { "
            "  a(1), "
            "  b(3) "
            "} "
            "END",
            "jer",
        )

        datas = [("A", "a", b'"a"'), ("A", "b", b'"b"')]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        # Written as the name also when the values are numbers (X.697 22).
        numeric = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= ENUMERATED { "
            "  a(1), "
            "  b(3) "
            "} "
            "END",
            "jer",
            numeric_enums=True,
        )

        self.assertEqual(numeric.encode("A", 3), b'"b"')
        self.assertEqual(numeric.decode("A", b'"b"'), 3)

        # Encode error.
        with self.assertRaises(fixtures.EncodeError) as cm:
            foo.encode("A", "c")

        self.assertEqual(
            str(cm.exception), "A: Expected enumeration value 'a' or 'b', but got 'c'."
        )

        # Decode error.
        with self.assertRaises(fixtures.DecodeError) as cm:
            foo.decode("A", b'"c"')

        self.assertEqual(str(cm.exception), "A: Expected an enumeration value.")

    def test_sequence(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= SEQUENCE { "
            "  a SEQUENCE OF A OPTIONAL "
            "} "
            "B ::= SEQUENCE { "
            "  a INTEGER DEFAULT 5 "
            "} "
            "C ::= SEQUENCE { "
            "  a INTEGER, "
            "  b INTEGER "
            "} "
            "END",
            "jer",
        )

        datas = [
            ("A", {}, b"{}"),
            ("A", {"a": [{}]}, b'{"a": [{}]}'),
            ("A", {"a": [{"a": []}]}, b'{"a": [{"a": []}]}'),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        # Non-symmetrical encoding and decoding because default values
        # are not encoded, but part of the decoded (given that the
        # root and addition is present).
        self.assertEqual(foo.encode("B", {}), b"{}")
        self.assertEqual(foo.decode("B", b"{}"), {"a": 5})

        # Missing member.
        with self.assertRaises(fixtures.EncodeError) as cm:
            encoded = foo.encode("C", {"a": 1})

        self.assertEqual(
            str(cm.exception), "C: Sequence member 'b' not found in {'a': 1}."
        )

    def test_sequence_of(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS ::= BEGIN A ::= SEQUENCE OF INTEGER END", "jer"
        )

        datas = [("A", [], b"[]"), ("A", [1, 3], b"[1, 3]")]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_set_of(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS ::= BEGIN A ::= SET OF INTEGER END", "jer"
        )

        datas = [("A", [], b"[]"), ("A", [1, 3], b"[1, 3]")]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_choice(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "A ::= CHOICE { "
            "  a BOOLEAN, "
            "  b INTEGER "
            "} "
            "END",
            "jer",
        )

        datas = [("A", ("a", True), b'{"a": true}'), ("A", ("b", 3), b'{"b": 3}')]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        # Encode error.
        with self.assertRaises(fixtures.EncodeError) as cm:
            foo.encode("A", ("c", None))

        self.assertEqual(
            str(cm.exception), "A: Expected choice 'a' or 'b', but got 'c'."
        )

        # Decode error.
        with self.assertRaises(fixtures.DecodeError) as cm:
            foo.decode("A", b'{"c": null}')

        self.assertEqual(
            str(cm.exception), "A: Expected a name of an alternative of the CHOICE."
        )

    def test_utf8_string(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= UTF8String END", "jer"
        )

        datas = [
            ("A", "", b'""'),
            ("A", "bar", b'"bar"'),
            ("A", "a\u1010c", b'"a\xe1\x80\x90c"'),
            ("A", "f → ∝", b'"f \xe2\x86\x92 \xe2\x88\x9d"'),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_universal_string(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= UniversalString END", "jer"
        )

        datas = [
            ("A", "bar", b'"bar"'),
            ("A", "åäö", b"\x22\xc3\xa5\xc3\xa4\xc3\xb6\x22"),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_utc_time(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS ::= BEGIN A ::= UTCTime END", "jer"
        )

        datas = [("A", ut2dt("121001230001Z"), b'"121001230001Z"')]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

    def test_generalized_time(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS ::= BEGIN A ::= GeneralizedTime END", "jer"
        )

        datas = [("A", gt2dt("20001231235959.999"), b'"20001231235959.999"')]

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
                f"Foo DEFINITIONS ::= BEGIN A ::= {type_name} END", "jer"
            )
            to_datetime = ut2dt if type_name == "UTCTime" else gt2dt
            decoded = to_datetime(full)

            self.assertEqual(to_datetime(short), decoded)
            self.assertEqual(foo.encode("A", decoded), f'"{full}"'.encode("ascii"))
            self.assertEqual(foo.decode("A", f'"{short}"'.encode("ascii")), decoded)
            self.assertEqual(
                foo.encode("A", foo.decode("A", f'"{short}"'.encode("ascii"))),
                f'"{full}"'.encode("ascii"),
            )

    def test_any(self):
        """The value of an ANY is that of the type it is (X.697 41), which only
        an ANY DEFINED BY with choices tells.

        """

        foo = fixtures.compile_string("Foo DEFINITIONS ::= BEGIN A ::= ANY END", "jer")

        with self.assertRaises(NotImplementedError) as cm:
            foo.encode("A", b"")

        self.assertEqual(
            str(cm.exception),
            "JER needs the type of the value of an ANY or an open type.",
        )

        with self.assertRaises(NotImplementedError) as cm:
            foo.decode("A", b'""')

        self.assertEqual(
            str(cm.exception),
            "JER needs the type of the value of an ANY or an open type.",
        )

        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= "
            "BEGIN "
            "Fie ::= SEQUENCE { bar INTEGER, fum ANY DEFINED BY bar } "
            "END",
            "jer",
            any_defined_by_choices={("Foo", "Fie", "fum"): {0: "NULL", 1: "INTEGER"}},
        )

        datas = [
            ("Fie", {"bar": 0, "fum": None}, b'{"bar":0,"fum":null}'),
            ("Fie", {"bar": 1, "fum": 5}, b'{"bar":1,"fum":5}'),
        ]

        for type_name, decoded, encoded in datas:
            self.assert_encode_decode_string(foo, type_name, decoded, encoded)

        with self.assertRaises(fixtures.EncodeError) as cm:
            foo.encode("Fie", {"bar": 2, "fum": 5})

        self.assertEqual(str(cm.exception), "Fie.fum: Bad AnyDefinedBy choice 2.")

    def test_foo(self):
        foo = fixtures.compile_files(["tests/files/foo.asn"], "jer")

        self.assertEqual(len(foo.types), 2)
        self.assertTrue(foo.types["Question"] is not None)
        self.assertTrue(foo.types["Answer"] is not None)
        self.assertEqual(len(foo.modules), 1)
        self.assertTrue(foo.modules["Foo"] is not None)

        # Question.
        decoded_message = {"id": 1, "question": "Is 1+1=3?"}
        encoded_message = b'{"id":1,"question":"Is 1+1=3?"}'

        encoded = foo.encode("Question", decoded_message)
        self.assertEqual(loadb(encoded), loadb(encoded_message))
        decoded = foo.decode("Question", encoded)
        self.assertEqual(decoded, decoded_message)

        # Answer.
        decoded_message = {"id": 1, "answer": False}
        encoded_message = b'{"id":1,"answer":false}'

        encoded = foo.encode("Answer", decoded_message)
        self.assertEqual(loadb(encoded), loadb(encoded_message))
        decoded = foo.decode("Answer", encoded)
        self.assertEqual(decoded, decoded_message)

    def test_decode_length(self):
        foo = fixtures.compile_files("tests/files/foo.asn", "jer")

        with self.assertRaises(fixtures.DecodeError) as cm:
            foo.decode_length(b"")

        self.assertEqual(
            str(cm.exception), "Decode length is not supported for this codec."
        )

    def test_rrc_8_6_0(self):
        rrc = fixtures.compile_files("tests/files/3gpp/rrc_8_6_0.asn", "jer")

        # Message 1.
        decoded_message = {
            "message": (
                "c1",
                (
                    "paging",
                    {"systemInfoModification": "true", "nonCriticalExtension": {}},
                ),
            )
        }

        encoded_message = (
            b'{"message":{"c1":{"paging":{"systemInfoModification":"true","'
            b'nonCriticalExtension":{}}}}}'
        )

        encoded = rrc.encode("PCCH-Message", decoded_message)
        self.assertEqual(loadb(encoded), loadb(encoded_message))
        decoded = rrc.decode("PCCH-Message", encoded)
        self.assertEqual(decoded, decoded_message)

        # Message 2.
        decoded_message = {
            "message": {
                "dl-Bandwidth": "n6",
                "phich-Config": {"phich-Duration": "normal", "phich-Resource": "half"},
                "systemFrameNumber": (b"\x12", 8),
                "spare": (b"\x34\x40", 10),
            }
        }

        encoded_message = (
            b'{"message":{"dl-Bandwidth":"n6","phich-Config":{"phich-Duration'
            b'":"normal","phich-Resource":"half"},"spare":"3440","'
            b'systemFrameNumber":"12"}}'
        )

        encoded = rrc.encode("BCCH-BCH-Message", decoded_message)
        self.assertEqual(loadb(encoded), loadb(encoded_message))
        decoded = rrc.decode("BCCH-BCH-Message", encoded)
        self.assertEqual(decoded, decoded_message)

        # Message 3.
        decoded_message = {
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

        encoded_message = (
            b'{"message":{"c1":{"systemInformation":{"criticalExtensions":{"sy'
            b'stemInformation-r8":{"sib-TypeAndInfo":[{"sib2":{"ac-BarringInfo'
            b'":{"ac-BarringForEmergency":true,"ac-BarringForMO-Data":{"ac-Bar'
            b'ringFactor":"p95","ac-BarringForSpecialAC":"F0","ac-BarringTime"'
            b':"s128"}},"freqInfo":{"additionalSpectrumEmission":3},"radioReso'
            b'urceConfigCommon":{"bcch-Config":{"modificationPeriodCoeff":"n2"'
            b'},"pcch-Config":{"defaultPagingCycle":"rf256","nB":"twoT"},"pdsc'
            b'h-ConfigCommon":{"p-b":2,"referenceSignalPower":-60},"prach-Conf'
            b'ig":{"prach-ConfigInfo":{"highSpeedFlag":false,"prach-ConfigInde'
            b'x":33,"prach-FreqOffset":64,"zeroCorrelationZoneConfig":10},"roo'
            b'tSequenceIndex":836},"pucch-ConfigCommon":{"deltaPUCCH-Shift":"d'
            b's1","n1PUCCH-AN":2047,"nCS-AN":4,"nRB-CQI":98},"pusch-ConfigComm'
            b'on":{"pusch-ConfigBasic":{"enable64QAM":false,"hoppingMode":"int'
            b'erSubFrame","n-SB":1,"pusch-HoppingOffset":10},"ul-ReferenceSign'
            b'alsPUSCH":{"cyclicShift":5,"groupAssignmentPUSCH":22,"groupHoppi'
            b'ngEnabled":true,"sequenceHoppingEnabled":false}},"rach-ConfigCom'
            b'mon":{"maxHARQ-Msg3Tx":8,"powerRampingParameters":{"powerRamping'
            b'Step":"dB0","preambleInitialReceivedTargetPower":"dBm-102"},"pre'
            b'ambleInfo":{"numberOfRA-Preambles":"n24","preamblesGroupAConfig"'
            b':{"messagePowerOffsetGroupB":"minusinfinity","messageSizeGroupA"'
            b':"b144","sizeOfRA-PreamblesGroupA":"n28"}},"ra-SupervisionInfo":'
            b'{"mac-ContentionResolutionTimer":"sf48","preambleTransMax":"n8",'
            b'"ra-ResponseWindowSize":"sf6"}},"soundingRS-UL-ConfigCommon":{"s'
            b'etup":{"ackNackSRS-SimultaneousTransmission":true,"srs-Bandwidth'
            b'Config":"bw0","srs-SubframeConfig":"sc4"}},"ul-CyclicPrefixLengt'
            b'h":"len1","uplinkPowerControlCommon":{"alpha":"al0","deltaFList-'
            b'PUCCH":{"deltaF-PUCCH-Format1":"deltaF-2","deltaF-PUCCH-Format1b'
            b'":"deltaF1","deltaF-PUCCH-Format2":"deltaF0","deltaF-PUCCH-Forma'
            b't2a":"deltaF-2","deltaF-PUCCH-Format2b":"deltaF0"},"deltaPreambl'
            b'eMsg3":-1,"p0-NominalPUCCH":-127,"p0-NominalPUSCH":-126}},"timeA'
            b'lignmentTimerCommon":"sf500","ue-TimersAndConstants":{"n310":"n2'
            b'","n311":"n2","t300":"ms100","t301":"ms200","t310":"ms50","t311"'
            b':"ms30000"}}},{"sib3":{"cellReselectionInfoCommon":{"q-Hyst":"dB'
            b'0","speedStateReselectionPars":{"mobilityStateParameters":{"n-Ce'
            b'llChangeHigh":16,"n-CellChangeMedium":1,"t-Evaluation":"s180","t'
            b'-HystNormal":"s180"},"q-HystSF":{"sf-High":"dB-4","sf-Medium":"d'
            b'B-6"}}},"cellReselectionServingFreqInfo":{"cellReselectionPriori'
            b'ty":3,"threshServingLow":7},"intraFreqCellReselectionInfo":{"nei'
            b'ghCellConfig":"80","presenceAntennaPort1":false,"q-RxLevMin":-33'
            b',"s-IntraSearch":0,"t-ReselectionEUTRA":4}}},{"sib4":{}},{"sib5"'
            b':{"interFreqCarrierFreqList":[{"allowedMeasBandwidth":"mbw6","dl'
            b'-CarrierFreq":1,"neighCellConfig":"00","presenceAntennaPort1":tr'
            b'ue,"q-OffsetFreq":"dB0","q-RxLevMin":-45,"t-ReselectionEUTRA":0,'
            b'"threshX-High":31,"threshX-Low":29}]}},{"sib6":{"t-ReselectionUT'
            b'RA":3}},{"sib7":{"t-ReselectionGERAN":3}},{"sib8":{"parameters1X'
            b'RTT":{"longCodeState1XRTT":"012345678900"}}},{"sib9":{"hnb-Name"'
            b':"34"}},{"sib10":{"messageIdentifier":"2334","serialNumber":"123'
            b'4","warningType":"3212"}},{"sib11":{"messageIdentifier":"6788","'
            b'serialNumber":"5435","warningMessageSegment":"12","warningMessag'
            b'eSegmentNumber":19,"warningMessageSegmentType":"notLastSegment"}'
            b"}]}}}}}}"
        )

        encoded = rrc.encode("BCCH-DL-SCH-Message", decoded_message)
        self.assertEqual(loadb(encoded), loadb(encoded_message))
        decoded = rrc.decode("BCCH-DL-SCH-Message", encoded)
        self.assertEqual(decoded, decoded_message)

    def test_all_types(self):
        foo = fixtures.compile_files("tests/files/all_types.asn", "jer")

        datas = [
            ("Boolean", True, b"true"),
            ("Integer", 127, b"127"),
            ("Integer", 0, b"0"),
            ("Integer", -128, b"-128"),
            ("Octetstring", b"\x00", b'"00"'),
            ("Null", None, b"null"),
            ("Utf8string", "foo", b'"foo"'),
            ("Sequence", {}, b"{}"),
            ("Sequence2", {"a": 1}, b'{"a":1}'),
            ("Set", {}, b"{}"),
            ("Set2", {"a": 2}, b'{"a":2}'),
            ("Numericstring", "123", b'"123"'),
            ("Printablestring", "foo", b'"foo"'),
            ("Ia5string", "bar", b'"bar"'),
            ("Universalstring", "bar", b'"bar"'),
            ("Visiblestring", "bar", b'"bar"'),
            ("Generalstring", "bar", b'"bar"'),
            ("Bmpstring", "bar", b'"bar"'),
            ("Graphicstring", "bar", b'"bar"'),
            ("Teletexstring", "fum", b'"fum"'),
        ]

        for type_name, decoded, encoded in datas:
            self.assertEqual(foo.encode(type_name, decoded), encoded)
            self.assertEqual(foo.decode(type_name, encoded), decoded)

        decoded_message = (b"\x80", 1)
        encoded_message = b'{"value":"80","length":1}'

        self.assertEqual(
            loadb(foo.encode("Bitstring", decoded_message)), loadb(encoded_message)
        )
        self.assertEqual(foo.decode("Bitstring", encoded_message), decoded_message)

    def test_repr_all_types(self):
        foo = fixtures.compile_files("tests/files/all_types.asn", "jer")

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
            repr(foo.types["Graphicstring"]), "GraphicString(Graphicstring)"
        )
        self.assertEqual(
            repr(foo.types["Teletexstring"]), "TeletexString(Teletexstring)"
        )
        self.assertEqual(repr(foo.types["Utctime"]), "UTCTime(Utctime)")
        self.assertEqual(
            repr(foo.types["SequenceOf"]), "SequenceOf(SequenceOf, Integer())"
        )
        self.assertEqual(repr(foo.types["SetOf"]), "SetOf(SetOf, Integer())")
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
        foo = fixtures.compile_files("tests/files/all_types_automatic_tags.asn", "jer")

        datas = [("Sequence3", {"a": 1, "c": 2, "d": True}, b'{"a":1,"c":2,"d":true}')]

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
            "jer",
        )
        a = {
            "a": 1,
            "b": [True, False],
            "c": {},
            "d": 'x{"y": [1, 2]}, \\ \u00e9',
            "e": ("y", []),
        }
        # A string is left as it is, and an empty {} and [] too.
        datas = [
            (
                "A",
                a,
                0,
                b'{\n"a": 1,\n"b": [\ntrue,\nfalse\n],\n"c": {},\n'
                b'"d": "x{\\"y\\": [1, 2]}, \\\\ \\u00e9",\n"e": {\n"y": []\n}\n}',
            ),
            (
                "A",
                a,
                2,
                b'{\n  "a": 1,\n  "b": [\n    true,\n    false\n  ],\n  "c": {},\n'
                b'  "d": "x{\\"y\\": [1, 2]}, \\\\ \\u00e9",\n'
                b'  "e": {\n    "y": []\n  }\n}',
            ),
            ("B", 5, 2, b"5"),
            ("C", [], 2, b"[]"),
            ("C", [1, 2], 3, b"[\n   1,\n   2\n]"),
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
            "jer",
        )

        datas = [
            (
                "A",
                {"a": {"b": True, "c": 5}},
                [
                    b"{",
                    b'    "a": {',
                    b'        "c": 5,',
                    b'        "c": 5, ',
                    b'        "b": true,',
                    b'        "b": true, ',
                    b'        "c": 5',
                    b'        "b": true',
                    b"    }",
                    b"}",
                ],
            )
        ]

        for type_name, decoded, encoded_lines in datas:
            encoded = foo.encode(type_name, decoded, indent=4)

            for line in encoded.splitlines():
                self.assertIn(line, encoded_lines)

    def test_not_support_decode_with_length(self):
        foo = fixtures.compile_string(
            "Foo DEFINITIONS AUTOMATIC TAGS ::= BEGIN A ::= OCTET STRING END", "jer"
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
            "jer",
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


def load_jer_decoding(lenient=False):
    return asnkitrt.runtime.load(read_file("jer_decoding.asni"), "jer", lenient=lenient)


class JerDecodingTest(unittest.TestCase):
    """What a decoder makes of JSON given as the types of
    tests/files/jer_decoding.asn, and what it rejects, as
    tests/files/jer_decoding.json says, worked out of X.697.

    """

    maxDiff = None
    CASES = json.loads(read_file("jer_decoding.json"))

    def test_the_file_is_what_the_compiler_makes(self):
        compiled = asnkitrt.syntax.from_asni(
            fixtures.compile_files_to_asni("tests/files/jer_decoding.asn")
        )

        self.assertEqual(
            asnkitrt.syntax.from_asni(read_file("jer_decoding.asni")).modules,
            compiled.modules,
        )

    def test_decodes(self):
        specs = {False: load_jer_decoding(), True: load_jer_decoding(lenient=True)}

        for case in self.CASES["decodes"]:
            with self.subTest(type=case["type"], jer=case["jer"]):
                spec = specs[case.get("lenient", False)]
                decoded = spec.decode(case["type"], case["jer"].encode("utf-8"))

                # 0.0 == -0.0 in Python, so the values are compared as
                # they are written, with the sign of a zero.
                self.assertEqual(to_json(decoded), case["value"])
                self.assertEqual(from_json(case["value"]), decoded)

                if "reencoded" in case:
                    self.assertEqual(
                        spec.encode(case["type"], decoded),
                        case["reencoded"].encode("utf-8"),
                    )

    def test_errors(self):
        """Each error tells where it is, in the value and in the data, and
        what is wrong.

        """

        specs = {False: load_jer_decoding(), True: load_jer_decoding(lenient=True)}

        for case in self.CASES["errors"]:
            with self.subTest(type=case["type"], jer=case["jer"]):
                spec = specs[case.get("lenient", False)]

                with self.assertRaises(asnkitrt.DecodeError) as cm:
                    spec.decode(case["type"], case["jer"].encode("utf-8"))

                self.assertEqual(cm.exception.location_str, case["location"])
                self.assertEqual(cm.exception.message, case["message"])
                self.assertEqual(cm.exception.offset, case["offset"])
                self.assertEqual(
                    str(cm.exception), case["location"] + ": " + case["message"]
                )

    def test_a_real_is_written_as_it_was(self):
        """The special values, of a type that has them, are the strings of
        X.697 23.2, and the digits those of `repr()`.

        """

        spec = load_jer_decoding()

        for value, written in [
            (float("inf"), b'{"r":"INF"}'),
            (float("-inf"), b'{"r":"-INF"}'),
            (float("nan"), b'{"r":"NaN"}'),
            (-0.0, b'{"r":"-0"}'),
            (0.0, b'{"r":0.0}'),
            (0.1, b'{"r":0.1}'),
            (40.0, b'{"r":40.0}'),
            (5e-324, b'{"r":5e-324}'),
            (1.5e16, b'{"r":1.5e+16}'),
            (1e-7, b'{"r":1e-07}'),
            (1.7976931348623157e308, b'{"r":1.7976931348623157e+308}'),
        ]:
            with self.subTest(value=value):
                self.assertEqual(spec.encode("R", {"r": value}), written)

    def test_a_real_given_as_an_integer_is_written_as_one(self):
        """An integer given to the encoder as a REAL is written as an
        integer, and a REAL decoded is a float, written with a fraction.

        """

        spec = load_jer_decoding()

        # Integers that are bigints in JavaScript, of which the runtime for
        # WebAssembly writes a REAL as an integer too: a number there is
        # always a float. The tests of the runtimes for Rust and the JVM
        # have 40. One a float holds only to the nearest one is written as
        # it is, and the decoder reads the nearest one.
        self.assertEqual(spec.encode("R", {"r": 2**60}), b'{"r":1152921504606846976}')
        self.assertEqual(
            spec.encode("R", {"r": 2**60 + 1}), b'{"r":1152921504606846977}'
        )
        self.assertEqual(spec.encode("R", {"r": 40.0}), b'{"r":40.0}')

        # One a float does not hold is not a REAL here.
        for value in [10**400, -(10**400), 2**1024 - 2**970]:
            with self.subTest(value=value):
                with self.assertRaises(asnkitrt.EncodeError) as cm:
                    spec.encode("R", {"r": value})

                self.assertEqual(
                    str(cm.exception), "R.r: The integer is too large for a REAL."
                )

        self.assertEqual(
            spec.encode("R", {"r": 2**1024 - 2**970 - 1}),
            b'{"r":' + str(2**1024 - 2**970 - 1).encode() + b"}",
        )
        self.assertEqual(spec.decode("R", b'{"r":40}'), {"r": 40.0})
        self.assertIsInstance(spec.decode("R", b'{"r":40}')["r"], float)


class JerOffsetsTest(unittest.TestCase):
    """The offset of an error, in bytes of the UTF-8 of the data, as the
    runtimes for Rust and the JVM have it.

    """

    def decode_error(self, spec, name, data):
        with self.assertRaises(asnkitrt.DecodeError) as cm:
            spec.decode(name, data)

        return cm.exception

    def test_a_member_the_type_does_not_have(self):
        error = self.decode_error(load_jer_decoding(), "S", b'{"a":1,"zzz":2}')

        self.assertEqual(error.offset, 7)
        self.assertEqual(str(error), "S.zzz: The type has no member of this name.")

    def test_an_offset_is_in_bytes(self):
        spec = load_jer_decoding()
        text = '{"\u00e9":"\u00fc", "a":"x"}'
        data = text.encode("utf-8")

        for given in [data, bytearray(data)]:
            with self.subTest(given=type(given)):
                error = self.decode_error(spec, "SX", given)

                self.assertEqual(error.offset, data.index(b'"x"'))
                self.assertEqual(error.offset, len(text.encode("utf-8")) - 4)
                self.assertNotEqual(error.offset, text.index('"x"'))

    def test_data_that_is_not_utf8(self):
        spec = load_jer_decoding()

        for data, offset in [
            (b'{"a":\xff}', 5),
            (b'{"a":"\xc3"}', 6),
            (b'{"\xc3\xa9":"\xed\xa0\x80"}', 7),
            (b'{"a":"\xe2\x82', 6),
        ]:
            with self.subTest(data=data):
                error = self.decode_error(spec, "S", data)

                self.assertEqual(str(error), "S: Expected UTF-8.")
                self.assertEqual(error.offset, offset)

    def test_an_error_late_in_large_data(self):
        spec = load_jer_decoding()
        items = ",".join(str(number) for number in range(10000))
        data = "[{}, true]".format(items).encode("utf-8")
        error = self.decode_error(spec, "L", data)

        self.assertEqual(str(error), "L[10000]: Expected a JSON integer.")
        self.assertEqual(error.offset, data.index(b"true"))

    def test_lenient_decoding(self):
        spec = load_jer_decoding(lenient=True)

        self.assertEqual(spec.decode("S", b'{"a":1,"zzz":2}'), {"a": 1})

        error = self.decode_error(spec, "S", b'{"zzz":[1, {}], "a":true}')

        self.assertEqual(str(error), "S.a: Expected a JSON integer.")
        self.assertEqual(error.offset, 20)

    def test_errors_of_json(self):
        """An error is where the JSON is found not to be JSON, and at the
        end of the data if it ends too soon, as the runtime for Rust tells.

        """

        from asnkitrt.codecs import jer

        for text, message, offset in [
            ("", "Expected a JSON value.", 0),
            ('{"p":1,', "Expected a name in a JSON object.", 7),
            ('{"p":1', "Expected , or } in a JSON object.", 6),
            ('{"p" 1}', "Expected : in a JSON object.", 5),
            ("[1 2]", "Expected , or ] in a JSON array.", 3),
            ('{"\u00e9":x}', "Expected a JSON value.", 6),
            ('"abc', "A JSON string is not ended.", 4),
            ('"a\\', "A JSON string is not ended.", 3),
            ('"a\\qb"', "Bad escape in a JSON string.", 3),
            ('"a\\u12x4"', "Bad \\u escape in a JSON string.", 4),
            ('"a\\ud800b"', "A lone surrogate in a JSON string.", 2),
            ('"a\\ud800\\u0041"', "A lone surrogate in a JSON string.", 2),
            ('"a\\udc00"', "A lone surrogate in a JSON string.", 2),
            ('"a\x01"', "A control character in a JSON string.", 2),
            ("[1,-x]", "Bad JSON number.", 3),
            ("1.e5", "Bad JSON number.", 0),
            ("NaN", "Expected a JSON value.", 0),
            ("[-Infinity]", "Expected a JSON value.", 1),
            ("{} x", "Data after the JSON value.", 3),
            ("[" * 129 + " [", "The JSON is nested too deeply.", 130),
        ]:
            with self.subTest(text=text):
                with self.assertRaises(asnkitrt.DecodeError) as cm:
                    jer.parse(text.encode("utf-8"))

                self.assertEqual(cm.exception.message, message)
                self.assertEqual(cm.exception.offset, offset)

        self.assertEqual(
            jer.parse(b' {"a" : [1, "\\ud83d\\ude00", {"b": null}], "c": -0.5e1}'),
            (1, {"a": [1, "\U0001f600", {"b": None}], "c": -5.0}),
        )

    def test_the_first_name_given_twice(self):
        """The first name, in the order they are given in, that is given
        before.

        """

        spec = load_jer_decoding()

        for count in [3, 40]:
            text = "{" + "".join('"m{}":0,'.format(index) for index in range(count))
            text += '"m2":0,"m1":0}'
            error = self.decode_error(spec, "S", text.encode("utf-8"))

            self.assertEqual(
                str(error), "S.m2: The name is given more than once in the object."
            )
            self.assertEqual(error.offset, text.rindex('"m2"'))


def load_jer_instructions(lenient=False):
    return asnkitrt.runtime.load(
        read_file("jer_instructions.asni"), "jer", lenient=lenient
    )


class JerInstructionsTest(unittest.TestCase):
    """What a decoder makes of JSON given as the types of
    tests/files/jer_instructions.asn, which have the JER encoding
    instructions of X.697, what it rejects, and what an encoder rejects,
    as tests/files/jer_instructions.json says, worked out of X.697.

    """

    maxDiff = None
    CASES = json.loads(read_file("jer_instructions.json"))

    def test_the_file_is_what_the_compiler_makes(self):
        compiled = asnkitrt.syntax.from_asni(
            fixtures.compile_files_to_asni("tests/files/jer_instructions.asn")
        )
        data = read_file("jer_instructions.asni")

        self.assertEqual(asnkitrt.syntax.from_asni(data).modules, compiled.modules)
        # Of version 3.0, as it has JER encoding instructions.
        self.assertEqual(data[4:6], b"\x03\x00")

    def test_decodes(self):
        specs = {
            False: load_jer_instructions(),
            True: load_jer_instructions(lenient=True),
        }

        for case in self.CASES["decodes"]:
            with self.subTest(type=case["type"], jer=case["jer"]):
                spec = specs[case.get("lenient", False)]
                decoded = spec.decode(case["type"], case["jer"].encode("utf-8"))

                self.assertEqual(to_json(decoded), case["value"])
                self.assertEqual(from_json(case["value"]), decoded)

                if "reencoded" in case:
                    self.assertEqual(
                        spec.encode(case["type"], decoded),
                        case["reencoded"].encode("utf-8"),
                    )

    def test_errors(self):
        """Each error tells where it is, in the value and in the data, and
        what is wrong.

        """

        specs = {
            False: load_jer_instructions(),
            True: load_jer_instructions(lenient=True),
        }

        for case in self.CASES["errors"]:
            with self.subTest(type=case["type"], jer=case["jer"]):
                spec = specs[case.get("lenient", False)]

                with self.assertRaises(asnkitrt.DecodeError) as cm:
                    spec.decode(case["type"], case["jer"].encode("utf-8"))

                self.assertEqual(cm.exception.location_str, case["location"])
                self.assertEqual(cm.exception.message, case["message"])
                self.assertEqual(cm.exception.offset, case["offset"])
                self.assertEqual(
                    str(cm.exception), case["location"] + ": " + case["message"]
                )

    def test_encode_errors(self):
        """A value JER does not write is an error where it is. The types of
        the values are not checked first, as the type checker would reject
        the alternative of a later version before the codec does.

        """

        spec = load_jer_instructions()

        for case in self.CASES["encode_errors"]:
            with self.subTest(type=case["type"], value=case["value"]):
                with self.assertRaises(asnkitrt.EncodeError) as cm:
                    spec.encode(
                        case["type"], from_json(case["value"]), check_types=False
                    )

                self.assertEqual(cm.exception.location_str, case["location"])
                self.assertEqual(cm.exception.message, case["message"])

    def test_only_jer_refuses_a_special_value_of_a_real_that_is_a_number_only(self):
        """JER writes minus zero, the infinities and NaN of a REAL as strings
        (X.697 23.2), which a decoder takes as the alternative of a CHOICE
        with UNWRAPPED written as a string, and so refuses them of a REAL
        that its JER-visible constraints make a number only, alone, through
        a reference to its type and nested. The other codecs have no such
        clash, and write the same values.

        """

        values = [
            ("JsonValue", ("number", -0.0), "JsonValue.number"),
            ("Measure", ("number", float("-inf")), "Measure.number"),
            (
                "JsonValue",
                ("array", [("number", 1.5), ("number", float("inf"))]),
                "JsonValue.array[1].number",
            ),
        ]
        spec = load_jer_instructions()

        for name, value, location in values:
            with self.subTest(name=name, value=value):
                with self.assertRaises(asnkitrt.EncodeError) as cm:
                    spec.encode(name, value)

                self.assertEqual(cm.exception.location_str, location)
                self.assertIn("UNWRAPPED CHOICE is not", cm.exception.message)

        for codec in ["ber", "der", "oer", "per", "uper", "xer"]:
            other = asnkitrt.runtime.load(read_file("jer_instructions.asni"), codec)

            for name, value, _ in values:
                with self.subTest(codec=codec, name=name, value=value):
                    decoded = other.decode(name, other.encode(name, value))

                    # With the sign of a zero.
                    self.assertEqual(to_json(decoded), to_json(value))

        # An item of XER of the array of a CHOICE that refers to itself is
        # the element of its alternative (X.680 26.5, 26.8, Table 5).
        xer = asnkitrt.runtime.load(read_file("jer_instructions.asni"), "xer")

        self.assertEqual(
            xer.encode("JsonValue", values[2][1]),
            b"<JsonValue><array><number>1.5E0</number>"
            b"<number><PLUS-INFINITY /></number></array></JsonValue>",
        )

        # GSER, which is encoded only, has no minus zero, as before.
        gser = asnkitrt.runtime.load(read_file("jer_instructions.asni"), "gser")

        self.assertEqual(
            gser.encode("Measure", ("number", float("-inf"))),
            b"measure Measure ::= number : MINUS-INFINITY",
        )
        self.assertEqual(
            gser.encode("JsonValue", ("number", -0.0)),
            b"jsonvalue JsonValue ::= number : 0",
        )

    def test_lenient(self):
        """Told to be lenient, the decoder takes an alternative of a CHOICE
        with UNWRAPPED of which the object has other members too, if it is
        the only one of which it has all those that must be there, and
        leaves out what is after the members of an array.

        """

        strict = load_jer_instructions()
        lenient = load_jer_instructions(lenient=True)

        self.assertEqual(
            strict.decode("Shape", b'{"radius":1,"width":2}'), (None, None)
        )
        self.assertEqual(
            lenient.decode("Shape", b'{"radius":1,"width":2}'),
            ("circle", {"radius": 1}),
        )

        with self.assertRaises(asnkitrt.DecodeError) as cm:
            strict.decode("Figure", b'{"radius":1,"extra":2}')

        self.assertEqual(
            str(cm.exception),
            "Figure: Expected the members of an alternative of the CHOICE.",
        )
        self.assertEqual(
            lenient.decode("Figure", b'{"radius":1,"extra":2}'),
            ("circle", {"radius": 1}),
        )
        self.assertEqual(
            lenient.decode("Pair", b"[null,true,3]"), {"a": None, "b": True}
        )

        with self.assertRaises(asnkitrt.DecodeError) as cm:
            strict.decode("Pair", b"[null,true,3]")

        self.assertEqual(cm.exception.offset, 11)

    def test_json_value(self):
        """Any JSON value, as a CHOICE with UNWRAPPED of which a SET OF
        pairs with OBJECT is an object, written as plain JSON, from values
        given in Python.

        """

        spec = load_jer_instructions()

        def number(value):
            return ("number", value)

        # A number is given as a float, as a REAL is, and is written with
        # a fraction: the runtime for the web, which the vectors recorded
        # of this test are held to, has no integer that is not a float.
        for value, encoded in [
            (("null", None), b"null"),
            (("boolean", False), b"false"),
            (number(1.5), b"1.5"),
            (number(-2.0), b"-2.0"),
            (("string", "a\u00e9"), b'"a\\u00e9"'),
            (("array", []), b"[]"),
            (("object", []), b"{}"),
            (
                ("array", [number(1.0), ("string", "x"), ("null", None)]),
                b'[1.0,"x",null]',
            ),
            (
                (
                    "object",
                    [
                        {"key": "a", "value": ("boolean", True)},
                        {
                            "key": "b",
                            "value": (
                                "object",
                                [{"key": "c", "value": ("array", [number(0.25)])}],
                            ),
                        },
                    ],
                ),
                b'{"a":true,"b":{"c":[0.25]}}',
            ),
        ]:
            with self.subTest(value=value):
                self.assertEqual(spec.encode("JsonValue", value), encoded)
                self.assertEqual(spec.decode("JsonValue", encoded), value)

        # A number with no fraction is decoded as a float too.
        self.assertEqual(spec.decode("JsonValue", b"-2"), number(-2.0))
        self.assertEqual(
            spec.decode("JsonValue", b'[1,"x",null]'),
            ("array", [number(1.0), ("string", "x"), ("null", None)]),
        )

        self.assertEqual(
            spec.decode("JsonValue", b'{"k":[true,{"n":null}]}'),
            (
                "object",
                [
                    {
                        "key": "k",
                        "value": (
                            "array",
                            [
                                ("boolean", True),
                                ("object", [{"key": "n", "value": ("null", None)}]),
                            ],
                        ),
                    }
                ],
            ),
        )

        # Indented too.
        self.assertEqual(
            spec.encode(
                "JsonValue",
                ("object", [{"key": "a", "value": ("array", [number(1.0)])}]),
                indent=2,
            ),
            b'{\n  "a": [\n    1.0\n  ]\n}',
        )

        # An object has each name once.
        with self.assertRaises(asnkitrt.EncodeError) as cm:
            spec.encode(
                "JsonValue",
                (
                    "object",
                    [
                        {"key": "a", "value": ("null", None)},
                        {"key": "a", "value": ("null", None)},
                    ],
                ),
            )

        self.assertEqual(
            str(cm.exception),
            "JsonValue.object[1]: The name is given by more than one item of the SET OF.",
        )

        # Where an error is, in an object in an array.
        with self.assertRaises(asnkitrt.DecodeError) as cm:
            spec.decode("JsonValue", b'[1, {"a": NaN}]')

        self.assertEqual(cm.exception.offset, 10)

    def test_a_reference_has_the_instructions_of_its_type(self):
        """A reference without instructions of its own has those of the
        type it refers to, and one with them those alone, as NOT UNWRAPPED
        and NOT TEXT leave none. NAME is that of a member only.

        """

        spec = load_jer_instructions()
        value = ("circle", {"radius": 2})

        self.assertEqual(spec.encode("Shape", value), b'{"radius":2}')
        self.assertEqual(spec.encode("Wrapped", value), b'{"circle":{"radius":2}}')
        self.assertEqual(
            spec.encode("Holder", {"shape": value}), b'{"shape":{"radius":2}}'
        )
        self.assertEqual(spec.encode("Color", "red"), b'"Rouge"')
        self.assertEqual(spec.encode("Untexted", "red"), b'"red"')
        self.assertEqual(spec.encode("Data", b"\x00\xff"), b'"AP8="')
        self.assertEqual(
            spec.encode("Bytes", {"hex": b"\x0a", "base64": b"\x0a"}),
            b'{"hex":"0A","base64":"Cg=="}',
        )

    def test_numeric_enums(self):
        """TEXT is what an item is written as, given as its number too."""

        spec = asnkitrt.runtime.load(
            read_file("jer_instructions.asni"), "jer", numeric_enums=True
        )

        self.assertEqual(spec.encode("Color", 1), b'"LightGreen"')
        self.assertEqual(spec.decode("Color", b'"DarkBlue"'), 2)
        self.assertEqual(
            spec.decode("Keyed", b'{"Rouge":true}'), [{"key": 0, "value": True}]
        )


if __name__ == "__main__":
    unittest.main()
