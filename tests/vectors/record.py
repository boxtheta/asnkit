# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: MIT

"""Record the test vectors that every runtime is held to.

Run it from the root of the repository:

    uv run python tests/vectors/record.py

It needs cargo, as the runtime for Rust is the one of reference: what it
encodes and decodes is what the vectors say.

This finds the cases, the specifications, types and values to try, in
the tests of the codecs of the runtime for Python. It runs them with
`_load_dict()`, which `load()` loads with, and the encode and decode
methods of a specification wrapped. Each time a test loads a
specification, it is resolved and kept as an ``.asni`` file in
``specs``, named by the SHA-256 of its contents. Each time a test encodes or decodes, the type and what is
given (the value to encode, or the bytes to decode) are noted. A
specification that no vector names in the end is removed: some tests
only load, and some load files changed at random.

The runtime for Rust then does each of these, with
``packages/asnkitrt-rs/examples/record_vectors.rs``, and what it gives
is written in ``vectors.jsonl.gz``, one JSON object per line. What it
does not support is left out. ``tests/test_vectors.py`` holds the
runtime for Python to them.

Only the codecs a runtime in another language has are kept: ``ber``,
``der``, ``oer``, ``per``, ``uper``, ``jer``, ``xer`` and ``gser``,
which is encoded only. The encoded bytes of ``jer``, ``xer`` and
``gser`` are UTF-8 text. ``values.py`` tells how a
value is written. A vector nested deeper than ``MAX_NESTING`` as JSON,
with what is given or what the runtime for Rust gives, is not written,
as some readers of the vectors, as serde_json, read no deeper: values
as deep as asnkit encodes are tried in the files of cases that every
runtime reads, as ``tests/files/jer_decoding.json``.

"""

import copy
import gzip
import hashlib
import json
import os
import subprocess
import sys
import unittest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
os.chdir(ROOT)
sys.path.insert(0, ROOT)
for folder in ["", "3gpp", "cen", "etsi", "ieee", "ietf", "oma"]:
    sys.path.append(os.path.join(ROOT, "tests", "files", folder))

from asnkitrt import runtime, syntax  # noqa: E402
from asnkitrt.syntax.convert import _compiled_from_dict  # noqa: E402
from tests.vectors.values import Skip, to_json  # noqa: E402

TEST_MODULES = [
    "tests.test_ber",
    "tests.test_der",
    "tests.test_der_strict",
    "tests.test_oer",
    "tests.test_per",
    "tests.test_uper",
    "tests.test_jer",
    "tests.test_xer",
    "tests.test_gser",
    "tests.test_codecs",
    "tests.test_codecs_consistency",
    "tests.test_duration",
    "tests.test_big_integers",
    "tests.test_files",
    "tests.test_runtime",
    "tests.test_type_checker",
    "tests.test_constraints_checker",
    "tests.test_robust",
    "tests.test_depth",
    "tests.test_character_string",
    "tests.test_per_extensions",
    "tests.test_defaults",
]

CODECS = ("ber", "der", "oer", "per", "uper", "jer", "xer", "gser")

HERE = os.path.dirname(os.path.abspath(__file__))

# serde_json reads JSON nested 128 deep at most, by default.
MAX_NESTING = 127


def nesting(value):
    """How deep `value` is nested as JSON."""

    deepest = 0
    pending = [(value, 0)]

    while pending:
        item, level = pending.pop()

        if isinstance(item, dict):
            item = list(item.values())

        if isinstance(item, list):
            deepest = max(deepest, level + 1)
            pending.extend((each, level + 1) for each in item)

    return deepest


class Recorder:
    def __init__(self):
        self.specs = {}
        self.vectors = {}
        self.by_object = {}
        self.skipped = 0

    def note_load(self, specification, codec, numeric_enums, lenient, loaded):
        if codec not in CODECS:
            return

        try:
            asni = syntax.to_asni(
                _compiled_from_dict(specification),
                syntax.Metadata(generator=None),
            )
        except Exception:
            # Not a specification that can be compiled to a file.
            return

        digest = hashlib.sha256(asni).hexdigest()[:16]
        self.specs[digest] = asni
        self.by_object[id(loaded)] = (loaded, digest, codec, numeric_enums, lenient)

    def note(self, loaded, operation, name, given, options):
        """Note a case: what is given, the value to encode or the bytes to
        decode. What is done with it is left to the runtime for Rust.

        """

        entry = self.by_object.get(id(loaded))

        if entry is None or entry[0] is not loaded:
            return

        _, digest, codec, numeric_enums, lenient = entry

        try:
            vector = {
                "spec": digest,
                "codec": codec,
                "numeric_enums": numeric_enums,
                "lenient": lenient,
                "operation": operation,
                "type": name,
                "value": to_json(given) if operation == "encode" else None,
                "encoded": bytes(given).hex() if operation == "decode" else "",
                "error": None,
                "options": options,
            }
        except Skip:
            self.skipped += 1
            return

        if nesting(vector) > MAX_NESTING:
            self.skipped += 1
            return

        key = json.dumps(vector, sort_keys=True)
        self.vectors[key] = vector


RECORDER = Recorder()


def install():
    original_load_dict = runtime._load_dict
    original_encode = runtime.Specification.encode
    original_decode = runtime.Specification.decode

    def load_dict(specification, codec="ber", numeric_enums=False, lenient=False):
        snapshot = copy.deepcopy(specification)
        loaded = original_load_dict(specification, codec, numeric_enums, lenient)
        RECORDER.note_load(snapshot, codec, numeric_enums, lenient, loaded)

        return loaded

    def encode(self, name, data, check_types=True, check_constraints=False, **kwargs):
        options = {"check_types": check_types, "check_constraints": check_constraints}

        if kwargs.get("indent") is not None:
            options["indent"] = kwargs["indent"]

        # Only JER and XER take an indent, the one keyword argument kept.
        if set(kwargs) <= {"indent"}:
            try:
                value = copy.deepcopy(data)
            except Exception:
                value = data

            RECORDER.note(self, "encode", name, value, options)

        return original_encode(
            self, name, data, check_types, check_constraints, **kwargs
        )

    def decode(self, name, data, check_constraints=False):
        options = {"check_constraints": check_constraints}
        RECORDER.note(self, "decode", name, data, options)

        return original_decode(self, name, data, check_constraints)

    runtime._load_dict = load_dict
    runtime.Specification.encode = encode
    runtime.Specification.decode = decode


def run_rust(cases):
    """Each case done by the runtime for Rust: a vector, or None."""

    command = [
        "cargo",
        "run",
        "--quiet",
        "--release",
        "--package",
        "asnkitrt",
        "--example",
        "record_vectors",
    ]
    lines = "".join(json.dumps(case) + "\n" for case in cases)
    result = subprocess.run(
        command, input=lines, capture_output=True, text=True, check=True
    )

    return [json.loads(line) for line in result.stdout.splitlines()]


def main():
    install()
    suite = unittest.defaultTestLoader.loadTestsFromNames(TEST_MODULES)

    with open(os.devnull, "w") as devnull:
        result = unittest.TextTestRunner(stream=devnull, verbosity=0).run(suite)

    print(
        "Ran {} tests, {} failed, {} errors.".format(
            result.testsRun, len(result.failures), len(result.errors)
        )
    )

    specs_folder = os.path.join(HERE, "specs")
    os.makedirs(specs_folder, exist_ok=True)

    for name in os.listdir(specs_folder):
        os.remove(os.path.join(specs_folder, name))

    for digest, asni in RECORDER.specs.items():
        with open(os.path.join(specs_folder, digest + ".asni"), "wb") as fout:
            fout.write(asni)

    cases = list(RECORDER.vectors.values())
    done = run_rust(cases)
    unsupported = done.count(None)
    # What is decoded of data may be nested deeper than the data.
    deep = [vector for vector in done if vector and nesting(vector) > MAX_NESTING]
    done = [vector for vector in done if vector not in deep]
    RECORDER.skipped += len(deep)

    # The same inputs always make the same file.
    vectors = sorted(
        json.dumps(vector, sort_keys=True) for vector in done if vector is not None
    )

    with gzip.GzipFile(os.path.join(HERE, "vectors.jsonl.gz"), "wb", mtime=0) as fout:
        for line in vectors:
            fout.write(line.encode("utf-8") + b"\n")

    # The runtime for Rust read them all. Only those of a vector are of
    # use to the others.
    named = {vector["spec"] for vector in done if vector is not None}

    for digest in RECORDER.specs:
        if digest not in named:
            os.remove(os.path.join(specs_folder, digest + ".asni"))

    print(
        "{} specifications, {} vectors, {} not written, {} not supported "
        "by the runtime for Rust.".format(
            len(named), len(vectors), RECORDER.skipped, unsupported
        )
    )


if __name__ == "__main__":
    main()
