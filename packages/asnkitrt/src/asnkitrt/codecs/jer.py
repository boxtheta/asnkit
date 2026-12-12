# Copyright (c) 2025 BoxTheta
# Copyright (c) 2017-2019 Erik Moqvist
#
# SPDX-License-Identifier: MIT

"""JSON Encoding Rules (JER) codec."""

import binascii
import string
import datetime
import json
import math
import re
import time
import typing

from .duration import validate_duration
from asnkitrt.codecs.codec import Codec

from ..constants import EXTENSION_MARKER
from . import (
    check_local_time,
    NamedNumbersMixin,
    BaseType,
    DecodeError,
    EncodeError,
    ErrorWithLocation,
    compiler,
    format_bytes,
    format_or,
    generalized_time_from_datetime,
    generalized_time_to_datetime,
    utc_time_from_datetime,
    utc_time_to_datetime,
    reports_decode_errors,
    object_identifier_arcs,
    in_items,
    missing_members,
    read_or,
)
from .compiler import clean_bit_string_value, enum_values_as_dict


class Type(BaseType):
    def set_size_range(self, minimum, maximum, has_extension_marker):
        pass


def expect(data, type_, what):
    """`data`, which is of the JSON `what` if it is a `type_`. A `bool` is
    an `int` in Python and not a number in JSON.

    """

    if not isinstance(data, type_) or (isinstance(data, bool) and type_ is not bool):
        raise DecodeError("Expected a JSON {}.".format(what))

    return data


class Twice(dict):
    """A JSON object with a name given more than once, `name`, the first
    one, with the last value of each name.

    """

    name = ""


def json_object(pairs):
    """A JSON object as `json.loads()` reads it, with what it would leave
    out, a name given twice, told.

    """

    value = dict(pairs)

    if len(value) == len(pairs):
        return value

    twice = Twice(value)
    seen = set()

    for name, _ in pairs:
        if name in seen:
            twice.name = name
            break

        seen.add(name)

    return twice


class Unheld:
    """A number with a fraction or an exponent that a float does not hold:
    one too large for it if `large`, else one that is not 0 and too close
    to 0, which a float would make infinite or 0.

    """

    def __init__(self, large):
        self.large = large


def json_float(text):
    value = float(text)

    if math.isinf(value):
        return Unheld(True)

    # Of digits that are not all 0.
    if value == 0 and any(
        digit in "123456789" for digit in text.split("e")[0].split("E")[0]
    ):
        return Unheld(False)

    return value


def json_constant(name):
    # NaN, Infinity and -Infinity are no JSON (ECMA-404 8), and JER writes
    # them as strings (X.697 23.2).
    raise DecodeError("Expected a JSON value.")


# What a text that is not of a time is, as the other runtimes have it.
TIME = "Expected a date or a time."

# The most digits of a JSON integer, as the other runtimes take.
MAX_DIGITS = 4300


def json_int(text):
    if len(text.lstrip("-")) > MAX_DIGITS:
        raise DecodeError("A JSON integer with too many digits.")

    return int(text)


def json_loads(text):
    return json.loads(
        text,
        object_pairs_hook=json_object,
        parse_float=json_float,
        parse_int=json_int,
        parse_constant=json_constant,
    )


# How deep arrays and objects may be nested, as the other runtimes take.
MAX_DEPTH = 128


class Object(dict):
    """A JSON object as `parse()` reads it, with the offset of the quote of
    each name, and of the first byte of the value of each, the first of a
    name given more than once.

    """

    name_at: dict
    value_at: dict


class TwiceObject(Twice):
    """A JSON object as `parse()` reads it, with a name given more than
    once, and where the first name given again is, `twice_at`.

    """

    name_at: dict
    value_at: dict
    twice_at: int


class Array(list):
    """A JSON array as `parse()` reads it, with the offset of the first byte
    of each item.

    """

    item_at: list


_STRING_END = re.compile(rb'["\\\x00-\x1f]')
_DIGITS = re.compile(rb"[0-9]*")
_HEX4 = re.compile(rb"[0-9a-fA-F]{4}")
_ESCAPES = {
    ord('"'): '"',
    ord("\\"): "\\",
    ord("/"): "/",
    ord("b"): "\b",
    ord("f"): "\f",
    ord("n"): "\n",
    ord("r"): "\r",
    ord("t"): "\t",
}


class Parser:
    """JSON, read as the runtime for Rust reads it, with where each value
    is, in bytes, and errors where they are, in its words: what the
    decoder reads again to tell where an error is.

    """

    def __init__(self, data):
        self.data = data
        self.at = 0

    def error(self, message: str, offset: int) -> typing.NoReturn:
        raise DecodeError(message, offset)

    def skip_space(self):
        data = self.data
        at = self.at

        while at < len(data) and data[at] in b" \t\n\r":
            at += 1

        self.at = at

    def value(self, depth):
        """The value after the white-space at `self.at`, and the offset of
        its first byte.

        """

        self.skip_space()
        data = self.data
        at = self.at

        if depth > MAX_DEPTH:
            self.error("The JSON is nested too deeply.", at)

        if at >= len(data):
            self.error("Expected a JSON value.", at)

        byte = data[at]

        if byte == 0x7B:
            return at, self.object(depth)
        elif byte == 0x5B:
            return at, self.array(depth)
        elif byte == 0x22:
            return at, self.string()

        for word, value in ((b"true", True), (b"false", False), (b"null", None)):
            if byte == word[0] and data.startswith(word, at):
                self.at = at + len(word)

                return at, value

        # Not NaN, Infinity or -Infinity, which are no JSON (ECMA-404 8),
        # and which JER writes as strings (X.697 23.2).
        if byte == 0x2D and data.startswith(b"Infinity", at + 1):
            self.error("Expected a JSON value.", at)

        if byte == 0x2D or 0x30 <= byte <= 0x39:
            return at, self.number()

        self.error("Expected a JSON value.", at)

    def digits(self):
        """How many digits are at `self.at`, which it moves after them."""

        end = typing.cast(re.Match, _DIGITS.match(self.data, self.at)).end()
        count = end - self.at
        self.at = end

        return count

    def number(self):
        data = self.data
        start = self.at

        if data[self.at] == 0x2D:
            self.at += 1

        first = data[self.at] if self.at < len(data) else None

        if first == 0x30:
            self.at += 1
        elif first is not None and 0x31 <= first <= 0x39:
            self.digits()
        else:
            self.error("Bad JSON number.", start)

        is_float = False

        if data[self.at : self.at + 1] == b".":
            self.at += 1
            is_float = True

            if self.digits() == 0:
                self.error("Bad JSON number.", start)

        if data[self.at : self.at + 1] in (b"e", b"E"):
            self.at += 1
            is_float = True

            if data[self.at : self.at + 1] in (b"+", b"-"):
                self.at += 1

            if self.digits() == 0:
                self.error("Bad JSON number.", start)

        text = data[start : self.at].decode("ascii")

        if is_float:
            return json_float(text)

        if len(text.lstrip("-")) > MAX_DIGITS:
            self.error("A JSON integer with too many digits.", start)

        return int(text)

    def hex4(self):
        match = _HEX4.match(self.data, self.at)

        if match is None:
            self.error("Bad \\u escape in a JSON string.", self.at)

        self.at += 4

        return int(match.group(), 16)

    def string(self):
        data = self.data
        # After the quote.
        self.at += 1
        parts = []

        while True:
            match = _STRING_END.search(data, self.at)

            if match is None:
                self.error("A JSON string is not ended.", len(data))

            end = match.start()
            parts.append(data[self.at : end].decode("utf-8"))
            self.at = end
            byte = data[end]

            if byte == 0x22:
                self.at += 1

                return "".join(parts)
            elif byte == 0x5C:
                self.at += 1

                if self.at >= len(data):
                    self.error("A JSON string is not ended.", self.at)

                escape = data[self.at]
                self.at += 1

                if escape in _ESCAPES:
                    parts.append(_ESCAPES[escape])
                elif escape == 0x75:
                    # At the backslash of the escape.
                    escape_at = self.at - 2
                    code = self.hex4()

                    if 0xD800 <= code < 0xDC00:
                        # A pair.
                        if not data.startswith(b"\\u", self.at):
                            self.error("A lone surrogate in a JSON string.", escape_at)

                        self.at += 2
                        second = self.hex4()

                        if not 0xDC00 <= second < 0xE000:
                            self.error("A lone surrogate in a JSON string.", escape_at)

                        code = 0x10000 + ((code - 0xD800) << 10) + (second - 0xDC00)
                    elif 0xDC00 <= code < 0xE000:
                        self.error("A lone surrogate in a JSON string.", escape_at)

                    parts.append(chr(code))
                else:
                    self.error("Bad escape in a JSON string.", self.at - 1)
            else:
                self.error("A control character in a JSON string.", end)

    def array(self, depth):
        data = self.data
        self.at += 1
        items = Array()
        items.item_at = []
        self.skip_space()

        if data[self.at : self.at + 1] == b"]":
            self.at += 1

            return items

        while True:
            at, item = self.value(depth + 1)
            items.append(item)
            items.item_at.append(at)
            self.skip_space()
            byte = data[self.at : self.at + 1]

            if byte == b",":
                self.at += 1
            elif byte == b"]":
                self.at += 1

                return items
            else:
                self.error("Expected , or ] in a JSON array.", self.at)

    def object(self, depth):
        data = self.data
        self.at += 1
        pairs = []
        name_at = {}
        value_at = {}
        twice = None
        self.skip_space()

        if data[self.at : self.at + 1] != b"}":
            while True:
                self.skip_space()

                if data[self.at : self.at + 1] != b'"':
                    self.error("Expected a name in a JSON object.", self.at)

                at = self.at
                name = self.string()
                self.skip_space()

                if data[self.at : self.at + 1] != b":":
                    self.error("Expected : in a JSON object.", self.at)

                self.at += 1
                value_offset, value = self.value(depth + 1)
                pairs.append((name, value))

                # The first name given again is where it is given again.
                if name not in name_at:
                    name_at[name] = at
                    value_at[name] = value_offset
                elif twice is None:
                    twice = (name, at)

                self.skip_space()
                byte = data[self.at : self.at + 1]

                if byte == b",":
                    self.at += 1
                elif byte == b"}":
                    break
                else:
                    self.error("Expected , or } in a JSON object.", self.at)

        self.at += 1
        members: typing.Any

        if twice is None:
            members = Object(pairs)
        else:
            members = TwiceObject(pairs)
            members.name, members.twice_at = twice

        members.name_at = name_at
        members.value_at = value_at

        return members


def parse(data):
    """The JSON of `data`, UTF-8 and nothing after the value, with where
    each value is, and the offset of the first byte of the value.

    """

    try:
        data.decode("utf-8")
    except UnicodeDecodeError as error:
        raise DecodeError("Expected UTF-8.", error.start) from None

    parser = Parser(bytes(data))
    value = parser.value(0)
    parser.skip_space()

    if parser.at != len(parser.data):
        parser.error("Data after the JSON value.", parser.at)

    return value


def at_value(error, data, key):
    """Gives `error` the offset of the value `key` of `data`, a member of an
    object or an item of an array that `parse()` read, if it has none yet.

    """

    if isinstance(error, DecodeError) and error.offset is None:
        offsets = getattr(data, "value_at", None)

        if offsets is not None:
            error.offset = offsets.get(key)


class Member(BaseType):
    """A member of an object that is not one of its type, as a location
    of an error, which tells its name.

    """

    def __init__(self, name):
        super().__init__(name, "member")


def member_error(message, name, offset=None):
    """A `DecodeError` at the member `name` of an object, which is at
    `offset`, if it is known.

    """

    error = DecodeError(message, offset)
    error.add_location(Member(name))

    return error


def name_at(data, name):
    """The offset of the quote of the name `name` in the object `data`, if
    `parse()` read it.

    """

    offsets = getattr(data, "name_at", None)

    return None if offsets is None else offsets.get(name)


def members_of(data):
    """The members of the JSON object `data`, which has each name once
    (X.697 27.3.1, 31.3.1, 24.3).

    """

    expect(data, dict, "object")

    if isinstance(data, Twice):
        raise member_error(
            "The name is given more than once in the object.",
            data.name,
            getattr(data, "twice_at", None),
        )

    return data


TOO_LARGE_FOR_REAL = "The number is too large for a REAL, a float of 64 bits here."

# A REAL given as an integer that a float of 64 bits does not hold.
INTEGER_TOO_LARGE_FOR_REAL = "The integer is too large for a REAL."


def additions_flattened(descriptors):
    """The members of `descriptors`, with those of a group each."""

    members = []

    for descriptor in descriptors:
        if isinstance(descriptor, list):
            members.extend(additions_flattened(descriptor))
        elif descriptor != EXTENSION_MARKER:
            members.append(descriptor)

    return members


def addition_units(descriptors):
    """The indexes in the members of `descriptors`, with those of a group
    each, of each addition after the extension marker: one of a member,
    those of its members of a group.

    """

    units = []
    count = 0
    markers = 0

    for descriptor in descriptors:
        if descriptor == EXTENSION_MARKER:
            markers += 1
            continue

        size = (
            len(additions_flattened(descriptor)) if isinstance(descriptor, list) else 1
        )

        if markers == 1:
            units.append(list(range(count, count + size)))

        count += size

    return units


def may_be_null(member):
    """Whether a value of the type of `member` is null, as one of a NULL
    and an open type is, and so null is not that it is not there (X.697
    27.3.4).

    """

    while isinstance(member, Recursive):
        member = member._inner

    return isinstance(member, (Null, Any))


def unhexlify(text):
    """The bytes of hexadecimal digits, and of nothing else, as
    `binascii.unhexlify()` takes more.

    """

    if len(text) % 2 or not all(digit in string.hexdigits for digit in text):
        raise DecodeError("Expected hex.")

    return binascii.unhexlify(text)


class StringType(Type):
    def __init__(self, name):
        super(StringType, self).__init__(name, self.__class__.__name__)

    def encode(self, data):
        return data

    def decode(self, data):
        return expect(data, str, "string")


class MembersType(Type):
    def __init__(self, name, members, type_name, has_extension_marker=False):
        super(MembersType, self).__init__(name, type_name)
        self.members = members
        self.names = {member.name for member in members}
        self.has_extension_marker = has_extension_marker
        self.lenient = False
        # The indexes of the members of each addition.
        self.units = []

    def encode(self, data):
        values = {}
        missing = missing_members(self.members, self.units, data)

        for member, taken in zip(self.members, missing):
            name = member.name

            if name in data:
                try:
                    if isinstance(member, AnyDefinedBy):
                        value = member.encode(data[name], data)
                    else:
                        value = member.encode(data[name])
                except ErrorWithLocation as e:
                    # Add member location
                    e.add_location(member)
                    raise e
            elif taken != "error":
                continue
            else:
                raise EncodeError(
                    "{} member '{}' not found in {}.".format(
                        self.__class__.__name__, name, data
                    )
                )

            values[name] = value

        return values

    def decode(self, data):
        # A member for each component that is there (X.697 27.3.1, 29).
        # One of no member of a type with an extension marker is an
        # addition of a later version, which is left out (X.680 6, 7.1).
        # Of one without, it is left out only when the decoder is told to
        # be lenient, as BER leaves out what is after the members.
        members_of(data)

        if not self.has_extension_marker and not self.lenient:
            for name in data:
                if name not in self.names:
                    raise member_error(
                        "The type has no member of this name.",
                        name,
                        name_at(data, name),
                    )

        values: dict[str, typing.Any] = {}
        # An OPTIONAL or DEFAULT member that is not there may be given as
        # null, if its type has no value that is null (X.697 27.3.4).
        present = {
            member.name
            for member in self.members
            if member.name in data
            and not (
                data[member.name] is None
                and (member.optional or member.has_default())
                and not may_be_null(member)
            )
        }
        missing = missing_members(self.members, self.units, present)

        for member, taken in zip(self.members, missing):
            name = member.name

            if name in present:
                try:
                    if isinstance(member, AnyDefinedBy):
                        value = member.decode(data[name], values)
                    else:
                        value = member.decode(data[name])
                except ErrorWithLocation as e:
                    # Add member location
                    at_value(e, data, name)
                    e.add_location(member)
                    raise e
                values[name] = value
            elif taken == "default":
                values[name] = member.get_default()
            elif taken == "error":
                raise member_error("A member is not found in the object.", name)

        return values

    def __repr__(self):
        return "{}({}, [{}])".format(
            self.__class__.__name__,
            self.name,
            ", ".join([repr(member) for member in self.members]),
        )


class Boolean(Type):
    def __init__(self, name):
        super(Boolean, self).__init__(name, "BOOLEAN")

    def encode(self, data):
        return data

    def decode(self, data):
        return expect(data, bool, "boolean")


class Integer(NamedNumbersMixin, Type):
    def __init__(self, name):
        super(Integer, self).__init__(name, "INTEGER")

    def encode(self, data):
        data = self.to_number(data)

        return data

    def decode(self, data):
        return expect(data, int, "integer")


class Real(Type):
    def __init__(self, name):
        super(Real, self).__init__(name, "REAL")

    def encode(self, data):
        # An integer is written as it is, if a float of 64 bits holds it,
        # if only to the nearest one, as the decoder reads it.
        if isinstance(data, int) and not isinstance(data, bool):
            try:
                float(data)
            except OverflowError:
                raise EncodeError(INTEGER_TOO_LARGE_FOR_REAL) from None

            return data
        # The special values are strings (X.697 23.2).
        elif data == float("inf"):
            return "INF"
        elif data == float("-inf"):
            return "-INF"
        elif math.isnan(data):
            return "NaN"
        elif data == 0 and math.copysign(1.0, data) < 0:
            return "-0"
        else:
            return data

    def decode(self, data):
        if isinstance(data, float):
            # A number is the value it denotes (X.697 23.3), and the digits
            # of -0 or -0.0 that of 0: minus zero is only the string "-0"
            # (X.697 23.1.1, 23.2).
            return 0.0 if data == 0 else data
        elif isinstance(data, int) and not isinstance(data, bool):
            # A number with no fraction is one too (X.697 23.3).
            try:
                return float(data)
            except OverflowError:
                raise DecodeError(TOO_LARGE_FOR_REAL) from None
        elif isinstance(data, Unheld):
            # A REAL is a float of 64 bits here, which never becomes
            # another value.
            if data.large:
                raise DecodeError(TOO_LARGE_FOR_REAL)

            raise DecodeError(
                "The number is not 0 and too close to 0 for a REAL, a float of "
                "64 bits here."
            )
        elif isinstance(data, str) and data in self.SPECIAL:
            return self.SPECIAL[data]
        else:
            raise DecodeError("Expected a JSON number or INF, -INF, NaN or -0.")

    SPECIAL = {
        "INF": float("inf"),
        "-INF": float("-inf"),
        "NaN": float("nan"),
        "-0": -0.0,
    }


class Null(Type):
    def __init__(self, name):
        super(Null, self).__init__(name, "NULL")

    def encode(self, data):
        return data

    def decode(self, data):
        return expect(data, type(None), "null")


class BitString(Type):
    def __init__(self, name, minimum, maximum, has_named_bits=False):
        super(BitString, self).__init__(name, "BIT STRING")
        self.has_named_bits = has_named_bits
        self.set_size_range(minimum, maximum, None)

    def set_size_range(self, minimum, maximum, has_extension_marker):
        if minimum is None and maximum is None:
            self.size = None
        elif minimum == maximum:
            self.size = minimum
        else:
            self.size = None

    def encode(self, data):
        # The bytes of the bits, with those past them 0 (X.697 24.2.1).
        data, number_of_bits = clean_bit_string_value(data, False)

        if self.size is not None:
            # With named bits, trailing 0 bits are added or removed to
            # make the size (X.697 24.2.2).
            if self.has_named_bits:
                trimmed, length = clean_bit_string_value((data, number_of_bits), True)

                if length <= self.size:
                    data = bytes(trimmed).ljust((self.size + 7) // 8, b"\x00")
                    number_of_bits = self.size

            if number_of_bits != self.size:
                raise EncodeError("The BIT STRING is not of its size.")

            return format_bytes(data).upper()

        return {"value": format_bytes(data).upper(), "length": number_of_bits}

    def decode(self, data):
        if self.size is None:
            if isinstance(data, dict):
                # These two members only (X.697 24.3).
                for name in members_of(data):
                    if name not in ("value", "length"):
                        raise member_error(
                            "A BIT STRING has no member of this name.",
                            name,
                            name_at(data, name),
                        )

            if (
                not isinstance(data, dict)
                or not isinstance(data.get("value"), str)
                or not isinstance(data.get("length"), int)
                or isinstance(data["length"], bool)
                or data["length"] < 0
            ):
                raise DecodeError("Expected a value and a length of a BIT STRING.")

            value, number_of_bits = unhexlify(data["value"]), data["length"]
        else:
            value, number_of_bits = unhexlify(expect(data, str, "string")), self.size

        # As many bytes as the bits take.
        if len(value) != (number_of_bits + 7) // 8:
            raise DecodeError("The length of a BIT STRING is not that of its value.")

        return (value, number_of_bits)


class OctetString(Type):
    def __init__(self, name):
        super(OctetString, self).__init__(name, "OCTET STRING")

    def encode(self, data):
        return format_bytes(data).upper()

    def decode(self, data):
        return unhexlify(expect(data, str, "string"))


class ObjectIdentifier(Type):
    def __init__(self, name):
        super(ObjectIdentifier, self).__init__(name, "OBJECT IDENTIFIER")

    def encode(self, data):
        if object_identifier_arcs(data) is None:
            raise EncodeError(
                "Expected an OBJECT IDENTIFIER, but got '{}'.".format(data)
            )

        return data

    def decode(self, data):
        if object_identifier_arcs(data) is None:
            raise DecodeError(
                "Expected an OBJECT IDENTIFIER, but got '{}'.".format(data)
            )

        return data


class Enumerated(Type):
    def __init__(self, name, values, numeric):
        super(Enumerated, self).__init__(name, "ENUMERATED")

        # Written as the name, also with numeric values (X.697 22).
        self.numeric = numeric
        self.numbers = enum_values_as_dict(values)
        self.names = {name: number for number, name in self.numbers.items()}

        if numeric:
            self.values = {k: k for k in self.numbers}
        else:
            self.values = {v: v for v in self.numbers.values()}

        self.has_extension_marker = EXTENSION_MARKER in values

    def format_values(self):
        return format_or(sorted(list(self.values)))

    def encode(self, data):
        try:
            value = self.values[data]
        except KeyError:
            raise EncodeError(
                "Expected enumeration value {}, but got '{}'.".format(
                    self.format_values(), data
                )
            )

        return self.numbers[value] if self.numeric else value

    def decode(self, data):
        # A string, also of an item of a later version (X.697 22).
        expect(data, str, "string")

        if data in self.names:
            return self.names[data] if self.numeric else data
        elif self.has_extension_marker:
            return None
        else:
            raise DecodeError("Expected an enumeration value.")


class Sequence(MembersType):
    def __init__(self, name, members, has_extension_marker=False):
        super(Sequence, self).__init__(name, members, "SEQUENCE", has_extension_marker)


class CharacterString(Sequence):
    """A CHARACTER STRING, as its associated type, which never has a
    data-value-descriptor (X.680 44.5, X.697 39).

    """

    def decode(self, data):
        if "data-value-descriptor" in data if isinstance(data, dict) else False:
            raise DecodeError("A CHARACTER STRING has no data-value-descriptor.")

        return super().decode(data)


class SequenceOf(Type):
    def __init__(self, name, element_type):
        super(SequenceOf, self).__init__(name, "SEQUENCE OF")
        self.element_type = element_type

    def encode(self, data):
        return in_items(self.element_type.encode, data)

    def decode(self, data):
        expect(data, list, "array")
        offsets = getattr(data, "item_at", None)

        return in_items(
            self.element_type.decode,
            data,
            None if offsets is None else offsets.__getitem__,
        )

    def __repr__(self):
        return "SequenceOf({}, {})".format(self.name, self.element_type)


class Set(MembersType):
    def __init__(self, name, members, has_extension_marker=False):
        super(Set, self).__init__(name, members, "SET", has_extension_marker)


class SetOf(Type):
    def __init__(self, name, element_type):
        super(SetOf, self).__init__(name, "SET OF")
        self.element_type = element_type

    def encode(self, data):
        return in_items(self.element_type.encode, data)

    def decode(self, data):
        expect(data, list, "array")
        offsets = getattr(data, "item_at", None)

        return in_items(
            self.element_type.decode,
            data,
            None if offsets is None else offsets.__getitem__,
        )

    def __repr__(self):
        return "SetOf({}, {})".format(self.name, self.element_type)


class Choice(Type):
    def __init__(self, name, members, has_extension_marker):
        super(Choice, self).__init__(name, "CHOICE")
        self.members = members
        self.name_to_member = {member.name: member for member in self.members}
        self.has_extension_marker = has_extension_marker

    def format_names(self):
        return format_or(sorted([member.name for member in self.members]))

    def encode(self, data):
        try:
            member = self.name_to_member[data[0]]
        except KeyError:
            raise EncodeError(
                "Expected choice {}, but got '{}'.".format(self.format_names(), data[0])
            )
        try:
            return {member.name: member.encode(data[1])}
        except ErrorWithLocation as e:
            # Add member location
            e.add_location(member)
            raise e

    def decode(self, data):
        # An object of exactly one member (X.697 31.3.1).
        if not members_of(data):
            raise DecodeError("Expected an alternative of the CHOICE.")

        if len(data) > 1:
            raise DecodeError("Expected one alternative of the CHOICE, not more.")

        name, value = next(iter(data.items()))

        if name in self.name_to_member:
            member = self.name_to_member[name]
        elif self.has_extension_marker:
            # An alternative of a later version (X.680 6, 7.2).
            return (None, None)
        else:
            raise DecodeError("Expected a name of an alternative of the CHOICE.")
        try:
            return (name, member.decode(value))
        except ErrorWithLocation as e:
            # Add member location
            at_value(e, data, name)
            e.add_location(member)
            raise e

    def __repr__(self):
        return "Choice({}, [{}])".format(
            self.name, ", ".join([repr(member) for member in self.members])
        )


class UTF8String(StringType):
    pass


class NumericString(StringType):
    pass


class PrintableString(StringType):
    pass


class IA5String(StringType):
    pass


class VisibleString(StringType):
    pass


class GeneralString(StringType):
    pass


class BMPString(StringType):
    pass


class GraphicString(StringType):
    pass


class UniversalString(StringType):
    pass


class TeletexString(StringType):
    pass


class VideotexString(StringType):
    pass


class ObjectDescriptor(GraphicString):
    pass


class UTCTime(StringType):
    def encode(self, data):
        return utc_time_from_datetime(data)

    def decode(self, data):
        return read_or(TIME, utc_time_to_datetime, expect(data, str, "string"))


class GeneralizedTime(StringType):
    def encode(self, data):
        return generalized_time_from_datetime(data)

    def decode(self, data):
        return read_or(TIME, generalized_time_to_datetime, expect(data, str, "string"))


class Date(StringType):
    def encode(self, data):
        return str(data)

    def decode(self, data):
        text = expect(data, str, "string")

        return read_or(
            TIME, lambda: datetime.date(*time.strptime(text, "%Y-%m-%d")[:3])
        )


class TimeOfDay(StringType):
    def encode(self, data):
        check_local_time(data)

        return str(data)

    def decode(self, data):
        text = expect(data, str, "string")

        return read_or(
            TIME, lambda: datetime.time(*time.strptime(text, "%H:%M:%S")[3:6])
        )


class Duration(StringType):
    def encode(self, data):
        validate_duration(data)
        return data

    def decode(self, data):
        read_or("Invalid DURATION.", validate_duration, expect(data, str, "string"))
        return data


class DateTime(StringType):
    def encode(self, data):
        check_local_time(data)

        return str(data).replace(" ", "T")

    def decode(self, data):
        text = expect(data, str, "string")

        return read_or(
            TIME,
            lambda: datetime.datetime(*time.strptime(text, "%Y-%m-%dT%H:%M:%S")[:6]),
        )


class Any(Type):
    """An ANY or an open type, which is encoded as the value of the type it
    is (X.697 41), and so can not be without it.

    """

    def __init__(self, name):
        super(Any, self).__init__(name, "ANY")

    def encode(self, _data):
        raise NotImplementedError(
            "JER needs the type of the value of an ANY or an open type."
        )

    def decode(self, _data):
        raise NotImplementedError(
            "JER needs the type of the value of an ANY or an open type."
        )


class AnyDefinedBy(Any):
    """An ANY DEFINED BY. With choices, it is the value of the type of the
    choice of the value of the member it names, which the SEQUENCE or SET
    it is a member of gives as `values`. Without, it is an ANY.

    """

    def __init__(self, name, type_member, choices):
        super(AnyDefinedBy, self).__init__(name)
        self.type_name = "ANY DEFINED BY"
        self.type_member = type_member
        self.choices = choices

    def choice(self, values):
        try:
            return self.choices[values[self.type_member]]
        except (KeyError, TypeError):
            return None

    def bad_choice(self, values):
        return "Bad AnyDefinedBy choice {}.".format(
            (values or {}).get(self.type_member)
        )

    def encode(self, data, values=None):
        if not self.choices:
            return super(AnyDefinedBy, self).encode(data)

        choice = self.choice(values)

        if choice is None:
            raise EncodeError(self.bad_choice(values))

        return choice.encode(data)

    def decode(self, data, values=None):
        if not self.choices:
            return super(AnyDefinedBy, self).decode(data)

        choice = self.choice(values)

        if choice is None:
            raise DecodeError(self.bad_choice(values))

        return choice.decode(data)


class Recursive(compiler.Recursive, Type):
    def __init__(self, name, type_name, module_name):
        super(Recursive, self).__init__(name, "RECURSIVE")
        self.type_name = type_name
        self.module_name = module_name
        self._inner: typing.Any = None

    def set_inner_type(self, inner):
        self._inner = inner

    def encode(self, data):
        return self._inner.encode(data)

    def decode(self, data):
        return self._inner.decode(data)


class CompiledType(compiler.CompiledType):
    def encode(self, data, indent=None):
        try:
            dictionary = self._type.encode(data)
        except ErrorWithLocation as e:
            # Add member location
            e.add_location(self._type)
            raise e

        if indent is None:
            string = json.dumps(dictionary, separators=(",", ":"))
        else:
            string = json.dumps(dictionary, indent=indent)

        return string.encode("utf-8")

    @reports_decode_errors
    def decode(self, data):
        # Read as fast as it can be, and if there is an error, again, with
        # where each value is, to tell where it is.
        try:
            return self._type.decode(json_loads(data.decode("utf-8")))
        except NotImplementedError:
            raise
        except Exception:
            pass

        return self.decode_telling_where(data)

    def decode_telling_where(self, data):
        """`decode()` of `data` as the runtime for Rust reads it, with an
        error where it is, in bytes of `data`.

        """

        try:
            at, value = parse(data)

            try:
                return self._type.decode(value)
            except DecodeError as e:
                if e.offset is None:
                    e.offset = at

                raise
        except ErrorWithLocation as e:
            # Add member location
            if isinstance(e, DecodeError):
                e.offset_in_message = False

            e.add_location(self._type)
            raise e


class Compiler(compiler.Compiler):
    def __init__(self, specification, numeric_enums=False, lenient=False):
        super().__init__(specification, numeric_enums)
        self._lenient = lenient

    def process_type(self, type_name, type_descriptor, module_name):
        compiled_type = self.compile_type(type_name, type_descriptor, module_name)

        return CompiledType(compiled_type)

    def compile_type(self, name, type_descriptor, module_name):
        module_name = self.get_module_name(type_descriptor, module_name)
        type_name = type_descriptor["type"]

        compiled: Type
        if type_name == "SEQUENCE":
            compiled = Sequence(
                name, *self.compile_members(type_descriptor["members"], module_name)
            )
        elif type_name == "SEQUENCE OF":
            compiled = SequenceOf(
                name, self.compile_type("", type_descriptor["element"], module_name)
            )
        elif type_name == "SET":
            compiled = Set(
                name, *self.compile_members(type_descriptor["members"], module_name)
            )
        elif type_name == "SET OF":
            compiled = SetOf(
                name, self.compile_type("", type_descriptor["element"], module_name)
            )
        elif type_name == "CHOICE":
            compiled = Choice(
                name, *self.compile_members(type_descriptor["members"], module_name)
            )
        elif type_name == "INTEGER":
            compiled = Integer(name)
            compiled.named_numbers = self.get_named_numbers(
                type_descriptor, module_name
            )
        elif type_name == "REAL":
            compiled = Real(name)
        elif type_name == "ENUMERATED":
            compiled = Enumerated(
                name,
                self.get_enum_values(type_descriptor, module_name),
                self._numeric_enums,
            )
        elif type_name == "BOOLEAN":
            compiled = Boolean(name)
        elif type_name == "OBJECT IDENTIFIER":
            compiled = ObjectIdentifier(name)
        elif type_name == "OCTET STRING":
            compiled = OctetString(name)
        elif type_name == "TeletexString":
            compiled = TeletexString(name)
        elif type_name == "VideotexString":
            compiled = VideotexString(name)
        elif type_name == "NumericString":
            compiled = NumericString(name)
        elif type_name == "PrintableString":
            compiled = PrintableString(name)
        elif type_name == "IA5String":
            compiled = IA5String(name)
        elif type_name == "VisibleString":
            compiled = VisibleString(name)
        elif type_name == "GeneralString":
            compiled = GeneralString(name)
        elif type_name == "DATE":
            compiled = Date(name)
        elif type_name == "TIME-OF-DAY":
            compiled = TimeOfDay(name)
        elif type_name == "DATE-TIME":
            compiled = DateTime(name)
        elif type_name == "DURATION":
            compiled = Duration(name)
        elif type_name == "UTF8String":
            compiled = UTF8String(name)
        elif type_name == "BMPString":
            compiled = BMPString(name)
        elif type_name == "GraphicString":
            compiled = GraphicString(name)
        elif type_name == "UTCTime":
            compiled = UTCTime(name)
        elif type_name == "UniversalString":
            compiled = UniversalString(name)
        elif type_name == "GeneralizedTime":
            compiled = GeneralizedTime(name)
        elif type_name == "BIT STRING":
            minimum, maximum, _ = self.get_size_range(type_descriptor, module_name)
            compiled = BitString(
                name, minimum, maximum, "named-bits" in type_descriptor
            )
        elif type_name in ["ANY", "OpenType"]:
            # An open type needs the type of its value (X.697 41, X.693 8.5).
            compiled = Any(name)
        elif type_name == "ANY DEFINED BY":
            choices = {}

            for key, value in type_descriptor["choices"].items():
                choices[key] = self.compile_type(key, value, module_name)

            compiled = AnyDefinedBy(name, type_descriptor["value"], choices)
        elif type_name == "NULL":
            compiled = Null(name)
        elif type_name == "EXTERNAL":
            members, _ = self.compile_members(
                self.external_type_descriptor()["members"], module_name
            )
            compiled = Sequence(name, members)
        elif type_name == "CHARACTER STRING":
            # Its associated type (X.680 44.5).
            members, _ = self.compile_members(
                self.character_string_type_descriptor()["members"], module_name
            )
            compiled = CharacterString(name, members)
        elif type_name == "ObjectDescriptor":
            compiled = ObjectDescriptor(name)
        else:
            if type_name in self.types_backtrace:
                compiled = Recursive(name, type_name, module_name)
                self.recursive_types.append(compiled)
            else:
                compiled = self.compile_user_type(name, type_name, module_name)
                compiled = self.with_own_constraints(
                    compiled, type_descriptor, module_name
                )

        if self._lenient and isinstance(compiled, MembersType):
            compiled.lenient = True

        if isinstance(compiled, MembersType) and type_name in ("SEQUENCE", "SET"):
            compiled.units = addition_units(type_descriptor["members"])

        return compiled


class JERCodec(Codec):
    @staticmethod
    def compile_dict(specification, numeric_enums=False, lenient=False):
        return Compiler(specification, numeric_enums, lenient).process()

    @staticmethod
    def decode_full_length(data):
        return decode_full_length(data)


def decode_full_length(_data):
    raise DecodeError("Decode length is not supported for this codec.")
