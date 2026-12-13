# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: Apache-2.0

"""A value as deep as may be takes little of the stack of a thread and
of the recursion limit of Python, which the runtime leaves as it is,
and a value nested too deeply is refused in threads at once. They are
not vectors: see `tests/test_depth.py` for those.

"""

import contextlib
import json
import os
import subprocess
import sys
import threading
import unittest

import asnkitrt
from asnkitrt.codecs import depth
from tests.test_depth import BINARY_CODECS, CODECS, arrays, deeper, load, nodes

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))

FAR = 10_000

# How many frames of Python below a call a value as deep as may be takes
# at most, by codec, as the README of asnkitrt tells.
FRAMES = {"ber": 920, "der": 920}
OTHER_FRAMES = 660

# XER of a JsonValue of 64 arrays, the last empty, with each item named
# as the items were written before, which XER takes if lenient.
OLD_XER = (
    b"<JsonValue>"
    + b"<array><JsonValue>" * 63
    + b"<array/>"
    + b"</JsonValue></array>" * 63
    + b"</JsonValue>"
)

# Each case in a thread of a stack of 256 KiB, in a process of its own,
# so that a crash, as of the stack overrun, fails the test and not the
# runner. The specifications are loaded and the data made outside of
# the thread, with specifications of their own, so that what the thread
# does is all done in it.
SMALL_STACK = """
import json
import sys
import threading

from tests.test_depth import arrays, load
from tests.test_depth_stack import OLD_XER

try:
    threading.stack_size(256 * 1024)
except (ValueError, RuntimeError):
    print(json.dumps(None))
    sys.exit()

VALUES = [arrays(63), arrays(64, None)]
cases = []

for codec, operation in json.loads(sys.argv[1]):
    lenient = operation == "decode_old"
    datas = [load(codec).encode("JsonValue", value) for value in VALUES]

    if lenient:
        datas = [OLD_XER]

    cases.append((codec, operation, load(codec, lenient=lenient), datas))

results = []


def run():
    for codec, operation, spec, datas in cases:
        try:
            for value, data in zip(VALUES[-len(datas):], datas):
                if operation == "encode":
                    assert spec.encode("JsonValue", value) == data
                elif operation in ("decode", "decode_old"):
                    assert spec.decode("JsonValue", data) == value
                elif operation == "check_types":
                    spec.types["JsonValue"].check_types(value)
                elif operation == "check_constraints":
                    spec.types["JsonValue"].check_constraints(value)

            results.append([codec, operation, "ok"])
        except BaseException as error:
            results.append([codec, operation, repr(error)])


thread = threading.Thread(target=run)
thread.start()
thread.join()
print(json.dumps(results))
"""


def frames():
    """How many frames of Python there are above the caller."""

    frame = sys._getframe(1)
    count = 0

    while frame is not None:
        count += 1
        frame = frame.f_back

    return count


@contextlib.contextmanager
def recursion_limit(limit):
    before = sys.getrecursionlimit()
    sys.setrecursionlimit(limit)

    try:
        yield
    finally:
        sys.setrecursionlimit(before)


class DepthStackTest(unittest.TestCase):
    maxDiff = None

    def test_a_small_stack(self):
        """A value as deep as may be is encoded and decoded in a thread of
        a stack of 256 KiB, as it was before values were limited.

        """

        cases = [
            [codec, operation]
            for codec in ["ber", "per", "jer", "xer"]
            for operation in ["encode", "decode"]
        ]
        cases += [
            ["xer", "decode_old"],
            ["ber", "check_types"],
            ["ber", "check_constraints"],
        ]
        result = subprocess.run(
            [sys.executable, "-c", SMALL_STACK, json.dumps(cases)],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )

        self.assertEqual(result.returncode, 0, result.stderr)
        results = json.loads(result.stdout)

        if results is None:
            self.skipTest("The stack size of a thread can not be set.")

        self.assertEqual(results, [case + ["ok"] for case in cases])

    def test_the_recursion_limit_is_left_as_it_is(self):
        """Loading a specification with a type in itself, and encoding and
        decoding values as deep as may be and nested too deeply, leave the
        recursion limit of Python as it is.

        """

        before = sys.getrecursionlimit()

        with recursion_limit(before - 1):
            for codec in CODECS:
                with self.subTest(codec=codec):
                    spec = load(codec)
                    spec.decode("JsonValue", spec.encode("JsonValue", arrays(63)))

                    if codec in BINARY_CODECS:
                        spec.decode("Node", spec.encode("Node", nodes(128)))

                    with self.assertRaises(asnkitrt.EncodeError):
                        spec.encode("JsonValue", arrays(64))

                    self.assertEqual(sys.getrecursionlimit(), before - 1)

        self.assertEqual(sys.getrecursionlimit(), before)

    def test_frames_of_a_value_as_deep_as_may_be(self):
        """A value as deep as may be takes no more frames of Python than
        the README of asnkitrt tells, nor does one nested too deeply to be
        refused, with a specification loaded and not used before, as the
        types that count each level are compiled when first needed.

        """

        for codec in CODECS + ["gser"]:
            values = [("JsonValue", arrays(63)), ("JsonValue", arrays(64, None))]
            too_deep = [("JsonValue", arrays(64)), ("JsonValue", arrays(FAR))]

            if codec in BINARY_CODECS:
                values += [("Node", nodes(128)), ("Node", nodes(128, more=False))]
                too_deep += [("Node", nodes(129, more=False))]

            datas = []
            too_deep_datas = []

            if codec != "gser":
                datas = [
                    (name, load(codec).encode(name, value)) for name, value in values
                ]
                # Not far too deep, which is tried in test_depth_values.
                too_deep_datas = [
                    (name, deeper(codec, name, value))
                    for name, value in too_deep[:1] + too_deep[2:]
                ]

            if codec == "xer":
                datas.append(("old", OLD_XER))

            with self.subTest(codec=codec):
                spec = load(codec)
                lenient = load(codec, lenient=True)

                with recursion_limit(frames() + FRAMES.get(codec, OTHER_FRAMES)):
                    for name, value in values:
                        spec.types[name].check_types(value)
                        spec.types[name].check_constraints(value)
                        spec.encode(name, value)

                    for name, value in too_deep:
                        with self.assertRaises(asnkitrt.EncodeError):
                            spec.encode(name, value)

                        with self.assertRaises(asnkitrt.ConstraintsError):
                            spec.types[name].check_constraints(value)

                    for name, data in datas:
                        if name == "old":
                            lenient.decode("JsonValue", data)
                        else:
                            spec.decode(name, data)

                    for name, data in too_deep_datas:
                        with self.assertRaises(asnkitrt.DecodeError) as cm:
                            spec.decode(name, data)

                        self.assertIn("nested too deeply", cm.exception.message)

    def test_a_low_recursion_limit_is_no_depth_error(self):
        """With a recursion limit of Python too low for a value well within
        the limit, the value is not said to be nested too deeply: it is a
        `RecursionError`, which is not of the value.

        """

        value = arrays(30)

        for codec in CODECS + ["gser"]:
            spec = load(codec)
            data = None if codec == "gser" else spec.encode("JsonValue", value)

            with self.subTest(codec=codec):
                with recursion_limit(frames() + 40):
                    with self.assertRaises(RecursionError):
                        spec.encode("JsonValue", value, check_types=False)

                    with self.assertRaises(RecursionError):
                        spec.types["JsonValue"].check_types(value)

                    with self.assertRaises(RecursionError):
                        spec.types["JsonValue"].check_constraints(value)

                    if data is not None:
                        with self.assertRaises(RecursionError):
                            spec.decode("JsonValue", data)

                # What is too deep is still refused when the limit is back.
                with self.assertRaises(asnkitrt.EncodeError) as cm:
                    spec.encode("JsonValue", arrays(FAR))

                self.assertEqual(cm.exception.message, depth.VALUE_TOO_DEEP)

    def test_threads_at_once_far_too_deep(self):
        """Threads that encode and decode values far too deep at once, each
        with every codec, have each the error of the depth.

        """

        value = arrays(FAR)
        specs = {codec: load(codec) for codec in CODECS + ["gser"]}
        datas = {
            "ber": b"\xa2\x80" * FAR + b"\x00\x00" * FAR,
            "der": b"\xa2\x02" * FAR,
            "oer": b"\x82\x01\x01" * FAR + b"\x82\x01\x00",
            "per": b"\x80\x01" * FAR + b"\x80\x00",
            "uper": b"\x80\x60\x18\x06\x01" * (FAR // 4),
            "jer": b'{"array":[' * FAR + b"]}" * FAR,
            "xer": b"<JsonValue>" + b"<array>" * FAR,
        }
        failures = []

        def run():
            for _ in range(3):
                for codec, spec in specs.items():
                    try:
                        spec.encode("JsonValue", value)
                        failures.append((codec, "encoded"))
                    except asnkitrt.EncodeError as error:
                        if error.message != depth.VALUE_TOO_DEEP:
                            failures.append((codec, error.message))
                    except BaseException as error:
                        failures.append((codec, repr(error)))

                    if codec not in datas:
                        continue

                    try:
                        spec.decode("JsonValue", datas[codec])
                        failures.append((codec, "decoded"))
                    except asnkitrt.DecodeError as error:
                        if "nested too deeply" not in error.message:
                            failures.append((codec, error.message))
                    except BaseException as error:
                        failures.append((codec, repr(error)))

        threads = [threading.Thread(target=run) for _ in range(4)]

        for thread in threads:
            thread.start()

        for thread in threads:
            thread.join()

        self.assertEqual(failures, [])


if __name__ == "__main__":
    unittest.main()
