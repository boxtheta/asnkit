# Copyright (c) 2025 BoxTheta
# Copyright (c) 2017-2019 Erik Moqvist
#
# SPDX-License-Identifier: MIT

"""Basic Encoding Rules (BER) codec."""

import binascii
import datetime
import math
import re
import time
from copy import copy
import typing

from .duration import validate_duration
from asnkitrt.codecs.codec import Codec

from ..constants import EXTENSION_MARKER
from . import (
    check_local_time,
    NamedNumbersMixin,
    BaseType,
    bmp_string_decode,
    bmp_string_encode,
    DecodeError,
    EncodeError,
    ErrorWithLocation,
    Item,
    compiler,
    format_bytes,
    format_or,
    generalized_time_from_datetime,
    generalized_time_to_datetime,
    utc_time_from_datetime,
    utc_time_to_datetime,
    reports_decode_errors,
    object_identifier_arcs,
)
from . import depth
from .compiler import (
    enum_values_as_dict,
    same_bits,
    same_choice,
    same_items,
    same_members,
    same_real,
)


class Class(object):
    UNIVERSAL = 0x00
    APPLICATION = 0x40
    CONTEXT_SPECIFIC = 0x80
    PRIVATE = 0xC0


class Encoding(object):
    PRIMITIVE = 0x00
    CONSTRUCTED = 0x20


class Tag(object):
    END_OF_CONTENTS = 0x00
    BOOLEAN = 0x01
    INTEGER = 0x02
    BIT_STRING = 0x03
    OCTET_STRING = 0x04
    NULL = 0x05
    OBJECT_IDENTIFIER = 0x06
    OBJECT_DESCRIPTOR = 0x07
    EXTERNAL = 0x08
    REAL = 0x09
    ENUMERATED = 0x0A
    EMBEDDED_PDV = 0x0B
    UTF8_STRING = 0x0C
    RELATIVE_OID = 0x0D
    SEQUENCE = 0x10
    SET = 0x11
    NUMERIC_STRING = 0x12
    PRINTABLE_STRING = 0x13
    T61_STRING = 0x14
    VIDEOTEX_STRING = 0x15
    IA5_STRING = 0x16
    UTC_TIME = 0x17
    GENERALIZED_TIME = 0x18
    GRAPHIC_STRING = 0x19
    VISIBLE_STRING = 0x1A
    GENERAL_STRING = 0x1B
    UNIVERSAL_STRING = 0x1C
    CHARACTER_STRING = 0x1D
    BMP_STRING = 0x1E
    DATE = 0x1F
    TIME_OF_DAY = 0x20
    DATE_TIME = 0x21
    DURATION = 0x22


END_OF_CONTENTS_OCTETS = b"\x00\x00"
TAG_MISMATCH = object()


def flatten(items):
    """
    Flatten irregular nested list
    :param items:
    :return:
    """
    if isinstance(items, (list, tuple)):
        return [a for i in items for a in flatten(i)]
    else:
        return [items]


def canonical_tag_key(data, offset):
    """The tag at given offset, as bytes that sort in the canonical order of
    tags (X.680 8.6): the class, and then the number.

    """

    end = offset + 1

    if data[offset] & 0x1F == 0x1F:
        while end < len(data) and data[end] & 0x80:
            end += 1

        end += 1

    return bytes([data[offset] & ~Encoding.CONSTRUCTED & 0xFF]) + bytes(
        data[offset + 1 : end]
    )


def is_end_of_data(data, offset, end_offset):
    # Detect end of data
    if end_offset is not None:
        if offset >= end_offset:
            return True, offset

    elif detect_end_of_contents_tag(data, offset):
        return True, offset + 2

    return False, offset


def detect_end_of_contents_tag(data, offset):
    """
    Determine whether end of contents tag is present at offset in data
    :param bytes data:
    :param int offset:
    :return:
    """
    two_bytes = data[offset : offset + 2]
    if two_bytes == END_OF_CONTENTS_OCTETS:
        return True
    # Detect missing data
    elif len(two_bytes) != 2:
        raise OutOfByteDataError(
            "Ran out of data when trying to find End of Contents tag for indefinite length field",
            offset=offset,
        )
    else:
        return False


def check_within(offset, end_offset):
    """Checks that what is in contents up to given end offset, if there
    is one, does not end after it, at given offset.

    """

    if end_offset is not None and offset > end_offset:
        raise OutOfByteDataError(
            "Expected the contents to end at offset {}, but what is in them "
            "ends at {}.".format(end_offset, offset),
            offset=end_offset,
        )


def check_decode_error(asn_type, decoded_value, data, offset):
    """
    Checks if decode result corresponds to TAG_MISMATCH, if so, raise DecodeTagError
    :return:
    """
    if decoded_value == TAG_MISMATCH:
        raise DecodeTagError(asn_type, data, offset, location=asn_type)


class MissingMandatoryFieldError(DecodeError):
    """
    Error for when there is no data for a mandatory field member
    """

    def __init__(self, member, offset):
        super().__init__(
            "{} is missing and has no default value".format(member),
            offset=offset,
            location=member,
        )


class OutOfByteDataError(DecodeError):
    """
    Error for when running out of / missing data missing when attempting to decode
    """

    pass


class MissingDataError(OutOfByteDataError):
    """
    Special variant of OutOfByteDataError for when remaining data length is less than decoded element length
    """

    def __init__(self, message, offset, expected_length, location=None):
        super().__init__(message, offset, location=location)
        self.expected_length = expected_length


class DecodeTagError(DecodeError):
    """
    ASN.1 tag decode error for BER and DER codecs
    """

    def __init__(self, asn_type, data, offset, location=None):
        """

        :param StandardDecodeMixin, Type asn_type: ASN type instance error occurred for
        :param bytes data: ASN data
        :param int offset:
        :param str location: Name of ASN1 element error occurred in
        """
        self.actual_tag = format_bytes(
            read_tag(data, offset)
            if asn_type.tag_len is None
            else data[offset : offset + asn_type.tag_len]
        )
        self.asn_type = asn_type
        tag = asn_type.format_tag()
        message = "Expected {} with {}, but got '{}'.".format(
            asn_type.type_label(),
            "tags {}".format(tag) if isinstance(tag, list) else "tag '{}'".format(tag),
            self.actual_tag,
        )
        super(DecodeTagError, self).__init__(message, offset=offset, location=location)


class NoEndOfContentsTagError(DecodeError):
    """
    Exception for when end-of-contents tag (00) could not be found for indefinite-length field
    """

    pass


def encode_length_definite(length):
    if length <= 127:
        encoded = bytearray([length])
    else:
        encoded = bytearray()

        while length > 0:
            encoded.append(length & 0xFF)
            length >>= 8

        encoded.append(0x80 | len(encoded))
        encoded.reverse()

    return encoded


def decode_length(encoded, offset, enforce_definite=True, enforce_minimal=False):
    """
    Decode definite or indefinite length of an ASN.1 node
    :param bytes encoded:
    :param int offset:
    :param bool enforce_definite: Whether to raise error if length is indefinite
    :param bool enforce_minimal: Whether to raise error if the length is not
        encoded in as few bytes as possible, as DER requires
    :return:
    """
    try:
        length = encoded[offset]
    except IndexError:
        raise OutOfByteDataError(
            "Ran out of data when trying to read length", offset=offset
        )

    offset += 1

    if length & 0x80:  # Faster than > 127
        # Handle indefinite length
        if length == 128:
            if enforce_definite:
                raise DecodeError(
                    "Expected definite length, but got indefinite.", offset=offset - 1
                )

            return None, offset

        else:
            # Handle long length
            number_of_bytes = length & 0x7F
            encoded_length = encoded[offset : number_of_bytes + offset]

            # Verify all the length bytes exist
            if len(encoded_length) != number_of_bytes:
                raise OutOfByteDataError(
                    "Expected {} length byte(s) at offset {}, but got {}.".format(
                        number_of_bytes, offset, len(encoded_length)
                    ),
                    offset=offset,
                )

            length = int(binascii.hexlify(encoded_length), 16)
            offset += number_of_bytes

            if enforce_minimal and (length < 128 or encoded_length[0] == 0):
                raise DecodeError(
                    "Expected the length in as few bytes as possible.",
                    offset=offset - number_of_bytes - 1,
                )

    # Detect missing data
    data_length = len(encoded)
    if offset + length > data_length:
        raise MissingDataError(
            "Expected at least {} contents byte(s), but got {}.".format(
                length, data_length - offset
            ),
            offset,
            length,
        )

    return length, offset


def encode_signed_integer(number):
    byte_length = (8 + (number + (number < 0)).bit_length()) // 8
    return number.to_bytes(length=byte_length, byteorder="big", signed=True)


def encode_tag(number, flags):
    if number < 31:
        tag = bytearray([flags | number])
    else:
        tag = bytearray([flags | 0x1F])
        encoded = bytearray()

        while number > 0:
            encoded.append(0x80 | (number & 0x7F))
            number >>= 7

        encoded[0] &= 0x7F
        encoded.reverse()
        tag.extend(encoded)

    return tag


def skip_tag(data, offset):
    try:
        byte = data[offset]
        offset += 1

        if byte & 0x1F == 0x1F:
            start = offset
            number = 0

            while True:
                byte = data[offset]
                offset += 1
                number = (number << 7) | (byte & 0x7F)

                if not byte & 0x80:
                    break

            # A number has one form: no group of zeros before it, and one
            # below 31 is in the first byte (X.690 8.1.2.2, 8.1.2.4.2).
            if data[start] == 0x80 or number < 31:
                raise DecodeError(
                    "Expected the tag number in as few bytes as possible.",
                    offset=start - 1,
                )

            if number >> 64:
                raise DecodeError("A tag number is too large.", offset=start - 1)
    except IndexError:
        raise OutOfByteDataError("Ran out of data when reading tag", offset=offset)

    if offset >= len(data):
        raise OutOfByteDataError("Ran out of data when reading tag", offset=offset)

    return offset


def read_tag(data, offset):
    return data[offset : skip_tag(data, offset)]


def skip_tag_length_contents(data, offset):
    """
    Get offset position at end of node (skip tag, length and contents)
    :param data:
    :param offset:
    :return:
    """
    offset = skip_tag(data, offset)

    return sum(decode_length(data, offset))


def skip_element(data, offset, end_offset, der=False, owner=None, below=0):
    """The offset after the TLV at given offset, whatever its tag, which
    is not after given end offset. With `der`, its length is as DER has
    it. It is `below` levels below `owner`, the SEQUENCE or the SET it is
    in, if given, below which one of an indefinite length may be no
    deeper than a value.

    """

    start = offset
    constructed = data[offset] & Encoding.CONSTRUCTED
    after_tag = skip_tag(data, offset)
    length, offset = decode_length(
        data, after_tag, enforce_definite=der, enforce_minimal=der
    )

    if length is not None:
        offset += length
    elif not constructed:
        raise DecodeError("Expected definite length.", offset=after_tag)
    elif owner is not None and depth.beyond(owner, below + 1):
        raise DecodeError(depth.DATA_TOO_DEEP, offset=start)
    else:
        while True:
            if offset + 2 > end_offset:
                raise OutOfByteDataError(
                    "Ran out of data when trying to find End of Contents tag "
                    "for indefinite length field",
                    offset=offset,
                )

            if detect_end_of_contents_tag(data, offset):
                break

            offset = skip_element(
                data, offset, end_offset, owner=owner, below=below + 1
            )

        offset += 2

    if offset > end_offset:
        raise OutOfByteDataError(
            "Expected the contents to end at offset {}, but they end at {}.".format(
                end_offset, offset
            ),
            offset=after_tag,
        )

    return offset


def decode_ascii(data, offset, end_offset):
    """The contents of a time type, which are ASCII."""

    try:
        return data[offset:end_offset].decode("ascii")
    except UnicodeDecodeError:
        raise DecodeError("The string is not ASCII.", offset) from None


def encode_real(data):
    """The REAL of X.690 8.5 in the form of DER (X.690 11.3.1), which PER
    and OER have too: base 2, no scaling factor, and an odd mantissa and
    its exponent each in the fewest octets.

    """

    if data == float("inf"):
        data = b"\x40"
    elif data == float("-inf"):
        data = b"\x41"
    elif math.isnan(data):
        data = b"\x42"
    elif data == 0.0:
        # Minus zero is a special value (X.690 8.5.3).
        data = b"\x43" if math.copysign(1.0, data) < 0 else b""
    else:
        if data >= 0:
            negative_bit = 0
        else:
            negative_bit = 0x40
            data *= -1

        mantissa, exponent = math.frexp(abs(data))
        mantissa = int(mantissa * 2**53)
        lowest_set_bit = compiler.lowest_set_bit(mantissa)
        mantissa >>= lowest_set_bit
        encoded_mantissa = mantissa.to_bytes((mantissa.bit_length() + 7) // 8, "big")
        exponent = 52 - lowest_set_bit - exponent

        if -129 < exponent < 128:
            encoded_exponent = [0x80 | negative_bit, ((0xFF - exponent) & 0xFF)]
        elif -32769 < exponent < 32768:
            exponent = (0xFFFF - exponent) & 0xFFFF
            encoded_exponent = [0x81 | negative_bit, (exponent >> 8), exponent & 0xFF]
        else:
            raise NotImplementedError("REAL exponent {} out of range.".format(exponent))

        data = bytearray(encoded_exponent) + encoded_mantissa

    return data


def redundant(data):
    """If the two's complement number has an octet more than it needs."""

    return len(data) > 1 and (
        (data[0] == 0x00 and not data[1] & 0x80) or (data[0] == 0xFF and data[1] & 0x80)
    )


def nearest_float(mantissa, exponent):
    """The float nearest to `mantissa` times two to the power of
    `exponent`, with ties to even.

    """

    if mantissa == 0:
        return 0.0

    top = mantissa.bit_length() - 1 + exponent

    try:
        if top > 1023:
            raise OverflowError
        elif top < -1075:
            return 0.0
        elif exponent >= 0:
            return float(mantissa << exponent)
        else:
            return mantissa / (1 << -exponent)
    except OverflowError:
        raise DecodeError("The REAL is too large for a float.")


def decode_real_binary(control, data, strict):
    """A REAL in binary (X.690 8.5.7), of DER only if `strict` (X.690
    11.3.1).

    """

    base_bits = {0x00: 1, 0x10: 3, 0x20: 4}.get(control & 0x30)

    if base_bits is None:
        raise DecodeError("A REAL has a reserved base.")

    if control & 0x03 == 0x03:
        if len(data) < 2:
            raise DecodeError("Out of data in a REAL.")

        count = data[1]

        if count == 0:
            raise DecodeError("A REAL has an exponent of no octets.")

        exponent = data[2 : 2 + count]
        mantissa = data[2 + count :]
    else:
        count = (control & 0x03) + 1
        exponent = data[1 : 1 + count]
        mantissa = data[1 + count :]

    if len(exponent) < count:
        raise DecodeError("Out of data in a REAL.")

    # The long form has no first nine bits all the same (X.690 8.5.7.4 d).
    if control & 0x03 == 0x03 and redundant(exponent):
        raise DecodeError("The exponent of a REAL is not in the fewest octets.")

    if strict:
        if control & 0x3C:
            raise DecodeError("A REAL of DER has the base 2 and no scaling factor.")

        if redundant(exponent) or (control & 0x03 == 0x03 and len(exponent) <= 3):
            raise DecodeError("The exponent of a REAL is not in the fewest octets.")

        if not mantissa or mantissa[0] == 0 or not mantissa[-1] & 1:
            raise DecodeError(
                "The mantissa of a REAL is not odd and in the fewest octets."
            )

    decoded = nearest_float(
        int.from_bytes(mantissa, "big"),
        int.from_bytes(exponent, "big", signed=True) * base_bits
        + ((control >> 2) & 0x03),
    )

    return -decoded if control & 0x40 else decoded


def decode_real_special(control, data):
    """A special REAL, of one octet only (X.690 8.5.9)."""

    if len(data) != 1:
        raise DecodeError("A special REAL has more than one octet.")

    try:
        return {
            0x40: float("inf"),
            0x41: float("-inf"),
            0x42: float("nan"),
            0x43: -0.0,
        }[control]
    except KeyError:
        raise DecodeError(
            "Unsupported special REAL control word 0x{:02x}.".format(control)
        )


# ISO 6093 NR1, NR2 and NR3, after spaces, and NR3 as DER has it (X.690
# 11.3.2).
DECIMAL_REALS = {
    0x01: re.compile(rb" *[-+]?[0-9]+"),
    0x02: re.compile(rb" *[-+]?([0-9]+[.,][0-9]*|[.,][0-9]+)"),
    0x03: re.compile(rb" *[-+]?([0-9]+[.,][0-9]*|[.,][0-9]+)[eE][-+]?[0-9]+"),
}
DER_DECIMAL_REAL = re.compile(rb"-?[1-9]([0-9]*[1-9])?\.E(\+0|-?[1-9][0-9]*)")


def decode_real_decimal(control, data, strict):
    """A REAL in decimal (X.690 8.5.8), in the form of DER only if
    `strict` (X.690 11.3.2).

    """

    text = bytes(data[1:])

    if strict:
        if control != 0x03 or not DER_DECIMAL_REAL.fullmatch(text):
            raise DecodeError(
                "A decimal REAL of DER is not in the form of X.690 11.3.2."
            )
    elif control & 0x3F not in DECIMAL_REALS:
        raise DecodeError("A decimal REAL has a reserved form.")
    elif not DECIMAL_REALS[control & 0x3F].fullmatch(text):
        raise DecodeError("Bad decimal REAL.")

    decoded = float(text.replace(b" ", b"").replace(b",", b"."))

    if math.isinf(decoded):
        raise DecodeError("The REAL is too large for a float.")

    return decoded


def decode_real(data, strict=False):
    """A REAL (X.690 8.5), as the float nearest to it. `strict` takes
    only the form of DER (X.690 11.3), which PER and OER have too.

    """

    if len(data) == 0:
        return 0.0

    control = data[0]

    if control & 0x80:
        return decode_real_binary(control, data, strict)
    elif control & 0x40:
        return decode_real_special(control, data)
    else:
        return decode_real_decimal(control, data, strict)


def encode_object_identifier(data):
    identifiers = object_identifier_arcs(data)

    if identifiers is None:
        raise EncodeError(
            "Expected an OBJECT IDENTIFIER of a first arc of 0 to 2, and a "
            "second arc below 40 under 0 and 1, but got '{}'.".format(data)
        )

    first_subidentifier = 40 * identifiers[0] + identifiers[1]
    encoded_subidentifiers = encode_object_identifier_subidentifier(first_subidentifier)

    for identifier in identifiers[2:]:
        encoded_subidentifiers += encode_object_identifier_subidentifier(identifier)

    return encoded_subidentifiers


def encode_object_identifier_subidentifier(subidentifier):
    encoded = [subidentifier & 0x7F]
    subidentifier >>= 7

    while subidentifier > 0:
        encoded.append(0x80 | (subidentifier & 0x7F))
        subidentifier >>= 7

    return encoded[::-1]


def decode_object_identifier(data, offset, end_offset):
    # Not one with no subidentifier, or with a last one that does not end.
    if end_offset <= offset or len(data) < end_offset or data[end_offset - 1] & 0x80:
        raise DecodeError("Expected an OBJECT IDENTIFIER.", offset=offset)

    decoded = []
    subidentifier = 0

    for index in range(offset, end_offset):
        byte = data[index]
        subidentifier = (subidentifier << 7) | (byte & 0x7F)

        # As large as the runtime for Rust reads them.
        if subidentifier >> 127:
            raise DecodeError(
                "An arc of an OBJECT IDENTIFIER is too large.", offset=index
            )

        if not byte & 0x80:
            decoded.append(subidentifier)
            subidentifier = 0

    # The first subidentifier is of the first two arcs (X.690 8.19.4).
    first = min(decoded[0] // 40, 2)
    decoded[:1] = [first, decoded[0] - 40 * first]

    return ".".join([str(v) for v in decoded])


class Type(BaseType):
    """
    Base type class for BER types
    """

    def __init__(self, name, type_name, number, flags=0):
        """

        :param str name: Name of type instance
        :param str type_name: ASN1 Type name
        :param int number: Tag number
        :param flags:
        """
        super().__init__(name, type_name)
        if number is None:
            self.tag: typing.Any = None
            self.tag_len: typing.Any = None
        else:
            self.tag = encode_tag(number, flags)
            self.tag_len = len(self.tag)

    def decode(self, data, offset, values=None):
        """
        Decode type value from byte data
        :param bytearray data: Binary ASN1 data to decode
        :param int offset: Current byte offset
        :param dict values:
        :return: Tuple of (decoded_value, end_offset)
        """
        raise NotImplementedError()

    def encode(self, data, encoded, values=None):
        """
        Encode value into byte data
        :param data: Value to be encoded
        :param bytearray encoded: Existing byte data to add encoded data to
        :param values:
        :return: None (extend 'encoded' bytearray)
        """
        raise NotImplementedError()

    def set_tag(self, number, flags):
        self.tag = encode_tag(number, flags)
        self.tag_len = len(self.tag)

    def format_tag(self):
        """
        Get formatted hex string representation of this type's tag
        :return:
        """
        return format_bytes(self.tag) if self.tag is not None else "(Unknown)"

    def set_size_range(self, minimum, maximum, has_extension_marker):
        pass


class StandardDecodeMixin(object):
    """
    Type class mixin for standard decoding logic
    (single predefined tag to be matched against, then decode length and contents)
    """

    tag: typing.Any
    tag_len: typing.Any
    indefinite_allowed = (
        False  # Whether indefinite length encoding is allowed for this type
    )
    minimal_length_required = False  # Whether the length must be minimal, as in DER
    # Whether decode_content() is given the values of the members around
    # it, which an ANY DEFINED BY in it is defined by
    content_takes_values = False
    # Whether the type is of the level of what it is around and too deep
    # where its tag is, as an explicit tag is when each type counts its
    # level (see `depth`). It is checked here, and not in a wrapper of
    # this method, which would take a frame of Python more at each level.
    depth_checked = False

    def decode(self, data, offset, values=None):
        """
        Implements standard decode logic (single predefined tag to be matched against, then decode length and contents)
        :param bytearray data: Binary ASN1 data to decode
        :param int offset: Current byte offset
        :param dict values:
        :return: Tuple of (decoded_value, end_offset)
        """
        if self.depth_checked and depth.counter()[0] > depth.MAX_DEPTH:
            raise DecodeError(depth.DATA_TOO_DEEP, offset=offset)

        start_offset = offset
        offset += self.tag_len

        # Validate tag
        tag_data = data[start_offset:offset]
        if tag_data != self.tag:
            # Check for missing data
            if len(tag_data) != self.tag_len:
                raise OutOfByteDataError(
                    "Ran out of data when reading tag", offset=start_offset
                )
            # return TAG_MISMATCH Instead of raising DecodeTagError for better performance so that MembersType does
            # not have to catch exception for every missing optional type
            # CompiledType.decode_with_length() will detect TAG_MISMATCH returned value and raise appropriate exception
            return TAG_MISMATCH, start_offset

        # Decode length
        length, offset = decode_length(
            data,
            offset,
            enforce_definite=not self.indefinite_allowed,
            enforce_minimal=self.minimal_length_required,
        )

        if self.content_takes_values:
            return self.decode_content_with_values(data, offset, length, values)

        return self.decode_content(data, offset, length)

    def decode_content_with_values(self, data, offset, length, values):
        """
        As decode_content(), with the values of the members around it, for
        a type with content_takes_values
        """
        raise NotImplementedError(
            "Type {} does not implement decode_content_with_values() method".format(
                type(self).__name__
            )
        )

    def decode_content(self, data, offset, length):
        """
        Type-specific logic to decode content
        :param bytearray data: Binary data to decode
        :param int offset: Offset for start of content bytes
        :param int length: Length of content bytes (None if indefinite)
        :return: Tuple of (decoded_value, end_offset)
        """
        raise NotImplementedError(
            "Type {} does not implement decode_content() method".format(
                type(self).__name__
            )
        )


class StandardEncodeMixin(object):
    """
    Type class mixin for standard encoding logic (append tag + length(content) + content)
    """

    tag: typing.Any

    def encode(self, data, encoded, values=None):
        """
        Encode value into byte data
        :param data: Value to be encoded
        :param bytearray encoded: Existing byte data to add encoded data to
        :param values:
        :return:
        """
        encoded_data = bytearray(self.encode_content(data, values=values))
        encoded.extend(
            self.tag + encode_length_definite(len(encoded_data)) + encoded_data
        )

    def encode_content(self, data, values=None):
        """
        Encode data value into bytearray
        :param data:
        :param values:
        :return:
        """
        raise NotImplementedError()


class PrimitiveOrConstructedType(Type):
    """
    Base type class for types which can be either primitive or constructed (BitString, OctetString, String)
    """

    def __init__(self, name, type_name, number, segment, flags=0):
        super(PrimitiveOrConstructedType, self).__init__(name, type_name, number, flags)
        self.segment = segment
        self.constructed_tag = copy(self.tag)
        self.constructed_tag[0] |= Encoding.CONSTRUCTED

    def set_tag(self, number, flags):
        self.tag = encode_tag(number, flags)
        self.constructed_tag = copy(self.tag)
        self.constructed_tag[0] |= Encoding.CONSTRUCTED
        self.tag_len = len(self.tag)

    def decode(self, data, start_offset, values=None):
        """
        Custom decode logic to handle primitive or constructed types
        Return decoded value and new offset
        """

        return self.decode_parts(data, start_offset, self)

    def decode_parts(self, data, start_offset, owner, below=0):
        """`decode()` of the string `owner`, or of a part of it `below`
        levels below it, as it is in parts, each a level below what it
        is in.

        """

        offset = start_offset + self.tag_len
        tag = data[start_offset:offset]

        # Validate tag
        if tag == self.tag:
            is_primitive = True
        elif tag == self.constructed_tag:
            is_primitive = False
        elif len(tag) != self.tag_len:
            # Detect out of data
            raise OutOfByteDataError(
                "Ran out of data when reading tag", offset=start_offset
            )
        else:
            # Tag mismatch. Return DECODE_FAILED instead of raising DecodeError for performance
            return TAG_MISMATCH, start_offset

        length, offset = decode_length(data, offset, enforce_definite=False)

        if is_primitive:
            end_offset = offset + length
            return self.decode_primitive_contents(data, offset, length), end_offset
        else:
            return self.decode_constructed_contents(data, offset, length, owner, below)

    def decode_constructed_contents(self, data, offset, length, owner, below):
        # The string itself is never too deep here, as it is decoded.
        if below and depth.beyond(owner, below):
            raise DecodeError(depth.DATA_TOO_DEEP, offset=offset)

        segments = []

        end_offset = None if length is None else offset + length

        while True:
            end_of_data, offset = is_end_of_data(data, offset, end_offset)
            if end_of_data:
                break

            decoded, offset = self.segment.decode_parts(data, offset, owner, below + 1)
            check_decode_error(self.segment, decoded, data, offset)
            segments.append(decoded)

        check_within(offset, end_offset)

        return self.decode_constructed_segments(segments), offset

    def decode_primitive_contents(self, data, offset, length):
        raise NotImplementedError("To be implemented by subclasses.")

    def decode_constructed_segments(self, segments):
        raise NotImplementedError("To be implemented by subclasses.")


class StringType(StandardEncodeMixin, PrimitiveOrConstructedType):
    TAG: int
    ENCODING: str

    def __init__(self, name):
        super(StringType, self).__init__(
            name, self.__class__.__name__, self.TAG, OctetString(name)
        )

    def encode_content(self, data, values=None):
        return data.encode(self.ENCODING)

    def decode_primitive_contents(self, data, offset, length):
        return data[offset : offset + length].decode(self.ENCODING)

    def decode_constructed_segments(self, segments):
        return bytearray().join(segments).decode(self.ENCODING)


class MembersType(StandardEncodeMixin, StandardDecodeMixin, Type):
    indefinite_allowed = True
    # Whether the members may be found in another order than they are
    # declared in, which X.690 does not allow but BER readers accept.
    members_in_any_order = True
    # Whether the members, when not in any order, are in the order of
    # their tags, as those of a SET in DER, and not as declared.
    ordered_by_tags = False
    # Whether anything is taken after the members that are known, and
    # not only the additions of a later version after an extension
    # marker.
    lenient = False
    # Whether those additions have their lengths as DER has them.
    rest_is_der = False
    # How many of the root members are after the second extension marker,
    # after the additions, where a SEQUENCE has them (X.690 8.9.2).
    root_after = 0

    def all_members(self):
        """The members, with those of the additions."""

        members = list(self.root_members)

        for addition in self.additions or []:
            members += addition if isinstance(addition, list) else [addition]

        return members

    def same(self, a, b, depth=0):
        return same_members(self.all_members(), a, b, depth)

    def __init__(self, name, tag_name, tag, root_members, additions):
        super(MembersType, self).__init__(name, tag_name, tag, Encoding.CONSTRUCTED)
        self.root_members = root_members
        self.additions = additions

    def set_tag(self, number, flags):
        super(MembersType, self).set_tag(number, flags | Encoding.CONSTRUCTED)

    def root_parts(self):
        """The root members before the additions, and those after them."""

        split = len(self.root_members) - self.root_after

        return self.root_members[:split], self.root_members[split:]

    def encode_content(self, data, values=None):
        encoded_members = bytearray()
        before, after = self.root_parts()

        # In the order of their appearance in the definition (X.690 8.9.2).
        for member in before:
            self.encode_member(member, data, encoded_members)

        if self.additions:
            self.encode_additions(data, encoded_members)

        for member in after:
            self.encode_member(member, data, encoded_members)

        return encoded_members

    def encode_additions(self, data, encoded_members):
        try:
            for addition in self.additions:
                encoded_addition = bytearray()

                if isinstance(addition, list):
                    for member in addition:
                        self.encode_member(member, data, encoded_addition)
                else:
                    self.encode_member(addition, data, encoded_addition)

                encoded_members.extend(encoded_addition)
        except EncodeError:
            pass

    def encode_member(self, member, data, encoded_members):
        name = member.name

        if name in data:
            value = data[name]
            try:
                if isinstance(member, AnyDefinedBy):
                    member.encode(value, encoded_members, data)
                elif not member.is_default(value):
                    member.encode(value, encoded_members, data)
            except ErrorWithLocation as e:
                # Add member location
                e.add_location(member)
                raise e
        elif member.optional:
            pass
        elif not member.has_default():
            raise EncodeError(
                "{} member '{}' not found in {}.".format(
                    self.__class__.__name__, name, data
                )
            )

    def decode_content(self, data, offset, length):
        end_offset = None if length is None else offset + length

        values: dict[str, typing.Any] = {}
        before, after = self.root_parts()

        offset, out_of_data = self.decode_members(
            before, data, values, offset, end_offset
        )

        # Decode additions (even if out of data already, so defaults can be added)
        if self.additions:
            offset, out_of_data = self.decode_members(
                flatten(self.additions),
                data,
                values,
                offset,
                # The end is not read again where it was found.
                offset if out_of_data else end_offset,
                ignore_missing=True,
            )

        # Additions of a later version, which are not known, are skipped up
        # to the first root member after them, of which the tags are
        # distinct from theirs (X.680 25.7).
        if self.additions is not None:
            while after and not out_of_data:
                if any(self.starts_at(member, data, offset) for member in after):
                    break

                offset = skip_element(
                    data,
                    offset,
                    end_offset or len(data),
                    self.rest_is_der,
                    self,
                )
                out_of_data, offset = is_end_of_data(data, offset, end_offset)

        if after:
            offset, out_of_data = self.decode_members(
                after,
                data,
                values,
                offset,
                offset if out_of_data else end_offset,
            )

        check_within(offset, end_offset)

        if out_of_data:
            return values, offset

        return values, self.check_rest(data, offset, end_offset)

    @staticmethod
    def starts_at(member, data, offset):
        """Whether a value of the member is at the offset, by its tag."""

        try:
            value, _ = member.decode(data, offset, values={})
        except DecodeError:
            return True

        return value != TAG_MISMATCH

    def check_member(self, member, value, offset):
        """Called with each member decoded, to raise DecodeError if it
        is not allowed. Nothing is not allowed in BER.

        """

    def check_rest(self, data, offset, end_offset):
        """Called with what is left of the contents after the members
        that are known, to raise DecodeError if it is not allowed, and
        returns the offset after the contents.

        That is nothing, or after an extension marker the additions of a
        later version, each all of a TLV, which is one of DER in DER. A
        lenient reader takes anything up to the end.

        """

        extensible = self.additions is not None

        if end_offset is None:
            if not extensible:
                raise NoEndOfContentsTagError(
                    "Could not find end-of-contents tag for indefinite length field.",
                    offset=offset,
                )

            while not detect_end_of_contents_tag(data, offset):
                offset = skip_element(data, offset, len(data), owner=self)

            return offset + 2

        if self.lenient or offset >= end_offset:
            return end_offset

        if not extensible:
            raise DecodeError(
                "Expected the end of {}, but got more data.".format(self.name),
                offset=offset,
            )

        while offset < end_offset:
            offset = skip_element(data, offset, end_offset, self.rest_is_der, self)

        return end_offset

    def decode_members(
        self,
        members,
        data,
        values,
        offset,
        end_offset,
        ignore_missing=False,
        additions_from=None,
    ):
        """
        Decode values for members from data starting from offset
        Supports member data encoded in different order than members specified
        :param list members: List of member types
        :param bytearray data:
        :param dict values:
        :param int offset:
        :param int end_offset: End offset of member data (None if indefinite length field)
        :param bool ignore_missing: Whether to not raise DecodeError for missing mandatory fields with no defaults
        :param int additions_from: The index of the first member that is an addition, which may be missing
        :return:
        """
        if additions_from is None:
            additions_from = 0 if ignore_missing else len(members)

        # Decode member values from data
        remaining_members = list(enumerate(members))
        decode_success_in_earlier_pass = False
        last_tag = None
        # Outer loop to enable decoding members out of order
        while True:
            undecoded_members = []
            decode_success = (
                False  # Whether at least one member was successfully decoded
            )

            out_of_data, offset = is_end_of_data(data, offset, end_offset)
            # Attempt to decode remaining members. If they are encoded in same order, should decode all in one loop
            # Otherwise will require multiple iterations of outer loop
            for index, member in remaining_members:
                # Dont attempt decode if already out of data, just add member to list of undecoded
                if out_of_data:
                    undecoded_members.append((index, member))
                    continue

                start = offset

                # Attempt decode
                try:
                    value, offset = member.decode(data, offset, values=values)
                except ErrorWithLocation as e:
                    # Add member location
                    e.add_location(member)
                    raise e

                if value == TAG_MISMATCH:
                    undecoded_members.append((index, member))
                else:
                    if self.ordered_by_tags and not self.members_in_any_order:
                        tag = canonical_tag_key(data, start)

                        if last_tag is not None and tag <= last_tag:
                            raise DecodeError(
                                "Member '{}' of {} is not in the order of the "
                                "tags.".format(member.name, self.name),
                                offset=start,
                            )

                        last_tag = tag
                    elif (
                        decode_success_in_earlier_pass and not self.members_in_any_order
                    ):
                        raise DecodeError(
                            "Member '{}' of {} is not in the order it is declared "
                            "in.".format(member.name, self.name),
                            offset=offset,
                        )

                    decode_success = True
                    self.check_member(member, value, offset)
                    values[member.name] = value

                # Detect end of data
                out_of_data, offset = is_end_of_data(data, offset, end_offset)

            remaining_members = undecoded_members
            decode_success_in_earlier_pass = (
                decode_success_in_earlier_pass or decode_success
            )

            if out_of_data:
                break

            if not decode_success:
                # No members are able to decode data, exit loop
                break

        # Handle remaining members that there is no data for
        # (will raise error if member is not optional and has no default)
        for index, member in remaining_members:
            if member.optional:
                continue

            if member.has_known_default():
                values[member.name] = member.get_default()
            elif member.has_default():
                # Of a value not known, it is not in the value.
                pass
            elif index >= additions_from:
                break
            elif out_of_data:
                raise MissingMandatoryFieldError(member, offset)
            else:
                raise DecodeTagError(member, data, offset, location=member)
        return offset, out_of_data

    def __repr__(self):
        return "{}({}, [{}])".format(
            self.__class__.__name__,
            self.name,
            ", ".join([repr(member) for member in self.root_members]),
        )


class ArrayType(StandardEncodeMixin, StandardDecodeMixin, Type):
    indefinite_allowed = True

    def same(self, a, b, depth=0):
        return same_items(self.element_type, a, b, depth, True)

    def __init__(self, name, tag_name, tag, element_type):
        super(ArrayType, self).__init__(name, tag_name, tag, Encoding.CONSTRUCTED)
        self.element_type = element_type

    def set_tag(self, number, flags):
        super(ArrayType, self).set_tag(number, flags | Encoding.CONSTRUCTED)

    def encode_content(self, data, values=None):
        encoded_elements = bytearray()

        for index, entry in enumerate(data):
            try:
                self.element_type.encode(entry, encoded_elements)
            except ErrorWithLocation as e:
                e.add_location(Item(index))
                raise e

        return encoded_elements

    def decode_content(self, data, offset, length):
        decoded: list[typing.Any] = []
        start_offset = offset
        # Loop through data until length exceeded or end-of-contents tag reached.
        while True:
            if length is None:
                # Find end of indefinite sequence.
                if detect_end_of_contents_tag(data, offset):
                    offset += 2
                    break
            elif (offset - start_offset) >= length:
                # End of definite length sequence.
                break
            try:
                decoded_element, offset = self.element_type.decode(data, offset)
            except ErrorWithLocation as e:
                e.add_location(Item(len(decoded)))
                raise e

            # Invalid Tag
            check_decode_error(self.element_type, decoded_element, data, offset)
            decoded.append(decoded_element)

        if length is not None:
            check_within(offset, start_offset + length)

        return decoded, offset

    def __repr__(self):
        return "{}({}, {})".format(
            self.__class__.__name__, self.name, self.element_type
        )


class Boolean(StandardEncodeMixin, StandardDecodeMixin, Type):
    def __init__(self, name):
        super(Boolean, self).__init__(name, "BOOLEAN", Tag.BOOLEAN)

    def encode_content(self, data, values=None):
        return bytearray([0xFF * data])

    def decode_content(self, data, offset, length):
        if length != 1:
            raise DecodeError(
                "Expected BOOLEAN contents length 1, but got {}.".format(length),
                offset=offset - 1,
            )

        return bool(data[offset]), offset + length


class Integer(NamedNumbersMixin, StandardEncodeMixin, StandardDecodeMixin, Type):
    def __init__(self, name):
        super(Integer, self).__init__(name, "INTEGER", Tag.INTEGER)

    def encode_content(self, data, values=None):
        return encode_signed_integer(self.to_number(data))

    def decode_content(self, data, offset, length):
        end_offset = offset + length
        return (
            int.from_bytes(data[offset:end_offset], byteorder="big", signed=True),
            end_offset,
        )


class Real(StandardEncodeMixin, StandardDecodeMixin, Type):
    def same(self, a, b, depth=0):
        return same_real(a, b)

    def __init__(self, name):
        super(Real, self).__init__(name, "REAL", Tag.REAL)

    def encode_content(self, data, values=None):
        return encode_real(data)

    def decode_content(self, data, offset, length):
        end_offset = offset + length
        decoded = decode_real(data[offset:end_offset])

        return decoded, end_offset


class Null(StandardDecodeMixin, Type):
    def __init__(self, name):
        super(Null, self).__init__(name, "NULL", Tag.NULL)

    def same(self, a, b, depth=0):
        return a is None and b is None

    def encode(self, _, encoded, values=None):
        encoded.extend(self.tag)
        encoded.append(0)

    def decode_content(self, data, offset, length):
        if length != 0:
            raise DecodeError(
                "Expected NULL contents length 0, but got {}.".format(length),
                offset=offset - 1,
            )

        return None, offset


class BitString(StandardEncodeMixin, PrimitiveOrConstructedType):
    def __init__(self, name, has_named_bits):
        super(BitString, self).__init__(name, "BIT STRING", Tag.BIT_STRING, self)
        self.has_named_bits = has_named_bits

    def same(self, a, b, depth=0):
        return same_bits(a, b, self.has_named_bits)

    def encode_content(self, data, values=None):
        number_of_bytes, number_of_rest_bits = divmod(data[1], 8)
        data = bytearray(data[0])

        if number_of_rest_bits == 0:
            data = data[:number_of_bytes]
            number_of_unused_bits = 0
        else:
            last_byte = data[number_of_bytes]
            last_byte &= (0xFF >> number_of_rest_bits) ^ 0xFF
            data = data[:number_of_bytes]
            data.append(last_byte)
            number_of_unused_bits = 8 - number_of_rest_bits

        return bytearray([number_of_unused_bits]) + data

    def decode_primitive_contents(self, data, offset, length):
        # The unused bits are of the last byte, if there is one (X.690
        # 8.6.2).
        if length < 1 or data[offset] > 7 or (length == 1 and data[offset]):
            raise DecodeError(
                "Expected at most 7 unused bits of a BIT STRING.", offset=offset
            )

        length -= 1
        number_of_bits = 8 * length - data[offset]
        offset += 1

        return (data[offset : offset + length], number_of_bits)

    def decode_constructed_segments(self, segments):
        decoded = bytearray()
        number_of_bits = 0

        for data, length in segments:
            # Only the last part has unused bits (X.690 8.6.4).
            if number_of_bits % 8:
                raise DecodeError(
                    "Expected unused bits only in the last part of a BIT STRING."
                )

            decoded.extend(data)
            number_of_bits += length

        return (bytes(decoded), number_of_bits)


class OctetString(StandardEncodeMixin, PrimitiveOrConstructedType):
    def __init__(self, name):
        super(OctetString, self).__init__(name, "OCTET STRING", Tag.OCTET_STRING, self)

    def encode_content(self, data, values=None):
        return data

    def decode_primitive_contents(self, data, offset, length):
        return bytes(data[offset : offset + length])

    def decode_constructed_segments(self, segments):
        return bytes().join(segments)


class ObjectIdentifier(StandardEncodeMixin, StandardDecodeMixin, Type):
    def __init__(self, name):
        super(ObjectIdentifier, self).__init__(
            name, "OBJECT IDENTIFIER", Tag.OBJECT_IDENTIFIER
        )

    def encode_content(self, data, values=None):
        return encode_object_identifier(data)

    def decode_content(self, data, offset, length):
        end_offset = offset + length
        decoded = decode_object_identifier(data, offset, end_offset)

        return decoded, end_offset


class Enumerated(StandardEncodeMixin, StandardDecodeMixin, Type):
    def __init__(self, name, values, numeric):
        super(Enumerated, self).__init__(name, "ENUMERATED", Tag.ENUMERATED)
        if numeric:
            self.value_to_data = {k: k for k in enum_values_as_dict(values)}
            self.data_to_value = self.value_to_data
        else:
            self.value_to_data = enum_values_as_dict(values)
            self.data_to_value = {v: k for k, v in self.value_to_data.items()}

        self.has_extension_marker = EXTENSION_MARKER in values

    def format_names(self):
        return format_or(sorted(list(self.value_to_data.values())))

    def format_values(self):
        return format_or(sorted(list(self.value_to_data)))

    def encode_content(self, data, values=None):
        try:
            value = self.data_to_value[data]
        except KeyError:
            raise EncodeError(
                "Expected enumeration value {}, but got '{}'.".format(
                    self.format_names(), data
                )
            )

        return encode_signed_integer(value)

    def decode_content(self, data, offset, length):
        end_offset = offset + length
        value = int.from_bytes(data[offset:end_offset], byteorder="big", signed=True)

        if value in self.value_to_data:
            return self.value_to_data[value], end_offset
        elif self.has_extension_marker:
            return None, end_offset
        else:
            raise DecodeError(
                "Expected enumeration value {}, but got {}.".format(
                    self.format_values(), value
                ),
                offset=offset,
            )


def root_after_additions(members):
    """How many root members are after the second extension marker."""

    markers = 0
    count = 0

    for member in members:
        if member == EXTENSION_MARKER:
            markers += 1
        elif markers >= 2 and not isinstance(member, list):
            count += 1

    return count


class Sequence(MembersType):
    def __init__(self, name, root_members, additions):
        super(Sequence, self).__init__(
            name, "SEQUENCE", Tag.SEQUENCE, root_members, additions
        )


class SequenceOf(ArrayType):
    def __init__(self, name, element_type):
        super(SequenceOf, self).__init__(
            name, "SEQUENCE OF", Tag.SEQUENCE, element_type
        )


class Set(MembersType):
    def __init__(self, name, root_members, additions):
        super(Set, self).__init__(name, "SET", Tag.SET, root_members, additions)

    def decode_content(self, data, offset, length):
        # The members of a SET are in any order, the additions among them.
        end_offset = None if length is None else offset + length
        values: dict[str, typing.Any] = {}
        members = list(self.root_members)
        additions_from = len(members)

        if self.additions:
            members += flatten(self.additions)

        offset, out_of_data = self.decode_members(
            members, data, values, offset, end_offset, additions_from=additions_from
        )

        check_within(offset, end_offset)

        if out_of_data:
            return values, offset

        return values, self.check_rest(data, offset, end_offset)


class SetOf(ArrayType):
    def same(self, a, b, depth=0):
        return same_items(self.element_type, a, b, depth, False)

    def __init__(self, name, element_type):
        super(SetOf, self).__init__(name, "SET OF", Tag.SET, element_type)


class Choice(Type):
    def same(self, a, b, depth=0):
        return same_choice(self.name_to_member.get, a, b, depth)

    def __init__(self, name, root_members, additions):
        super(Choice, self).__init__(name, "CHOICE", None)
        members = root_members

        if additions is not None:
            for addition in additions:
                if isinstance(addition, list):
                    members += addition
                else:
                    members.append(addition)

            self.has_extension_marker = True
        else:
            self.has_extension_marker = False

        self.members = members
        self.name_to_member = {member.name: member for member in self.members}
        self.tag_to_member = {}
        self.add_tags(self.members)

    def add_tags(self, members):
        for member in members:
            tags = self.get_member_tags(member)

            for tag in tags:
                self.tag_to_member[tag] = member

    def get_member_tags(self, member):
        tags = []

        if isinstance(member, Choice):
            tags = self.get_choice_tags(member)
        elif isinstance(member, Recursive):
            if member.inner is None:
                member.choice_parents.append(self)
            else:
                tags = self.get_member_tags(member.inner)
        else:
            tags.append(bytes(member.tag))

            if hasattr(member, "constructed_tag"):
                tags.append(bytes(member.constructed_tag))

        return tags

    def get_choice_tags(self, choice):
        tags = []

        for member in choice.members:
            tags.extend(self.get_member_tags(member))

        return tags

    def format_tag(self):
        return [format_bytes(tag) for tag in self.tag_to_member]

    def format_names(self):
        return format_or(sorted([member.name for member in self.members]))

    def encode(self, data, encoded, values=None):
        try:
            member = self.name_to_member[data[0]]
        except KeyError:
            raise EncodeError(
                "Expected choice {}, but got '{}'.".format(self.format_names(), data[0])
            )
        try:
            member.encode(data[1], encoded)
        except ErrorWithLocation as e:
            # Add member location
            e.add_location(member)
            raise e

    def decode(self, data, offset, values=None):
        tag = bytes(read_tag(data, offset))

        if tag in self.tag_to_member:
            member = self.tag_to_member[tag]
        elif self.has_extension_marker:
            offset = skip_tag_length_contents(data, offset)

            return (None, None), offset
        else:
            return TAG_MISMATCH, offset
        try:
            decoded, offset = member.decode(data, offset)
        except ErrorWithLocation as e:
            # Add member location
            e.add_location(member)
            raise e

        return (member.name, decoded), offset

    def __repr__(self):
        return "Choice({}, [{}])".format(
            self.name, ", ".join([repr(member) for member in self.members])
        )


class UTF8String(StringType):
    TAG = Tag.UTF8_STRING
    ENCODING = "utf-8"


class NumericString(StringType):
    TAG = Tag.NUMERIC_STRING
    ENCODING = "ascii"


class PrintableString(StringType):
    TAG = Tag.PRINTABLE_STRING
    ENCODING = "ascii"


class IA5String(StringType):
    TAG = Tag.IA5_STRING
    ENCODING = "ascii"


class VisibleString(StringType):
    TAG = Tag.VISIBLE_STRING
    ENCODING = "ascii"


class GeneralString(StringType):
    TAG = Tag.GENERAL_STRING
    ENCODING = "latin-1"


class BMPString(StringType):
    TAG = Tag.BMP_STRING
    ENCODING = "utf-16-be"

    def encode_content(self, data, values=None):
        return bmp_string_encode(data)

    def decode_primitive_contents(self, data, offset, length):
        return bmp_string_decode(data[offset : offset + length])

    def decode_constructed_segments(self, segments):
        return bmp_string_decode(bytearray().join(segments))


class GraphicString(StringType):
    TAG = Tag.GRAPHIC_STRING
    ENCODING = "latin-1"


class UniversalString(StringType):
    TAG = Tag.UNIVERSAL_STRING
    ENCODING = "utf-32-be"


class TeletexString(StringType):
    TAG = Tag.T61_STRING
    ENCODING = "iso-8859-1"


class VideotexString(StringType):
    TAG = Tag.VIDEOTEX_STRING
    ENCODING = "iso-8859-1"


class ObjectDescriptor(GraphicString):
    TAG = Tag.OBJECT_DESCRIPTOR


class UTCTime(StandardEncodeMixin, StandardDecodeMixin, Type):
    def __init__(self, name):
        super(UTCTime, self).__init__(name, "UTCTime", Tag.UTC_TIME)

    def encode_content(self, data, values=None):
        return utc_time_from_datetime(data).encode("ascii")

    def decode_content(self, data, offset, length):
        end_offset = offset + length
        decoded = decode_ascii(data, offset, end_offset)

        return utc_time_to_datetime(decoded), end_offset


class GeneralizedTime(StandardEncodeMixin, StandardDecodeMixin, Type):
    def __init__(self, name):
        super(GeneralizedTime, self).__init__(
            name, "GeneralizedTime", Tag.GENERALIZED_TIME
        )

    def encode_content(self, data, values=None):
        return generalized_time_from_datetime(data).encode("ascii")

    def decode_content(self, data, offset, length):
        end_offset = offset + length
        decoded = decode_ascii(data, offset, end_offset)

        return generalized_time_to_datetime(decoded), end_offset


class Date(StandardEncodeMixin, StandardDecodeMixin, Type):
    def __init__(self, name):
        super(Date, self).__init__(name, "DATE", Tag.DATE)

    def encode_content(self, data, values=None):
        return str(data).replace("-", "").encode("ascii")

    def decode_content(self, data, offset, length):
        end_offset = offset + length
        decoded = decode_ascii(data, offset, end_offset)
        decoded = datetime.date(*time.strptime(decoded, "%Y%m%d")[:3])

        return decoded, end_offset


class TimeOfDay(StandardEncodeMixin, StandardDecodeMixin, Type):
    def __init__(self, name):
        super(TimeOfDay, self).__init__(name, "TIME-OF-DAY", Tag.TIME_OF_DAY)

    def encode_content(self, data, values=None):
        check_local_time(data)

        return str(data).replace(":", "").encode("ascii")

    def decode_content(self, data, offset, length):
        end_offset = offset + length
        decoded = decode_ascii(data, offset, end_offset)
        decoded = datetime.time(*time.strptime(decoded, "%H%M%S")[3:6])

        return decoded, end_offset


class Duration(StandardEncodeMixin, StandardDecodeMixin, Type):
    def __init__(self, name):
        super(Duration, self).__init__(name, "DURATION", Tag.DURATION)

    def encode_content(self, data, values=None):
        validate_duration(data)
        return data[1:].encode("ascii")

    def decode_content(self, data, offset, length):
        end_offset = offset + length
        text = "P" + decode_ascii(data, offset, end_offset)
        try:
            validate_duration(text)
        except EncodeError as e:
            raise DecodeError(str(e.message), offset) from None
        return text, end_offset


class DateTime(StandardEncodeMixin, StandardDecodeMixin, Type):
    def __init__(self, name):
        super(DateTime, self).__init__(name, "DATE-TIME", Tag.DATE_TIME)

    def encode_content(self, data, values=None):
        check_local_time(data)

        return "{:04d}{:02d}{:02d}{:02d}{:02d}{:02d}".format(*data.timetuple()).encode(
            "ascii"
        )

    def decode_content(self, data, offset, length):
        end_offset = offset + length
        decoded = decode_ascii(data, offset, end_offset)
        decoded = datetime.datetime(*time.strptime(decoded, "%Y%m%d%H%M%S")[:6])

        return decoded, end_offset


class Any(Type):
    def __init__(self, name):
        super(Any, self).__init__(name, "ANY", None)

    def encode(self, data, encoded, values=None):
        encoded.extend(data)

    def decode(self, data, offset, values=None):
        start = offset
        offset = skip_tag(data, offset)
        length, offset = decode_length(data, offset)
        end_offset = offset + length

        return data[start:end_offset], end_offset


class AnyDefinedBy(Type):
    def __init__(self, name, type_member, choices):
        super(AnyDefinedBy, self).__init__(name, "ANY DEFINED BY", None, None)
        self.type_member = type_member
        self.choices = choices

    def encode(self, data, encoded, values=None):
        if self.choices:
            try:
                self.choices[values[self.type_member]].encode(data, encoded)
            except KeyError:
                raise EncodeError(
                    "Bad AnyDefinedBy choice {}.".format(values[self.type_member])
                )
        else:
            encoded.extend(data)

    def decode(self, data, offset, values=None):
        """

        :param data:
        :param int offset: Byte offset in ASN1 data
        :param dict values: Dictionary of already decoded values in containing type
        :return:
        """
        if self.choices:
            try:
                return self.choices[values[self.type_member]].decode(data, offset)
            except KeyError:
                raise DecodeError(
                    "Bad AnyDefinedBy choice {}.".format(values[self.type_member]),
                    offset=offset,
                )
        else:
            start = offset
            offset = skip_tag(data, offset)
            length, offset = decode_length(data, offset)
            end_offset = offset + length

            return data[start:end_offset], end_offset


class ExplicitTag(StandardEncodeMixin, StandardDecodeMixin, Type):
    # no_error_location = True
    indefinite_allowed = True
    # Whether anything is taken after what is tagged.
    lenient = False

    def same(self, a, b, depth=0):
        return self.inner.same(a, b, depth)

    def __init__(self, name, inner):
        super(ExplicitTag, self).__init__(name, "ExplicitTag", None)
        self.inner = inner

    def set_default(self, value):
        self.inner.set_default(value)

    def set_unknown_default(self):
        self.inner.set_unknown_default()

    def get_default(self):
        return self.inner.get_default()

    def is_default(self, value):
        return self.inner.is_default(value)

    def has_default(self):
        return self.inner.has_default()

    def has_known_default(self):
        return self.inner.has_known_default()

    def set_tag(self, number, flags):
        super(ExplicitTag, self).set_tag(number, flags | Encoding.CONSTRUCTED)

    # An ANY DEFINED BY that is tagged, as the value of an otherName is, is
    # defined by the members around the tag.
    content_takes_values = True

    def encode_content(self, data, values=None):
        encoded_inner = bytearray()
        self.inner.encode(data, encoded_inner, values)
        return encoded_inner

    def decode_content_with_values(self, data, offset, length, values):
        decoded, end_offset = self.inner.decode(data, offset, values)

        check_decode_error(self.inner, decoded, data, offset)

        # Verify End of Contents tag exists for Indefinite field
        if length is None:
            if not detect_end_of_contents_tag(data, end_offset):
                raise NoEndOfContentsTagError(
                    "Expected end-of-contents tag.", offset=end_offset, location=self
                )
            end_offset += 2
        else:
            # What is tagged is all of the contents, but for a lenient
            # reader.
            check_within(end_offset, offset + length)

            if end_offset != offset + length and not self.lenient:
                raise DecodeError(
                    "Expected the end of {}, but got more data.".format(self.name),
                    offset=end_offset,
                )

            end_offset = offset + length

        return decoded, end_offset


class Recursive(compiler.Recursive, Type):
    def same(self, a, b, depth=0):
        return self.inner.same(a, b, depth)

    def __init__(self, name, type_name, module_name):
        super(Recursive, self).__init__(name, "RECURSIVE", None)
        self.type_name = type_name
        self.module_name = module_name
        self.tag_number = None
        self.tag_flags = None
        self.inner: typing.Any = None
        self.choice_parents = []

    def set_tag(self, number, flags):
        self.tag_number = number
        self.tag_flags = flags

    def set_inner_type(self, inner):
        self.inner = copy(inner)

        if self.tag_number is not None:
            self.inner.set_tag(self.tag_number, self.tag_flags)

        for choice_parent in self.choice_parents:
            choice_parent.add_tags([self])

    def encode(self, data, encoded, values=None):
        self.inner.encode(data, encoded)

    def decode(self, data, offset, values=None):
        return self.inner.decode(data, offset)


class CompiledType(compiler.CompiledType):
    def encode(self, data):
        encoded = bytearray()
        try:
            self._type.encode(data, encoded)
        except ErrorWithLocation as e:
            # Add member location
            e.add_location(self._type)
            raise e
        except depth.TooDeep:
            return depth.again(self).encode(data)

        return encoded

    def decode(self, data):
        decoded, length = self.decode_with_length(data)

        if length != len(data):
            raise DecodeError(
                "Expected {} byte(s), but got {}. Use decode_with_length() "
                "to decode the first of several values.".format(length, len(data)),
                offset=length,
                location=self._type,
            )

        return decoded

    @reports_decode_errors
    def decode_with_length(self, data):
        """
        Decode and return decoded values as well as length of binary data decoded
        :param data:
        :return:
        """
        try:
            decoded, offset = self._type.decode(bytearray(data), 0)
            # Raise DecodeError
            check_decode_error(self._type, decoded, data, offset)
        except ErrorWithLocation as e:
            # Add member location
            e.add_location(self._type)
            raise e
        return decoded, offset


def data_too_deep(_data, offset, *_args):
    return DecodeError(depth.DATA_TOO_DEEP, offset=offset)


def value_too_deep(*_args):
    return EncodeError(depth.VALUE_TOO_DEEP)


class DepthPolicy(depth.Policy):
    """The levels of BER and DER, as the runtime for Rust has them: an
    explicit tag is of the level of what it is around, and an ANY DEFINED
    BY is a level above the type of its choice. A string may be in parts,
    and an addition of a later version that is skipped in itself.

    """

    def children(self, node):
        if isinstance(node, MembersType):
            return list(node.root_members) + flatten(node.additions or [])
        elif isinstance(node, Choice):
            return node.members
        elif isinstance(node, AnyDefinedBy):
            return list(node.choices.values()) if node.choices else []
        elif isinstance(node, (ExplicitTag, Recursive)):
            return [node.inner]

        element = getattr(node, "element_type", None)

        return [] if element is None else [element]

    def extra(self, node):
        return 0 if isinstance(node, (ExplicitTag, Recursive)) else 1

    def sensitive(self, node):
        return isinstance(node, PrimitiveOrConstructedType) or (
            isinstance(node, MembersType) and node.additions is not None
        )

    def install(self, node, extra):
        if extra:
            node.encode = depth.level(node.encode, value_too_deep)
            node.decode = depth.level(node.decode, data_too_deep)
        elif isinstance(node, ExplicitTag):
            # The tag is where the value is.
            node.depth_checked = True


class Compiler(compiler.Compiler):
    ENCODES_OPEN_TYPES = True

    # What is wrapped around a type with an explicit tag.
    explicit_tag_class = ExplicitTag

    def depth_policy(self):
        return DepthPolicy()

    def __init__(self, specification, numeric_enums=False, lenient=False):
        super().__init__(specification, numeric_enums)
        self._lenient = lenient

    def process_type(self, type_name, type_descriptor, module_name):
        compiled_type = self.compile_type(type_name, type_descriptor, module_name)

        return CompiledType(compiled_type)

    def compile_implicit_type(self, name, type_descriptor, module_name):
        compiled = self.compile_ber_type(name, type_descriptor, module_name)

        if self._lenient and isinstance(compiled, MembersType):
            compiled.lenient = True

        return compiled

    def compile_type(self, name, type_descriptor, module_name):
        compiled = self.compile_tagged_type(name, type_descriptor, module_name)

        if self._lenient and isinstance(compiled, ExplicitTag):
            compiled.lenient = True

        return compiled

    def compile_ber_type(self, name, type_descriptor, module_name):
        type_name = type_descriptor["type"]

        compiled: Type
        if type_name == "SEQUENCE":
            compiled = Sequence(
                name, *self.compile_members(type_descriptor["members"], module_name)
            )
            compiled.root_after = root_after_additions(type_descriptor["members"])
        elif type_name == "SEQUENCE OF":
            compiled = SequenceOf(
                name, self.compile_type("", type_descriptor["element"], module_name)
            )
        elif type_name == "SET":
            compiled = Set(
                name,
                *self.compile_members(
                    type_descriptor["members"], module_name, sort_by_tag=True
                ),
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
        elif type_name == "DATE":
            compiled = Date(name)
        elif type_name == "TIME-OF-DAY":
            compiled = TimeOfDay(name)
        elif type_name == "DATE-TIME":
            compiled = DateTime(name)
        elif type_name == "DURATION":
            compiled = Duration(name)
        elif type_name == "BIT STRING":
            has_named_bits = "named-bits" in type_descriptor
            compiled = BitString(name, has_named_bits)
        elif type_name in ["ANY", "OpenType"]:
            # An open type is the encoding of its value as it is.
            compiled = Any(name)
        elif type_name == "ANY DEFINED BY":
            choices = {}

            for key, value in type_descriptor["choices"].items():
                choices[key] = self.compile_type(key, value, module_name)

            compiled = AnyDefinedBy(name, type_descriptor["value"], choices)
        elif type_name == "NULL":
            compiled = Null(name)
        elif type_name == "EXTERNAL":
            compiled = Sequence(
                name,
                *self.compile_members(
                    self.external_type_descriptor()["members"], module_name
                ),
            )
            compiled.set_tag(Tag.EXTERNAL, 0)
        elif type_name == "CHARACTER STRING":
            # Its associated type (X.680 44.5, X.690 8.24.1).
            compiled = Sequence(
                name,
                *self.compile_members(
                    self.character_string_type_descriptor()["members"], module_name
                ),
            )
            compiled.set_tag(Tag.CHARACTER_STRING, 0)
        elif type_name == "ObjectDescriptor":
            compiled = ObjectDescriptor(name)
        else:
            if type_name in self.types_backtrace:
                compiled = Recursive(name, type_name, module_name)
                self.recursive_types.append(compiled)
            else:
                compiled = self.compile_user_type(name, type_name, module_name)

        return compiled

    def compile_tagged_type(self, name, type_descriptor, module_name):
        module_name = self.get_module_name(type_descriptor, module_name)
        compiled = self.compile_implicit_type(name, type_descriptor, module_name)

        if self.is_explicit_tag(type_descriptor):
            compiled = self.explicit_tag_class(name, compiled)

        # Set any given tag.
        if "tag" in type_descriptor:
            compiled = self.copy(compiled)
            tag = type_descriptor["tag"]
            class_ = tag.get("class", None)

            if class_ == "APPLICATION":
                flags = Class.APPLICATION
            elif class_ == "PRIVATE":
                flags = Class.PRIVATE
            elif class_ == "UNIVERSAL":
                flags = 0
            else:
                flags = Class.CONTEXT_SPECIFIC

            compiled.set_tag(tag["number"], flags)

        return compiled

    def compile_members(self, members, module_name, sort_by_tag=False):
        compiled_members: list[typing.Any] = []
        in_extension = False
        additions: list[typing.Any] | None = None

        for member in members:
            if member == EXTENSION_MARKER:
                in_extension = not in_extension

                if in_extension:
                    additions = []
            elif in_extension:
                self.compile_extension_member(member, module_name, additions)
            else:
                self.compile_root_member(member, module_name, compiled_members)

        if sort_by_tag:
            compiled_members = self.sort_members_by_tag(
                compiled_members, members, module_name
            )

        return compiled_members, additions

    def compile_extension_member(self, member, module_name, additions):
        if isinstance(member, list):
            compiled_group = []

            for memb in member:
                compiled_member = self.compile_member(memb, module_name)
                compiled_group.append(compiled_member)

            additions.append(compiled_group)
        else:
            compiled_member = self.compile_member(member, module_name)
            additions.append(compiled_member)


class BERCodec(Codec):
    @staticmethod
    def compile_dict(specification, numeric_enums=False, lenient=False):
        return Compiler(specification, numeric_enums, lenient).process()

    @staticmethod
    def decode_full_length(data):
        return decode_full_length(data)


def decode_full_length(data):
    """
    Get total byte length of ASN1 element (tag + contents length)
    :param data:
    :return:
    """
    try:
        return skip_tag_length_contents(bytearray(data), 0)
    except MissingDataError as e:
        return e.offset + e.expected_length
    except OutOfByteDataError:
        return None
