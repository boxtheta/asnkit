# Copyright (c) 2025 BoxTheta
# Copyright (c) 2017-2019 Erik Moqvist
#
# SPDX-License-Identifier: MIT

import functools
import importlib
import re
from datetime import datetime, timedelta, timezone
from typing import Any, List

from ..errors import ConstraintsError as _ConstraintsError
from ..errors import DecodeError as _DecodeError
from ..errors import EncodeError as _EncodeError
from ..errors import Error
from . import depth


class BaseType(object):
    """
    Base Type class containing common functionality between all codecs
    """

    def __init__(self, name: str, type_name: str) -> None:
        self.name = name
        self.type_name = type_name
        self.optional = False
        self.default: Any = None
        # Whether it has a default, which is None of a NULL.
        self.defaulted = False
        # Whether the value of its default is known, which it is not of an
        # UnsupportedValue: the member is still a DEFAULT member on the
        # wire, but may be left out, and is then not in the value decoded.
        self.default_known = True

    def set_default(self, value: Any) -> None:
        self.default = value
        self.defaulted = True
        self.default_known = True

    def set_unknown_default(self) -> None:
        self.default = None
        self.defaulted = True
        self.default_known = False

    def get_default(self) -> Any:
        return self.default

    def has_default(self) -> bool:
        return self.defaulted

    def has_known_default(self) -> bool:
        return self.defaulted and self.default_known

    def is_default(self, value: Any) -> bool:
        return self.has_known_default() and self.same(value, self.default)

    def same(self, a: Any, b: Any, depth: int = 0) -> bool:
        """Whether two values of the type are the same abstract value, as
        those of most types are when they are equal."""

        return bool(a == b)

    def encode(self, *args: Any, **kwargs: Any) -> Any:
        raise NotImplementedError("To be implemented by subclasses.")

    def decode(self, *args: Any, **kwargs: Any) -> Any:
        raise NotImplementedError("To be implemented by subclasses.")

    def __repr__(self) -> str:
        return "{}({})".format(self.__class__.__name__, self.name)

    def type_label(self) -> str:
        return (
            "{}({})".format(self.type_name, self.name) if self.name else self.type_name
        )


class ErrorWithLocation(Exception):
    """
    Mixin for Error classes which have location list
    """

    def __init__(self, message: str, location: BaseType | None = None) -> None:
        """

        :param str message:
        :param BaseType location: Type error occured for
        """
        self.message = message
        self.location: List[BaseType] = [location] if location else []
        # The location the error was made with, which what raised it may
        # add again. The same type added again after is a level of a
        # value of a type in itself.
        self._made_at = location

    def add_location(self, element: BaseType) -> None:
        """
        Add location data for element
        :param BaseType element:
        :return:
        """
        made_at = self._made_at
        self._made_at = None

        # Don't add name if it is blank (for SEQUENCE OF, SET OF etc)
        if not getattr(element, "no_error_location", False) and element is not made_at:
            self.location.append(element)

    @property
    def location_str(self) -> str:
        # An item of a SEQUENCE OF or a SET OF is after what it is in, as
        # L[1], as the other runtimes have it.
        text = ""

        for loc in self.location[::-1]:
            if not loc.name:
                continue
            elif text and not loc.name.startswith("["):
                text += "."

            text += loc.name

        return text

    def __str__(self) -> str:
        if self.location:
            return "{}: {}".format(self.location_str, self.message)
        else:
            return self.message


class EncodeError(ErrorWithLocation, _EncodeError):
    """General ASN.1 encode error."""

    pass


class Item(BaseType):
    """The item `index` of a SEQUENCE OF or a SET OF, as a location of an
    error.

    """

    def __init__(self, index: int) -> None:
        super().__init__("[{}]".format(index), "item")


def in_items(code: Any, items: Any, at: Any = None) -> List[Any]:
    """`code` of each of `items`, with the index of the one an error is
    of in its location, and if `at` is given, the offset `at(index)` of
    that item as the offset of a `DecodeError` that has none yet.

    """

    done = []

    for index, item in enumerate(items):
        try:
            done.append(code(item))
        except ErrorWithLocation as e:
            if at is not None and isinstance(e, DecodeError) and e.offset is None:
                e.offset = at(index)

            e.add_location(Item(index))
            raise e

    return done


def read_or(message: str, read: Any, *args: Any) -> Any:
    """What `read` makes of `args`, a text of a value it reads, of which
    what is not one of a value is a `DecodeError` of `message`, as in the
    other runtimes, and not the error it gives.

    """

    try:
        return read(*args)
    except _DecodeError:
        raise
    except (ValueError, OverflowError, Error):
        raise DecodeError(message) from None


def missing_members(members: Any, units: Any, present: Any) -> List[str]:
    """How each of `members` is taken if a value does not have it,
    `present` telling which names the value has, in JER and XER:
    "absent", "default" or "error". `units` are the indexes in `members`
    of each addition, of a member or of the members of a group. The value
    has the additions up to the last it has as the root members, each
    OPTIONAL, DEFAULT or there, those of the group of that one too (X.680
    25.13, 25.15), and none after it: it is of the version before them,
    in which they are not, and so have no defaults either.

    """

    def of(member: Any) -> str:
        if member.optional or (member.has_default() and not member.has_known_default()):
            return "absent"
        elif member.has_known_default():
            return "default"
        else:
            return "error"

    taken = [of(member) for member in members]
    last = None

    for number, unit in enumerate(units):
        if any(members[index].name in present for index in unit):
            last = number

    for number, unit in enumerate(units):
        if last is None or number > last:
            for index in unit:
                taken[index] = "absent"

    return taken


class NamedNumbersMixin(object):
    """An INTEGER, which can be given by the name of any of its named
    numbers when encoding. It is always a number when decoded.

    """

    named_numbers: Any = None

    def to_number(self, data: Any) -> Any:
        if not isinstance(data, str):
            return data

        try:
            return self.named_numbers[data]
        except (KeyError, TypeError):
            raise EncodeError(
                "Expected an integer or a named number, but got '{}'.".format(data)
            )

    def same(self, a: Any, b: Any, depth: int = 0) -> bool:
        # Each as the number it is, also by the name of a named number.
        try:
            return bool(self.to_number(a) == self.to_number(b))
        except EncodeError:
            return False


class DecodeError(ErrorWithLocation, _DecodeError):
    """
    General ASN.1 decode error with error location in the message.

    `offset` is where in the data the error is: in bits for PER and UPER,
    and in bytes for the other codecs. For JER and XER, it is in bytes of
    the UTF-8 of the text, where the runtimes for Rust and the JVM have it
    too: of JER, where the JSON is found not to be JSON, the quote of the
    name of a member that the type does not have or that is given twice,
    the object a member is not found in, and else the first byte of the
    value that is wrong; of XER, the `<` of the start tag of the element
    that is wrong or that a member is not found in, where what XER does
    not have begins, and the first thing XML does not allow in what is
    not XML. In both, at the end of the data if it ends too soon.

    """

    # Whether `str()` tells the offset, which that of an error of JER and
    # XER does not, as the other runtimes have their messages.
    offset_in_message = True

    def __init__(
        self,
        message: str,
        offset: int | None = None,
        location: BaseType | None = None,
    ) -> None:
        """

        :param str message: Message for error
        :param int offset: Data offset at which error occurred. Can be bits or bytes depending on codec
        :param BaseType location: Element in which error occurred
        """
        super(DecodeError, self).__init__(message, location=location)
        self.offset = offset

    def __str__(self) -> str:
        if self.location:
            _str = "{}: {}".format(self.location_str, self.message)
        else:
            _str = self.message
        if self.offset is not None and self.offset_in_message:
            _str += self.get_offset_message()
        return _str

    def get_offset_message(self) -> str:
        """
        Get offset details to add to error message
        :return:
        """
        return " (At offset: {})".format(self.offset)


_OBJECT_IDENTIFIER = re.compile(r"[0-9]+(?:\.[0-9]+)+\Z")


def object_identifier_arcs(text: Any) -> List[int] | None:
    """The arcs of an OBJECT IDENTIFIER written as `1.2.840`, or None if
    it is not one: two arcs or more, of digits, the first 0, 1 or 2 and
    the second below 40 under 0 and 1 (X.660 6.2), as they are read back
    as other arcs if not.

    """

    if not isinstance(text, str) or _OBJECT_IDENTIFIER.match(text) is None:
        return None

    # Arcs of more digits than an int is made from fail, as any too large.
    try:
        arcs = [int(arc) for arc in text.split(".")]
    except ValueError:
        return None

    if arcs[0] > 2 or (arcs[0] < 2 and arcs[1] >= 40):
        return None

    # A subidentifier is of at most 127 bits, as the runtime for Rust
    # reads them.
    if any(arc >> 127 for arc in [40 * arcs[0] + arcs[1]] + arcs[2:]):
        return None

    return arcs


def reports_decode_errors(decode: Any) -> Any:
    """Makes a `decode()` of a compiled type raise a `DecodeError` for
    data that is not what its codec writes, whatever went wrong on the
    way: what is decoded may be anything, and whoever decodes it catches
    the errors of this package.

    What a codec does not support is still a `NotImplementedError`, and
    a `RecursionError` is still one: data nested too deeply is refused
    before, as `depth` tells, and the recursion limit of Python is then
    lower than a value within the limit takes, which is not of the data.

    """

    @functools.wraps(decode)
    def wrapper(self: Any, data: Any) -> Any:
        try:
            return decode(self, data)
        except depth.TooDeep:
            return getattr(depth.again(self), decode.__name__)(data)
        except (Error, NotImplementedError, RecursionError):
            raise
        except Exception as error:
            raise DecodeError(
                "Malformed data: {}: {}".format(type(error).__name__, error),
                location=self._type,
            ) from error

    return wrapper


class ConstraintsError(ErrorWithLocation, _ConstraintsError):
    """
    General ASN.1 constraints error with error location in the message.
    """

    pass


class OutOfDataError(DecodeError):
    """
    Error for when trying to read data beyond length of type
    """

    def __init__(self, offset_bits: int, location: BaseType | None = None) -> None:
        super(OutOfDataError, self).__init__(
            "out of data", offset=offset_bits, location=location
        )

    def get_offset_message(self) -> str:
        """
        Get offset details to add to error message
        :return:
        """
        return " (At bit offset: {})".format(self.offset)


# A GeneralizedTime: the date and the hour, then the minute and the
# second or not, a fraction of the last of them or not, and the offset
# or not (X.680 46.3).
_GENERALIZED_TIME = re.compile(
    r"(\d{4})(\d{2})(\d{2})(\d{2})(?:(\d{2})(\d{2})?)?(?:[.,](\d+))?"
    r"(Z|[+-]\d{2}(?:\d{2})?)?\Z",
    re.ASCII,
)


def _parse_generalized_time(string: str) -> datetime:
    match = _GENERALIZED_TIME.match(string)

    if match is None:
        raise ValueError

    year, month, day, hour, minute, second, fraction, offset = match.groups()

    # A fraction is one of the hour, the minute or the second, as
    # microseconds rounded down. The digits past the 20th are less than a
    # microsecond, and are not looked at.
    if minute is None:
        unit = 3_600_000_000
    elif second is None:
        unit = 60_000_000
    else:
        unit = 1_000_000

    if fraction is None:
        microseconds = 0
    else:
        digits = fraction[:20]
        microseconds = int(digits) * unit // 10 ** len(digits)

    minutes = int(minute or 0) + microseconds // 60_000_000
    microseconds %= 60_000_000
    seconds = int(second or 0) + microseconds // 1_000_000

    if offset is None:
        tzinfo = None
    elif offset == "Z":
        tzinfo = timezone(timedelta(hours=0))
    else:
        hours = int(offset[1:3])
        offset_minutes = int(offset[3:5] or 0)

        if hours > 23 or offset_minutes > 59:
            raise ValueError

        sign = -1 if offset[0] == "-" else 1
        tzinfo = timezone(timedelta(minutes=sign * (hours * 60 + offset_minutes)))

    return datetime(
        int(year),
        int(month),
        int(day),
        int(hour),
        minutes,
        seconds,
        microseconds % 1_000_000,
        tzinfo=tzinfo,
    )


def check_local_time(value: Any) -> None:
    """Check that `value`, a ``datetime.time`` or a ``datetime.datetime``,
    is one of a TIME-OF-DAY or a DATE-TIME, which are a local time to the
    second (X.680 38.4.2, 38.4.3).

    """

    if value.microsecond != 0 or value.tzinfo is not None:
        raise EncodeError(
            "A TIME-OF-DAY or a DATE-TIME has no fraction of a second and no offset."
        )


def format_or(items: List[Any]) -> str:
    """Return a string of comma separated items, with the last to items
    separated by "or".

    [1, 2, 3] -> "1, 2 or 3"

    """

    formatted_items = []

    for item in items:
        try:
            item = "'" + item + "'"
        except TypeError:
            item = str(item)

        formatted_items.append(item)

    if len(items) == 1:
        return formatted_items[0]
    else:
        return "{} or {}".format(", ".join(formatted_items[:-1]), formatted_items[-1])


def utc_time_to_datetime(string: str) -> datetime:
    """Convert given ASN.1 UTC time string `string` to a
    ``datetime.datetime`` object.

    """

    length = len(string)

    try:
        if string[-1] == "Z":
            if length == 11:
                return datetime.strptime(string[:-1], "%y%m%d%H%M")
            elif length == 13:
                return datetime.strptime(string[:-1], "%y%m%d%H%M%S")
            else:
                raise ValueError
        elif length == 15:
            return datetime.strptime(string, "%y%m%d%H%M%z")
        elif length == 17:
            return datetime.strptime(string, "%y%m%d%H%M%S%z")
        else:
            raise ValueError
    except (ValueError, IndexError):
        raise Error("Expected a UTC time string, but got '{}'.".format(string))


def utc_time_from_datetime(date: datetime, *, with_seconds: bool = False) -> str:
    """Convert given ``datetime.datetime`` object `date` to an ASN.1 UTC
    time string.

    The seconds are left out if they are zero, unless `with_seconds` is
    ``True``, as the text codecs write them.

    """

    fmt = "%y%m%d%H%M"

    if with_seconds or date.second > 0:
        fmt += "%S"

    if date.tzinfo is None:
        fmt += "Z"
    else:
        fmt += "%z"

    return date.strftime(fmt)


def restricted_utc_time_to_datetime(string: str) -> datetime:
    """Convert given restricted ASN.1 UTC time string `string` to a
    ``datetime.datetime`` object.

    """

    try:
        if string[-1] != "Z":
            raise ValueError

        if len(string) != 13:
            raise ValueError

        return datetime.strptime(string[:-1], "%y%m%d%H%M%S")
    except (ValueError, IndexError):
        raise Error(
            "Expected a restricted UTC time string, but got '{}'.".format(string)
        )


def restricted_utc_time_from_datetime(date: datetime) -> str:
    """Convert given ``datetime.datetime`` object `date` to an restricted
    ASN.1 UTC time string.

    """

    offset = date.utcoffset()

    if offset is not None:
        date -= offset

    return date.strftime("%y%m%d%H%M%S") + "Z"


def generalized_time_to_datetime(string: str) -> datetime:
    """Convert given ASN.1 generalized time string `string` to a
    ``datetime.datetime`` object.

    """

    try:
        return _parse_generalized_time(string)
    except (ValueError, IndexError):
        raise Error("Expected a generalized time string, but got '{}'.".format(string))


def generalized_time_from_datetime(
    date: datetime, *, with_seconds: bool = False
) -> str:
    """Convert given ``datetime.datetime`` object `date` to an ASN.1
    generalized time string.

    The seconds are left out if they and the fraction are zero, unless
    `with_seconds` is ``True``, as the text codecs write them.

    """

    # A fraction after the minute would be one of a minute (X.680 46.3).
    if date.microsecond > 0:
        string = date.strftime("%Y%m%d%H%M%S.%f").rstrip("0")
    elif with_seconds or date.second > 0:
        string = date.strftime("%Y%m%d%H%M%S")
    else:
        string = date.strftime("%Y%m%d%H%M")

    if date.tzinfo is not None:
        if date.utcoffset():
            string += date.strftime("%z")
        else:
            string += "Z"

    return string


def restricted_generalized_time_to_datetime(string: str) -> datetime:
    """Convert given restricted ASN.1 generalized time string `string` to
    a ``datetime.datetime`` object.

    """

    try:
        if string[-1] != "Z":
            raise ValueError

        if "." in string:
            if string[-2] == "0":
                raise ValueError

            if string[14] != ".":
                raise ValueError
        elif len(string) != 15:
            raise ValueError

        # The `Z` is read as UTC, as in any other GeneralizedTime.
        return _parse_generalized_time(string)
    except (ValueError, IndexError):
        raise Error(
            "Expected a restricted generalized time string, but got '{}'.".format(
                string
            )
        )


def restricted_generalized_time_from_datetime(date: datetime) -> str:
    """Convert given ``datetime.datetime`` object `date` to an restricted
    ASN.1 generalized time string.

    """

    offset = date.utcoffset()

    if offset is not None:
        date -= offset

    if date.microsecond > 0:
        string = date.strftime("%Y%m%d%H%M%S.%f").rstrip("0")
    else:
        string = date.strftime("%Y%m%d%H%M%S")

    return string + "Z"


def bmp_string_encode(text: str) -> bytes:
    """A BMPString in the 2-octet form, of which each character is in the
    BMP (X.690 8.23.8, X.696 27.4).

    """

    for character in text:
        if ord(character) > 0xFFFF:
            raise EncodeError(
                "Expected a character in the BMP, but got U+{:04X}.".format(
                    ord(character)
                )
            )

    return text.encode("utf-16-be")


# What the octets of a restricted character string are not when they
# are not its characters, by the encoding of its characters, in the
# words of the other runtimes. Latin-1 is any octets.
_NOT_THE_STRING = {
    "utf-8": "The string is not UTF-8.",
    "ascii": "The string is not ASCII.",
    "utf-16-be": "The string is not a BMPString.",
    "utf-32-be": "The string is not UTF-32.",
}


def string_text(encoding: str, data: bytes | bytearray, offset: int | None) -> str:
    """The text of a restricted character string of the octets `data`,
    its characters in `encoding`, as BER, DER, OER, PER and UPER have
    them. Octets that are not its characters are a `DecodeError` at
    `offset`, as the other runtimes have it. A surrogate is not a
    character, and a BMPString is in the 2-octet form, of which each
    character is in the BMP (X.690 8.23.8, X.696 27.4).

    """

    try:
        text = bytes(data).decode(encoding)
    except UnicodeDecodeError:
        raise DecodeError(_NOT_THE_STRING[encoding], offset) from None

    # A pair of surrogates is one character of UTF-16, but two that are
    # not characters of a BMPString.
    if encoding == "utf-16-be" and 2 * len(text) != len(data):
        raise DecodeError(_NOT_THE_STRING[encoding], offset)

    return text


def format_bytes(tag: bytes | bytearray) -> str:
    """
    Format tag as hex string
    :param bytes tag:
    :return:
    """
    return tag.hex()


# A codec is imported when first used, by name or as an attribute of
# this package.
_SUBMODULES = [
    "ber",
    "codec",
    "compiler",
    "constraints_checker",
    "der",
    "gser",
    "jer",
    "oer",
    "per",
    "permitted_alphabet",
    "type_checker",
    "uper",
    "xer",
]


def __getattr__(name: str) -> Any:
    if name in _SUBMODULES:
        return importlib.import_module("." + name, __name__)

    raise AttributeError("module '{}' has no attribute '{}'".format(__name__, name))
