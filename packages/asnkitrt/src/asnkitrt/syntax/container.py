# Copyright (c) 2025 BoxTheta
#
# SPDX-License-Identifier: MIT

"""Read and write syntax trees and compiled specifications as files.

An ``.asni`` file holds a compiled specification. It is what a
runtime loads, also on small devices, so it is:

- The four bytes ``ASNI``.

- One byte with the major and one with the minor version of the
  file. A reader accepts any minor version of the major versions it
  knows, 2 and 3, ignoring the fields of nodes it does not know of in a
  later one. Version 3.0 is 2.2 with the JER encoding instructions of
  the types, which a reader of version 2 would not see.

- Four bytes of the CRC-32 of the rest of the file, the most
  significant first, as :func:`zlib.crc32` computes it, which tells a
  file that is corrupt.

- The metadata as a CBOR map.

- The nodes as CBOR in the compact form.

See docs/file_formats.md for all there is to know about the files.

An ``.asnst`` file holds a syntax tree. It is what plugins are given,
to generate code and such, so it is nothing but CBOR: one map with
``'asnst'`` as ``format``, the version as ``version``, the metadata
as ``metadata`` and the nodes in the readable form as ``tree``.

See :mod:`.wire` for the two forms of nodes.

"""

import dataclasses
import hashlib
import zlib
from typing import Any, Dict, Mapping, Tuple

from ..version import __version__
from . import cbor
from .convert import ConvertError
from .nodes import SCHEMA_VERSION, CompiledSpecification, SyntaxTree
from .wire import (
    COMPACT_FIELD_NAMES,
    KIND_NUMBERS,
    from_compact,
    from_primitive,
    to_compact,
    to_primitive,
)

MAGIC_ASNI = b"ASNI"

# What an .asnst file says it is.
FORMAT_ASNST = "asnst"

# The version of an .asni file, of its header and its nodes, as (major,
# minor). That of an .asnst file is SCHEMA_VERSION. A file is written with
# the lowest version that has all its nodes hold: 3.0 if a type has JER
# encoding instructions, in jer, which a reader of version 2 would not
# see, and so decode JER of other JSON than written. Else of major
# version 2, of the lowest minor version that does: 2 if a type or a
# constraint in WITH COMPONENT(S) has single values, or a type has the
# values of a REAL, 1 if a NamedValue has a type, which 2.0 does not
# have, and 0 otherwise.
ASNI_VERSION = (2, 2)
ASNI_JER_VERSION = (3, 0)

# The major versions of an .asni file that are read: 3 is 2.2 with the
# JER encoding instructions of the types.
ASNI_MAJOR_VERSIONS = (2, 3)

# The version of an .asnst file of which a type has encoding_prefixes or
# a module encoding_default or encoding_control, and that of one with
# none of them.
ASNST_VERSION = (1, 2)
ASNST_JER_VERSION = SCHEMA_VERSION
_ASNST_JER_FIELDS = ("encoding_prefixes", "encoding_default", "encoding_control")

# The kind of a NamedValue, of which the third field, type, is that of
# version 2.1.
_NAMED_VALUE = 29

# Where single_values and real_values, of version 2.2, are in each kind
# of node that has them, counted from 1 past the number of the kind.
_VERSION_2_2 = {
    KIND_NUMBERS[name]: tuple(
        fields.index(field) + 1
        for field in ("single_values", "real_values")
        if field in fields
    )
    for name, fields in COMPACT_FIELD_NAMES.items()
    if "single_values" in fields
}

# Where jer, of version 3.0, is in each kind of node that has it, counted
# from 1 past the number of the kind.
_VERSION_3_0 = {
    KIND_NUMBERS[name]: fields.index("jer") + 1
    for name, fields in COMPACT_FIELD_NAMES.items()
    if "jer" in fields
}

# The magic, the version and the CRC-32 of the rest of the file.
HEADER_SIZE = 10


@dataclasses.dataclass(frozen=True, kw_only=True)
class Source:
    """An ASN.1 file a syntax tree or compiled specification was made
    from: any of its name, the SHA-256 of its contents as hexadecimal
    digits, and its contents.

    """

    name: str | None = None
    sha256: str | None = None
    text: str | None = None

    @classmethod
    def from_text(
        cls, text: str, name: str | None = None, include_text: bool = False
    ) -> "Source":
        """Returns the source with given contents, which are only part
        of it if `include_text` is ``True``.

        """

        return cls(
            name=name,
            sha256=hashlib.sha256(text.encode("utf-8")).hexdigest(),
            text=text if include_text else None,
        )


@dataclasses.dataclass(frozen=True, kw_only=True)
class Metadata:
    """What is known about a syntax tree or compiled specification in
    a file: what made it, the ASN.1 files it was made from, and
    anything else as strings, numbers, lists and dictionaries with
    strings as keys in `other`.

    """

    generator: str | None = "asnkit " + __version__
    sources: Tuple[Source, ...] = ()
    other: Mapping[str, Any] = dataclasses.field(default_factory=dict)


@dataclasses.dataclass(frozen=True, kw_only=True)
class Header:
    """The header of a file: what it holds as ``'asni'`` or
    ``'asnst'``, the version of the file as (major, minor) and its
    metadata.

    """

    kind: str
    version: Tuple[int, int]
    metadata: Metadata


def _metadata_to_primitive(metadata: Metadata) -> Dict[str, Any]:
    primitive: Dict[str, Any] = {}

    if metadata.generator is not None:
        primitive["generator"] = metadata.generator

    if metadata.sources:
        primitive["sources"] = [
            {
                field.name: getattr(source, field.name)
                for field in dataclasses.fields(source)
                if getattr(source, field.name) is not None
            }
            for source in metadata.sources
        ]

    if metadata.other:
        primitive["other"] = dict(metadata.other)

    return primitive


def _metadata_from_primitive(primitive: Any) -> Metadata:
    if not isinstance(primitive, dict):
        raise ConvertError("Expected the metadata as a map.")

    names = {field.name for field in dataclasses.fields(Source)}

    # Anything not known is that of a later minor version.
    return Metadata(
        generator=primitive.get("generator"),
        sources=tuple(
            Source(**{name: value for name, value in source.items() if name in names})
            for source in primitive.get("sources", [])
        ),
        other=primitive.get("other", {}),
    )


def _write_asni(metadata: Metadata | None, nodes: Any) -> bytes:
    if metadata is None:
        metadata = Metadata()

    rest = cbor.dumps(_metadata_to_primitive(metadata)) + cbor.dumps(nodes)
    version = _version(nodes)

    return b"".join(
        [MAGIC_ASNI, bytes(version), zlib.crc32(rest).to_bytes(4, "big"), rest]
    )


def _version(nodes: Any) -> Tuple[int, int]:
    """The lowest version that has all nodes in the compact form hold:
    3.0 if a type has jer, and else 2 and the minor version of
    :func:`_minor_version()`.

    """

    pending = [nodes]

    while pending:
        node = pending.pop()

        if isinstance(node, (list, tuple)):
            kind = node[0] if node and not isinstance(node[0], bool) else None
            place = _VERSION_3_0.get(kind) if isinstance(kind, int) else None

            if place is not None and len(node) > place and node[place] is not None:
                return ASNI_JER_VERSION

            pending.extend(node)
        elif isinstance(node, dict):
            pending.extend(node.values())

    return (ASNI_VERSION[0], _minor_version(nodes))


def _asnst_version(tree: Any) -> Tuple[int, int]:
    """The version of an .asnst file of a tree in the readable form: 1.3
    if a type has encoding_prefixes or a module encoding_default or
    encoding_control, and else 1.2.

    """

    pending = [tree]

    while pending:
        node = pending.pop()

        if isinstance(node, list):
            pending.extend(node)
        elif isinstance(node, dict):
            if any(field in node for field in _ASNST_JER_FIELDS):
                return ASNST_JER_VERSION

            pending.extend(node.values())

    return ASNST_VERSION


def _minor_version(nodes: Any) -> int:
    """The lowest minor version that has all nodes in the compact form
    hold.

    """

    pending = [nodes]
    minor = 0

    while pending:
        node = pending.pop()

        if isinstance(node, (list, tuple)):
            kind = node[0] if node and not isinstance(node[0], bool) else None
            places = _VERSION_2_2.get(kind, ()) if isinstance(kind, int) else ()

            if any(len(node) > place and node[place] is not None for place in places):
                return 2

            if kind == _NAMED_VALUE and len(node) > 3 and node[3] is not None:
                minor = 1

            pending.extend(node)
        elif isinstance(node, dict):
            pending.extend(node.values())

    return minor


def _check_version(version: Tuple[int, int], majors: Tuple[int, ...]) -> None:
    if version[0] not in majors:
        raise ConvertError(
            "Unsupported version {}.{}, expected {}.".format(
                version[0],
                version[1],
                " or ".join("{}.x".format(major) for major in majors),
            )
        )


def _check_prefix(data: bytes) -> None:
    """Checks the version of an .asni file and the CRC-32 of the rest
    of it, before any of its CBOR is read.

    """

    if len(data) < HEADER_SIZE:
        raise ConvertError("Expected an .asni or .asnst file.")

    _check_version((data[4], data[5]), ASNI_MAJOR_VERSIONS)

    if zlib.crc32(data[HEADER_SIZE:]) != int.from_bytes(data[6:HEADER_SIZE], "big"):
        raise ConvertError(
            "The CRC-32 of the file does not match: the file is corrupt."
        )


def _read_asni_header(data: bytes) -> Header:
    _check_prefix(data)

    return Header(
        kind="asni",
        version=(data[4], data[5]),
        metadata=_metadata_from_primitive(cbor.loads_first(data, HEADER_SIZE)[0]),
    )


def _read_asnst(data: bytes) -> Tuple[Header, Any]:
    """Returns the header of given contents of an .asnst file and its
    nodes.

    """

    try:
        contents = cbor.loads(data)
    except ConvertError:
        contents = None

    if not isinstance(contents, dict) or contents.get("format") != FORMAT_ASNST:
        raise ConvertError("Expected an .asni or .asnst file.")

    version = contents.get("version")

    if (
        not isinstance(version, list)
        or len(version) != 2
        or not all(type(number) is int for number in version)
    ):
        raise ConvertError("Expected the version of an .asnst file as two numbers.")

    _check_version((version[0], version[1]), (SCHEMA_VERSION[0],))

    return (
        Header(
            kind="asnst",
            version=(version[0], version[1]),
            metadata=_metadata_from_primitive(contents.get("metadata", {})),
        ),
        contents.get("tree"),
    )


def _read_asni(data: bytes | bytearray) -> Any:
    data = bytes(data)

    if data[:4] != MAGIC_ASNI:
        # Tell if it is the other file.
        _read_asnst(data)

        raise ConvertError("Expected an .asni file, but got an .asnst file.")

    _check_prefix(data)
    metadata, offset = cbor.loads_first(data, HEADER_SIZE)
    _metadata_from_primitive(metadata)
    nodes, offset = cbor.loads_first(data, offset)

    if offset != len(data):
        raise ConvertError(
            "Unexpected data after the nodes at offset {}.".format(offset)
        )

    return nodes


def read_header(data: bytes | bytearray) -> Header:
    """Returns the header of given contents of an ``.asni`` or
    ``.asnst`` file, with its metadata. Nothing of an ``.asni`` file
    is checked but its version and its CRC-32, and its nodes are not
    read.

    >>> asnkitrt.syntax.read_header(data).metadata.sources
    (Source(name='foo.asn', sha256='8c3f...', text=None),)

    """

    data = bytes(data)

    if data[:4] == MAGIC_ASNI:
        return _read_asni_header(data)

    return _read_asnst(data)[0]


def to_asnst(tree: SyntaxTree, metadata: Metadata | None = None) -> bytes:
    """Encode given syntax tree as the contents of an ``.asnst`` file,
    with given metadata.

    >>> with open('foo.asnst', 'wb') as fout:
    ...     fout.write(asnkitrt.syntax.to_asnst(tree))

    """

    if metadata is None:
        metadata = Metadata()

    primitive = to_primitive(tree)

    return cbor.dumps(
        {
            "format": FORMAT_ASNST,
            "version": list(_asnst_version(primitive)),
            "metadata": _metadata_to_primitive(metadata),
            "tree": primitive,
        }
    )


def from_asnst(data: bytes | bytearray) -> SyntaxTree:
    """Decode given contents of an ``.asnst`` file, as returned by
    :func:`to_asnst()`, to a syntax tree.

    >>> tree = asnkitrt.syntax.from_asnst(data)

    """

    data = bytes(data)

    if data[:4] == MAGIC_ASNI:
        raise ConvertError("Expected an .asnst file, but got an .asni file.")

    # Fields of a later minor version are not known.
    tree = from_primitive(_read_asnst(data)[1], is_strict=False)

    if not isinstance(tree, SyntaxTree):
        raise ConvertError("Expected a syntax tree.")

    return tree


def from_asnst_file(filename: str) -> SyntaxTree:
    """Same as :func:`from_asnst()`, but for the ``.asnst`` file with
    given name.

    >>> tree = asnkitrt.syntax.from_asnst_file('foo.asnst')

    """

    with open(filename, "rb") as fin:
        return from_asnst(fin.read())


def to_asni(
    compiled: CompiledSpecification,
    metadata: Metadata | None = None,
) -> bytes:
    """Encode given compiled specification as the contents of an
    ``.asni`` file, with given metadata, and the CRC-32 of both in its
    header.

    >>> with open('foo.asni', 'wb') as fout:
    ...     fout.write(asnkitrt.syntax.to_asni(compiled))

    """

    return _write_asni(metadata, to_compact(compiled))


def from_asni(data: bytes | bytearray) -> CompiledSpecification:
    """Decode given contents of an ``.asni`` file, as returned by
    :func:`to_asni()`, to a compiled specification. A file whose
    CRC-32 does not match is corrupt, and is not read.

    >>> compiled = asnkitrt.syntax.from_asni(data)

    """

    compiled = from_compact(_read_asni(data))

    if not isinstance(compiled, CompiledSpecification):
        raise ConvertError("Expected a compiled specification.")

    return compiled


def from_asni_file(filename: str) -> CompiledSpecification:
    """Same as :func:`from_asni()`, but for the ``.asni`` file with
    given name.

    >>> compiled = asnkitrt.syntax.from_asni_file('foo.asni')

    """

    with open(filename, "rb") as fin:
        return from_asni(fin.read())
