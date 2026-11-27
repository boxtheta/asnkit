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
    def __init__(self, name, members, type_name):
        super(MembersType, self).__init__(name, type_name)
        self.members = members

    def encode(self, data):
        values = {}

        for member in self.members:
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
            elif member.optional or member.has_default():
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
        expect(data, dict, "object")
        values: dict[str, typing.Any] = {}

        for member in self.members:
            name = member.name

            if name in data:
                try:
                    if isinstance(member, AnyDefinedBy):
                        value = member.decode(data[name], values)
                    else:
                        value = member.decode(data[name])
                except ErrorWithLocation as e:
                    # Add member location
                    e.add_location(member)
                    raise e
                values[name] = value
            elif member.optional:
                pass
            elif member.has_known_default():
                values[name] = member.get_default()
            elif member.has_default():
                # Of a value not known, it is not in the value.
                pass
            else:
                raise DecodeError(
                    "{} member '{}' not found in the object.".format(
                        self.__class__.__name__, name
                    )
                )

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
        # The special values are strings (X.697 23.2).
        if data == float("inf"):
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
            return data
        elif isinstance(data, int) and not isinstance(data, bool):
            # A number with no fraction is one too (X.697 23.3).
            try:
                return float(data)
            except OverflowError:
                return math.copysign(float("inf"), data)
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
        if isinstance(data, str) and data in self.names:
            return self.names[data] if self.numeric else data
        elif self.has_extension_marker:
            return None
        else:
            raise DecodeError(
                "Expected enumeration value {}, but got '{}'.".format(
                    self.format_values(), data
                )
            )


class Sequence(MembersType):
    def __init__(self, name, members):
        super(Sequence, self).__init__(name, members, "SEQUENCE")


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
        values = []

        for entry in data:
            value = self.element_type.encode(entry)
            values.append(value)

        return values

    def decode(self, data):
        values = []

        for element_data in expect(data, list, "array"):
            value = self.element_type.decode(element_data)
            values.append(value)

        return values

    def __repr__(self):
        return "SequenceOf({}, {})".format(self.name, self.element_type)


class Set(MembersType):
    def __init__(self, name, members):
        super(Set, self).__init__(name, members, "SET")


class SetOf(Type):
    def __init__(self, name, element_type):
        super(SetOf, self).__init__(name, "SET OF")
        self.element_type = element_type

    def encode(self, data):
        values = []

        for entry in data:
            value = self.element_type.encode(entry)
            values.append(value)

        return values

    def decode(self, data):
        values = []

        for element_data in expect(data, list, "array"):
            value = self.element_type.decode(element_data)
            values.append(value)

        return values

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
        if not expect(data, dict, "object"):
            raise DecodeError("Expected an alternative of the CHOICE.")

        name, value = next(iter(data.items()))

        if name in self.name_to_member:
            member = self.name_to_member[name]
        elif self.has_extension_marker:
            return (None, None)
        else:
            raise DecodeError(
                "Expected choice {}, but got '{}'.".format(self.format_names(), name)
            )
        try:
            return (name, member.decode(value))
        except ErrorWithLocation as e:
            # Add member location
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
        return utc_time_to_datetime(expect(data, str, "string"))


class GeneralizedTime(StringType):
    def encode(self, data):
        return generalized_time_from_datetime(data)

    def decode(self, data):
        return generalized_time_to_datetime(expect(data, str, "string"))


class Date(StringType):
    def encode(self, data):
        return str(data)

    def decode(self, data):
        return datetime.date(
            *time.strptime(expect(data, str, "string"), "%Y-%m-%d")[:3]
        )


class TimeOfDay(StringType):
    def encode(self, data):
        check_local_time(data)

        return str(data)

    def decode(self, data):
        return datetime.time(
            *time.strptime(expect(data, str, "string"), "%H:%M:%S")[3:6]
        )


class Duration(StringType):
    def encode(self, data):
        validate_duration(data)
        return data

    def decode(self, data):
        validate_duration(expect(data, str, "string"))
        return data


class DateTime(StringType):
    def encode(self, data):
        check_local_time(data)

        return str(data).replace(" ", "T")

    def decode(self, data):
        return datetime.datetime(
            *time.strptime(expect(data, str, "string"), "%Y-%m-%dT%H:%M:%S")[:6]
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
        try:
            return self._type.decode(json.loads(data.decode("utf-8")))
        except ErrorWithLocation as e:
            # Add member location
            e.add_location(self._type)
            raise e


class Compiler(compiler.Compiler):
    def process_type(self, type_name, type_descriptor, module_name):
        compiled_type = self.compile_type(type_name, type_descriptor, module_name)

        return CompiledType(compiled_type)

    def compile_type(self, name, type_descriptor, module_name):
        module_name = self.get_module_name(type_descriptor, module_name)
        type_name = type_descriptor["type"]

        compiled: Type
        if type_name == "SEQUENCE":
            members, _ = self.compile_members(type_descriptor["members"], module_name)
            compiled = Sequence(name, members)
        elif type_name == "SEQUENCE OF":
            compiled = SequenceOf(
                name, self.compile_type("", type_descriptor["element"], module_name)
            )
        elif type_name == "SET":
            members, _ = self.compile_members(type_descriptor["members"], module_name)
            compiled = Set(name, members)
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

        return compiled


class JERCodec(Codec):
    @staticmethod
    def compile_dict(specification, numeric_enums=False, lenient=False):
        return Compiler(specification, numeric_enums).process()

    @staticmethod
    def decode_full_length(data):
        return decode_full_length(data)


def decode_full_length(_data):
    raise DecodeError("Decode length is not supported for this codec.")
