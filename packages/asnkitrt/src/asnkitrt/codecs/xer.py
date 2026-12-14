# Copyright (c) 2025 BoxTheta
# Copyright (c) 2017-2019 Erik Moqvist
#
# SPDX-License-Identifier: MIT

"""XML Encoding Rules (XER) codec."""

import binascii
import datetime
import decimal
import math
import re
import time
import typing
from xml.etree import ElementTree
from xml.parsers import expat

from .duration import canonical_duration, validate_duration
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
from . import depth
from .compiler import enum_values_as_dict
from .jer import (
    INTEGER_TOO_LARGE_FOR_REAL,
    TIME,
    addition_units,
    additions_flattened,
    member_error,
)


def element_name_of(type_descriptor, given=True):
    """The name of the elements of a SEQUENCE OF or a SET OF: the one they
    are given, if `given`, or else the name of their type, which is
    SEQUENCE for an EXTERNAL and a CHARACTER STRING (X.680 12.36, Table 4).

    """

    element_type = type_descriptor["element"]["type"]

    if given and type_descriptor.get("element_name"):
        return type_descriptor["element_name"]
    elif element_type in ["CHARACTER STRING", "EXTERNAL"]:
        return "SEQUENCE"

    return element_type


# The names of the control characters in an "xmlcstring", by their code
# (X.680 12.15.5, Table 3). Tab, line feed and carriage return are
# written as they are.
CONTROLS = [
    "nul", "soh", "stx", "etx", "eot", "enq", "ack", "bel", "bs", "", "", "vt",
    "ff", "", "so", "si", "dle", "dc1", "dc2", "dc3", "dc4", "nak", "syn", "etb",
    "can", "em", "sub", "esc", "is4", "is3", "is2", "is1",
]  # fmt: skip
CONTROL_CODES = {name: code for code, name in enumerate(CONTROLS) if name}

# A control character is first an element with this before its name,
# which no identifier of ASN.1 has, so that it is told from an element of
# a member, and then written as `<bel/>`, with no space (X.680 12.15.5).
CONTROL_PREFIX = "ctl--"
CONTROL_TAG = re.compile(rb"<ctl--([a-z0-9]+) />")


def add_text(element, text):
    """Set the text of `element` to `text`, with its control characters as
    empty elements.

    """

    last = None

    # The control characters are those split at, each between two parts
    # of text, which may be a tab, a line feed or a carriage return alone.
    parts = re.split(r"([\x00-\x08\x0b\x0c\x0e-\x1f])", text)

    for index, part in enumerate(parts):
        if index % 2:
            last = ElementTree.SubElement(element, CONTROL_PREFIX + CONTROLS[ord(part)])
        elif part:
            if last is None:
                element.text = part
            else:
                last.tail = part


def text_of(element):
    """The text of `element`, in which a control character is an empty
    element, as `<bel/>`.

    """

    parts = [element.text or ""]

    for child in element:
        if child.tag not in CONTROL_CODES or len(child) or child.text:
            raise DecodeError("Expected text in the XML element.")

        parts.append(chr(CONTROL_CODES[child.tag]))
        parts.append(child.tail or "")

    return "".join(parts)


XML_SPACE = re.compile("[ \t\n\r]")
XML_SPACES = " \t\n\r"


def without_space(text):
    return XML_SPACE.sub("", text or "")


def is_blank(text):
    """Whether `text` is nothing but white-space of XML (X.693 8.3.4)."""

    return not (text or "").strip(XML_SPACES)


def only_elements(element):
    """That `element` has no text but white-space, before, between and
    after its elements, as a value of elements has (X.680 16.2, X.693
    8.3.4).

    """

    if not is_blank(element.text) or not all(is_blank(child.tail) for child in element):
        raise DecodeError("Expected elements, not text.")


def check_empty(element, message):
    """That `element` is empty, as an element of a value that is its name."""

    if element.text is not None or len(element):
        raise DecodeError(message)


def text_or_nothing(element):
    """The text of `element`, which has no elements in it, or ''."""

    if len(element):
        raise DecodeError("Expected text, not elements.")

    return element.text or ""


def text_in(element):
    """The text of `element`, which has no elements in it."""

    if len(element):
        raise DecodeError("Expected text, not elements.")

    if element.text is None:
        raise DecodeError("Expected text in the XML element.")

    return element.text


def time_text(element):
    """The `xmltstring` of `element`, with no white-space around it
    (X.680 12.1.4, 38.3.2), as it is not of the value, and not as in the
    `xmlcstring` of a UTCTime or a GeneralizedTime, which it is a character
    of.

    """

    return text_in(element).strip(XML_SPACES)


# The XML declaration of XER (X.693 8.2.1, 8.2.2).
DECLARATION = '<?xml version="1.0" encoding="UTF-8"?>'


def pseudo_attribute(declaration, name):
    """The value of the pseudo-attribute `name` of an XML declaration, or
    None if it does not have it.

    """

    at = declaration.find(name)

    if at < 0:
        return None

    rest = declaration[at + len(name) :].lstrip(XML_SPACES)

    if not rest.startswith("="):
        return None

    rest = rest[1:].lstrip(XML_SPACES)

    if not rest or rest[0] not in "\"'":
        return None

    end = rest.find(rest[0], 1)

    return rest[1:end] if end >= 0 else None


def prolog(text, lenient):
    """What comes before the document element (X.693 8.2): nothing, or the
    declaration of XER and white-space, or if `lenient`, a byte order mark,
    white-space, and any declaration of XML 1.0 in UTF-8. Another version
    or encoding would be read as another text, and is an error even then.
    Returns the text after the byte order mark.

    An error is at the start of the document, or at the declaration, after
    the byte order mark.

    """

    at = 0

    if text.startswith("\ufeff"):
        if not lenient:
            raise DecodeError("XER has no byte order mark.", 0)

        text = text[1:]
        at = 3

    if text.startswith("<?xml") and (
        text[5:6] in tuple(XML_SPACES) or text[5:7] == "?>"
    ):
        end = text.find("?>")
        declaration = text[: end + 2] if end >= 0 else text

        if pseudo_attribute(declaration, "version") != "1.0":
            raise DecodeError("The document is not of XML 1.0.", at)

        encoding = pseudo_attribute(declaration, "encoding")

        if encoding is not None and encoding.upper() != "UTF-8":
            raise DecodeError("The document is not in UTF-8.", at)

        if not lenient and not text.startswith(DECLARATION):
            raise DecodeError(
                'The XML declaration of XER is <?xml version="1.0" encoding="UTF-8"?>.',
                at,
            )
    elif not lenient and text[:1] in tuple(XML_SPACES) and text[:1]:
        raise DecodeError(
            "XER has white-space before the document element only after the XML "
            "declaration.",
            at,
        )

    return text


# How deep elements may be nested, as the other runtimes take.
MAX_DEPTH = 128


class Element(ElementTree.Element):
    """An element as `parse()` reads it if told to, with `at`, the offset of
    the `<` of its start tag in the data, in bytes.

    """

    at = 0


def offset_of(element):
    """The offset of the start tag of `element`, if `parse()` told it."""

    return getattr(element, "at", None)


class TreeBuilder:
    """The elements of a document, as expat reads them, with what BASIC-XER
    does not have an error, or left out if `lenient`. `document` is the
    whole data, and `base` where in it what `parser` reads begins, after
    the byte order mark. Each element is an `Element`, with where it is,
    if `where`, which takes longer.

    """

    def __init__(self, lenient, parser, document, base, where=False):
        self.lenient = lenient
        self.positions = where
        self.parser = parser
        self.document = document
        self.base = base
        self.root = None
        self.stack = []
        # The text read since the last element began or ended.
        self.pieces = []

    def where(self):
        """The offset in the data of what the parser is at."""

        return self.base + self.parser.CurrentByteIndex

    def flush(self):
        """Puts the text read before the first child of the element that
        is open, or after its last child.

        """

        if self.pieces and self.stack:
            text = "".join(self.pieces)
            parent = self.stack[-1]

            if len(parent):
                parent[-1].tail = text
            else:
                parent.text = text

        self.pieces = []

    def start(self, name, attributes):
        self.flush()

        if len(self.stack) >= MAX_DEPTH:
            raise DecodeError("The XML is nested too deeply.", self.where())

        if self.lenient:
            name = name.rpartition(":")[2]
        elif attributes:
            # A namespace is declared with an attribute too.
            raise DecodeError("XER has no attributes.", self.where())
        elif ":" in name:
            raise DecodeError("XER has no namespaces.", self.where())

        element: ElementTree.Element

        if self.positions:
            element = Element(name)
            element.at = self.where()
        else:
            element = ElementTree.Element(name)

        if self.stack:
            self.stack[-1].append(element)
        else:
            self.root = element

        self.stack.append(element)

    def end(self, _name):
        self.flush()
        self.stack.pop()

    def data(self, text):
        # Around the document element, it is white-space, as expat has it.
        if self.stack:
            self.pieces.append(text)

    def comment(self, _text):
        if not self.lenient:
            raise DecodeError("XER has no comments.", self.where())

    def processing_instruction(self, _target, _data):
        if not self.lenient:
            raise DecodeError("XER has no processing instructions.", self.where())

    def cdata(self):
        if not self.lenient:
            # Expat tells where it begins before it reads it, and what is not
            # XML in it comes first.
            at = self.where()
            close = self.document.find(b"]]>", at + 9)

            if close < 0 or bad_character(self.document, at + 9, close) is not None:
                raise malformed(self.document, at)

            raise DecodeError("XER has no CDATA sections.", at)

    def doctype(self, *_args):
        # A document type declaration can define entities, which are made
        # as large as they say and read from where they say. Expat tells
        # it after its name, where it begins is before.
        raise DecodeError(
            "A document type declaration is not supported.",
            max(self.document.rfind(b"<!DOCTYPE", 0, self.where() + 1), 0),
        )


def parse(data, lenient, where=False):
    """The document element of `data`. BASIC-XER has no attributes,
    namespaces, comments, processing instructions or CDATA sections, and
    no XML declaration but one (X.693 8.1.2, 8.2.1, 8.3.1), so each is an
    error, but if `lenient`, when they are left out, the name of an element
    is its local name, and any declaration of XML 1.0 in UTF-8 is taken.

    Each element has the offset of its start tag if `where`, and an error
    the offset of what it is about, in bytes of `data`: an element, a comment, a
    processing instruction, a CDATA section or a document type
    declaration, where it begins; what `diagnose()` finds of XML that is
    not XML.

    """

    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError as error:
        raise DecodeError("Expected UTF-8.", error.start) from None

    rest = prolog(text, lenient)
    # Where `rest` is in `data`, after the byte order mark.
    base = 3 if len(rest) != len(text) else 0
    data = bytes(data)
    # With no namespaces, a prefix is part of a name, as it is read in
    # the other runtimes, also one that is not declared.
    parser = expat.ParserCreate()
    builder = TreeBuilder(lenient, parser, data, base, where)
    parser.SetParamEntityParsing(expat.XML_PARAM_ENTITY_PARSING_NEVER)
    parser.StartElementHandler = builder.start
    parser.EndElementHandler = builder.end
    parser.CharacterDataHandler = builder.data
    parser.CommentHandler = builder.comment
    parser.ProcessingInstructionHandler = builder.processing_instruction
    parser.StartCdataSectionHandler = builder.cdata
    parser.StartDoctypeDeclHandler = builder.doctype

    try:
        parser.Parse(rest, True)
    except expat.ExpatError:
        raise malformed(data, base + parser.ErrorByteIndex) from None

    return builder.root


def malformed(data, at):
    """The error of XML that expat refused at `at`: what `diagnose()` finds,
    or else that it is not XML, where expat found it.

    """

    error = diagnose(data)

    return DecodeError("Bad XML.", at) if error is None else error


# What `diagnose()` tells, as the other runtimes do. The XML ends before
# its document element does, or has none.
ENDS = "The XML ends before the document element is closed."
END_TAG = "The XML has an end tag that does not match its start tag."
TAG = "The XML has a tag that is not well formed."
REFERENCE = "The XML has a reference that is not to a character."
CHARACTER = "The XML has a character that XML does not allow."
OUTSIDE = "The XML has something other than white-space outside the document element."
DECLARED_AGAIN = "The XML has an XML declaration that is not at its start."
MARKUP = "The XML has markup that is not well formed."
DOCTYPE = "A document type declaration is not supported."

# A character XML does not allow (XML 1.0 2.2).
NOT_XML_CHARACTER = re.compile("[^\t\n\r\x20-\ud7ff\ue000-\ufffd\U00010000-\U0010ffff]")
NOT_SPACE = re.compile(rb"[^ \t\r\n]")
TEXT_END = re.compile(rb"[<&]")
NAME = re.compile(rb"[A-Za-z_:\x80-\xff][A-Za-z0-9_:.\x80-\xff-]*")
SPACES = re.compile(rb"[ \t\r\n]*")
DIGITS = re.compile(rb"[0-9]*")
HEX_DIGITS = re.compile(rb"[0-9a-fA-F]*")
FIVE_ENTITIES = (b"lt", b"gt", b"amp", b"quot", b"apos")


def xml_name(data, at):
    """The name of XML at `at`, empty if there is none, and the offset after
    it, of which the characters that are not ASCII are not looked at.

    """

    match = NAME.match(data, at)

    if match is None:
        return b"", at

    return match.group(), match.end()


def skip_space(data, at):
    return typing.cast(re.Match, SPACES.match(data, at)).end()


def bad_character(data, start, end):
    """Where the first character of `data[start:end]` that XML does not
    allow is, if there is one.

    """

    try:
        text = data[start:end].decode("utf-8")
    except UnicodeDecodeError:
        return None

    match = NOT_XML_CHARACTER.search(text)

    if match is None:
        return None

    return start + len(text[: match.start()].encode("utf-8"))


class Malformed(Exception):
    """What `diagnose()` found, as a `DecodeError`."""

    def __init__(self, message, offset):
        super().__init__(message)
        self.error = DecodeError(message, offset)


def diagnose(data):
    """What is wrong with `data`, XML that expat refused, and where: the
    first thing in it that XML does not allow, at the `<` of the tag or the
    markup, the `&` of the reference or the character it is, or at the end
    of `data` if it ends too soon. None if it finds nothing wrong.

    Expat, and the readers of the other runtimes, refuse the same XML, but
    each tells it in its own words and at its own place, so the runtimes
    for Rust, Python and the JVM each look at it this same way to tell
    why. It reads only as much as XER needs, without the document type
    declaration, which is refused, and with names of any characters that
    are not ASCII.

    """

    try:
        _diagnose(data)
    except Malformed as malformed:
        return malformed.error

    return None


def _diagnose(data):
    end = len(data)
    start = 3 if data.startswith(b"\xef\xbb\xbf") else 0
    at = start
    # The names of the elements that are open.
    open_names: list[bytes] = []
    rooted = False

    while True:
        if at >= end:
            if rooted and not open_names:
                return

            raise Malformed(ENDS, end)

        byte = data[at]

        if byte == 0x26:
            if not open_names:
                raise Malformed(OUTSIDE, at)

            at = diagnose_reference(data, at)
        elif byte != 0x3C:
            # Text, up to the next markup or reference: the first of a
            # character XML does not allow, something outside the document
            # element that is not white-space, and ]]>, in that order where
            # they are at the same place.
            match = TEXT_END.search(data, at)
            run_end = end if match is None else match.start()
            found = []
            bad = bad_character(data, at, run_end)

            if bad is not None:
                found.append((bad, 0, CHARACTER))

            if not open_names:
                outside = NOT_SPACE.search(data, at, run_end)

                if outside is not None:
                    found.append((outside.start(), 1, OUTSIDE))

            ends_cdata = data.find(b"]]>", at, run_end)

            if ends_cdata >= 0:
                found.append((ends_cdata, 2, MARKUP))

            if found:
                offset, _, message = min(found)

                raise Malformed(message, offset)

            at = run_end
        elif data.startswith(b"<?", at):
            target, after = xml_name(data, at + 2)
            close = data.find(b"?>", at + 2)

            if close < 0:
                raise Malformed(ENDS, end)

            if not target or (after < close and data[after] not in b" \t\r\n"):
                raise Malformed(MARKUP, at)

            if target.lower() == b"xml" and at != start:
                raise Malformed(DECLARED_AGAIN, at)

            bad = bad_character(data, after, close)

            if bad is not None:
                raise Malformed(CHARACTER, bad)

            at = close + 2
        elif data.startswith(b"<!--", at):
            # A comment has no -- but the one it ends with.
            dashes = data.find(b"--", at + 4)

            if dashes < 0 or dashes + 2 >= end:
                raise Malformed(ENDS, end)

            if data[dashes + 2] != 0x3E:
                raise Malformed(MARKUP, at)

            bad = bad_character(data, at + 4, dashes)

            if bad is not None:
                raise Malformed(CHARACTER, bad)

            at = dashes + 3
        elif data.startswith(b"<![CDATA[", at):
            if not open_names:
                raise Malformed(OUTSIDE, at)

            close = data.find(b"]]>", at + 9)

            if close < 0:
                raise Malformed(ENDS, end)

            bad = bad_character(data, at + 9, close)

            if bad is not None:
                raise Malformed(CHARACTER, bad)

            at = close + 3
        elif data.startswith(b"<!DOCTYPE", at):
            raise Malformed(DOCTYPE, at)
        elif data.startswith(b"<!", at):
            # Of which the XML ends before it can be told.
            rest = data[at:]

            if any(
                markup.startswith(rest)
                for markup in (b"<!--", b"<![CDATA[", b"<!DOCTYPE")
            ):
                raise Malformed(ENDS, end)

            raise Malformed(MARKUP, at)
        elif data.startswith(b"</", at):
            name, after = xml_name(data, at + 2)
            after = skip_space(data, after)

            if after >= end:
                raise Malformed(ENDS, end)

            if data[after] != 0x3E or not name:
                raise Malformed(TAG, at)

            if not open_names or open_names[-1] != name:
                raise Malformed(END_TAG, at)

            open_names.pop()
            at = after + 1
        else:
            if rooted and not open_names:
                raise Malformed(OUTSIDE, at)

            name, at, empty = diagnose_start_tag(data, at)

            if not empty:
                open_names.append(name)

            rooted = True


def diagnose_start_tag(data, at):
    """The name, the offset after the start tag at `at` and whether the
    element is empty, or `Malformed`.

    """

    end = len(data)
    name, after = xml_name(data, at + 1)
    attributes = []

    if not name:
        raise Malformed(ENDS, end) if after >= end else Malformed(TAG, at)

    while True:
        spaced = skip_space(data, after)

        if spaced >= end:
            raise Malformed(ENDS, end)

        byte = data[spaced]

        if byte == 0x3E:
            return name, spaced + 1, False
        elif byte == 0x2F:
            if spaced + 1 >= end:
                raise Malformed(ENDS, end)

            if data[spaced + 1] != 0x3E:
                raise Malformed(TAG, at)

            return name, spaced + 2, True
        elif spaced == after:
            # An attribute is after white-space.
            raise Malformed(TAG, at)

        attribute, following = xml_name(data, spaced)

        if not attribute or attribute in attributes:
            raise Malformed(TAG, at)

        attributes.append(attribute)
        following = skip_space(data, following)

        if following >= end:
            raise Malformed(ENDS, end)

        if data[following] != 0x3D:
            raise Malformed(TAG, at)

        following = skip_space(data, following + 1)

        if following >= end:
            raise Malformed(ENDS, end)

        quote = data[following]

        if quote not in b"\"'":
            raise Malformed(TAG, at)

        close = data.find(bytes([quote]), following + 1)

        if close < 0:
            raise Malformed(ENDS, end)

        # The value has no <, and its references and characters are of XML.
        inside = following + 1

        while inside < close:
            byte = data[inside]

            if byte == 0x3C:
                raise Malformed(TAG, at)
            elif byte == 0x26:
                inside = diagnose_reference(data, inside)
            else:
                stop = data.find(b"&", inside, close)
                stop = close if stop < 0 else stop
                less = data.find(b"<", inside, stop)
                bad = bad_character(data, inside, stop if less < 0 else less)

                if bad is not None:
                    raise Malformed(CHARACTER, bad)

                if less >= 0:
                    raise Malformed(TAG, at)

                inside = stop

        after = close + 1


def diagnose_reference(data, at):
    """The offset after the reference at `at`, or `Malformed`: one of the
    five names XML has, or the number of a character it has, then `;`.

    """

    end = len(data)

    if data[at + 1 : at + 2] == b"#":
        is_hex = data[at + 2 : at + 3] == b"x"
        first = at + 2 + is_hex
        digits = HEX_DIGITS if is_hex else DIGITS
        after = typing.cast(re.Match, digits.match(data, min(first, end))).end()

        if after >= end:
            raise Malformed(ENDS, end)

        if data[after] != 0x3B or after == first:
            raise Malformed(REFERENCE, at)

        code = int(data[first:after], 16 if is_hex else 10)

        if code > 0x10FFFF or 0xD800 <= code < 0xE000:
            raise Malformed(REFERENCE, at)

        if NOT_XML_CHARACTER.match(chr(code)):
            raise Malformed(REFERENCE, at)

        return after + 1

    name, after = xml_name(data, at + 1)

    if after >= end:
        raise Malformed(ENDS, end)

    if data[after] != 0x3B or name not in FIVE_ENTITIES:
        raise Malformed(REFERENCE, at)

    return after + 1


def at_element(error, element):
    """Gives `error` the offset of the start tag of `element`, if it has
    none yet.

    """

    if isinstance(error, DecodeError) and error.offset is None:
        error.offset = offset_of(element)


def decode_boolean(element):
    """A BOOLEAN, <true/> or <false/> (X.680 18.3): an empty element and
    nothing else, but space.

    """

    if element.tag not in ("true", "false") or element.text or len(element):
        raise DecodeError("Expected <true/> or <false/>.")

    return element.tag == "true"


def indent_xml(element, indent, level=0):
    i = "\n" + level * indent

    # The control characters of a string are in its text.
    if len(element) and not element[0].tag.startswith(CONTROL_PREFIX):
        if not element.text or not element.text.strip():
            element.text = i + indent

        if not element.tail or not element.tail.strip():
            element.tail = i

        for child in element:
            indent_xml(child, indent, level + 1)

        # The last child ends where its parent does.
        if not child.tail or not child.tail.strip():
            child.tail = i
    else:
        if level and (not element.tail or not element.tail.strip()):
            element.tail = i


class Type(BaseType):
    # Whether it reads what XER was written as before.
    lenient = False
    # Whether an item of it in a SEQUENCE OF or a SET OF is its value, with
    # no element of its own, as one of a BOOLEAN, an ENUMERATED and a
    # CHOICE is (X.680 26.5, Table 5, X.693 8.3.5, 8.3.7).
    bare_items = False

    def __init__(self, name, type_name):
        super().__init__(name.replace(" ", "_"), type_name)

    def set_size_range(self, minimum, maximum, has_extension_marker):
        pass

    def encode_of(self, data):
        # Used by ArrayType
        return self.encode(data)

    def decode_of(self, element):
        # Used by ArrayType. An item is named after its type, or as the
        # SEQUENCE OF or the SET OF names it (X.680 26.9, 26.10).
        if element.tag != self.name:
            raise DecodeError("Expected an element named as the items of the type are.")

        return self.decode(element)


class StringType(Type):
    def __init__(self, name, type_name=None):
        if type_name is None:
            type_name = self.__class__.__name__

        super(StringType, self).__init__(name, type_name)

    def encode(self, data):
        element = ElementTree.Element(self.name)

        if len(data) > 0:
            add_text(element, data)

        return element

    def decode(self, element):
        return text_of(element)

    def __repr__(self):
        return "{}({})".format(self.__class__.__name__, self.name)


class MembersType(Type):
    def __init__(self, name, members, type_name, additions=None):
        super(MembersType, self).__init__(name, type_name)
        self.members = members
        # Where the additions begin and end in the members, if there is
        # an extension marker.
        self.additions = additions
        # The indexes of the members of each addition.
        self.units = []

    def encode(self, data):
        element = ElementTree.Element(self.name)
        missing = missing_members(self.members, self.units, data)

        for member, taken in zip(self.members, missing):
            name = member.name

            if name in data:
                try:
                    if isinstance(member, AnyDefinedBy):
                        member_element = member.encode(data[name], data)
                    else:
                        member_element = member.encode(data[name])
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

            element.append(member_element)

        return element

    def decode(self, element):
        """An element for each member that is there, those of a SEQUENCE in
        the order they are defined in (X.680 25.20), those of a SET in any
        (X.680 27.9). An element the type does not have is an addition of
        a later version if the type has an extension marker, which is left
        out (X.693 8.6.2, X.680 7.1): in a SEQUENCE, after the root members
        before the additions and before those after them. It is an error
        otherwise, but to a lenient decoder, which leaves it out too.

        """

        only_elements(element)

        in_any_order = isinstance(self, Set)
        indexes = {member.name: index for index, member in enumerate(self.members)}
        # Where the root members after the additions begin.
        after = self.additions[1] if self.additions else len(self.members)
        found = {}
        # Where the next member of a SEQUENCE may be.
        next_index = 0

        for child in element:
            name = child.tag
            index = indexes.get(name)

            if index is not None:
                if name in found:
                    raise member_error(
                        "The member is given more than once.", name, offset_of(child)
                    )

                if not in_any_order and index < next_index:
                    raise member_error(
                        "The member is out of the order of the SEQUENCE.",
                        name,
                        offset_of(child),
                    )

                found[name] = child
                next_index = index + 1
            elif self.lenient:
                pass
            elif self.additions is not None and (in_any_order or next_index <= after):
                next_index = max(next_index, after)
            else:
                raise member_error(
                    "The type has no member of this name.", name, offset_of(child)
                )

        values: dict[str, typing.Any] = {}
        missing = missing_members(self.members, self.units, found)

        for member, taken in zip(self.members, missing):
            name = member.name
            member_element = found.get(name)

            if member_element is not None:
                try:
                    if isinstance(member, AnyDefinedBy):
                        value = member.decode(member_element, values)
                    else:
                        value = member.decode(member_element)
                except ErrorWithLocation as e:
                    # Add member location
                    at_element(e, member_element)
                    e.add_location(member)
                    raise e
                values[name] = value
            elif taken == "default":
                values[name] = member.get_default()
            elif taken == "error":
                raise member_error("A member is not found in the element.", name)

        return values

    def __repr__(self):
        return "{}({}, [{}])".format(
            self.__class__.__name__,
            self.name,
            ", ".join([repr(member) for member in self.members]),
        )


class ArrayType(Type):
    def __init__(self, name, element_type, type_name):
        super(ArrayType, self).__init__(name, type_name)
        self.element_type = element_type

    def encode(self, data):
        element = ElementTree.Element(self.name)
        element.extend(in_items(self.element_type.encode_of, data))

        return element

    def decode(self, element):
        only_elements(element)
        items = list(element)

        return in_items(
            self.element_type.decode_of, items, lambda index: offset_of(items[index])
        )

    def __repr__(self):
        return "{}({}, {})".format(
            self.__class__.__name__, self.name, self.element_type
        )


class Boolean(Type):
    bare_items = True

    def __init__(self, name):
        super(Boolean, self).__init__(name, "BOOLEAN")

    def encode(self, data):
        element = ElementTree.Element(self.name)
        ElementTree.SubElement(element, "true" if data else "false")

        return element

    def decode(self, element):
        if (
            len(element) != 1
            or without_space(element.text)
            or without_space(element[0].tail)
        ):
            raise DecodeError("Expected <true/> or <false/>.")

        return decode_boolean(element[0])

    def encode_of(self, data):
        return ElementTree.Element("true" if data else "false")

    def decode_of(self, element):
        return decode_boolean(element)


class Integer(NamedNumbersMixin, Type):
    def __init__(self, name):
        super(Integer, self).__init__(name, "INTEGER")

    def encode(self, data):
        data = self.to_number(data)

        element = ElementTree.Element(self.name)
        element.text = str(data)

        return element

    def decode(self, element):
        text = text_or_nothing(element).strip(XML_SPACES)

        # An XMLSignedNumber (X.693 8.3.6): a number, with no zero before
        # its first digit (X.680 12.8), after a "-" or not, but -0 (X.680
        # 19.9, 19.13), and not all that int() takes, as the "_" of 1_000.
        if INTEGER.match(text) is None or text == "-0" or len(text.lstrip("-")) > 4300:
            raise DecodeError("Expected an integer.")

        return int(text)


INTEGER = re.compile(r"-?(0|[1-9][0-9]*)\Z")

TOO_LARGE_FOR_REAL = "The number is too large for a REAL, a float of 64 bits here."

TOO_CLOSE_TO_ZERO_FOR_REAL = (
    "The number is not 0 and too close to 0 for a REAL, a float of 64 bits here."
)

# A realnumber (X.680 12.9), after a "-" or not (X.680 21.6): its first
# digit is 0 only if it is its only digit or is before a point and a
# fraction that is not all 0, and the exponent has no 0 before its first
# digit (X.693 9.2.4).
REAL_NUMBER = re.compile(
    r"-?(0\.?|[1-9][0-9]*(\.[0-9]*)?([eE][-+]?(0|[1-9][0-9]*))?"
    r"|0\.[0-9]*[1-9][0-9]*([eE][-+]?(0|[1-9][0-9]*))?)"
)

# Any digits, as XER was written with, as 0.0E0, which a lenient decoder
# reads.
OLD_REAL_NUMBER = re.compile(r"-?[0-9]+(\.[0-9]*)?([eE][-+]?[0-9]+)?")


def xml_real(value):
    """A finite float as an XER realnumber, after "-" or not: 0 as "0"
    and minus zero as "-0" (X.680 21.6, X.693 9.2.1), and any other with an
    exponent, as repr() has it and E0 if it is at least 0.0001 and less
    than 10, else its fewest digits with one before the point. The digits
    are those of the float, so it reads back as the same float.

    """

    text = repr(value)

    if value == 0:
        return "-0" if math.copysign(1.0, value) < 0 else "0"

    if abs(value) < 10 and "e" not in text:
        return text + "E0"

    number = decimal.Decimal(repr(abs(value)))
    digits = "".join(str(digit) for digit in number.as_tuple().digits).rstrip("0")

    return "{}{}.{}E{}".format(
        "-" if value < 0 else "",
        digits[0],
        digits[1:] or "0",
        number.adjusted(),
    )


class Real(Type):
    def __init__(self, name):
        super(Real, self).__init__(name, "REAL")

    def encode(self, data):
        try:
            data = float(data)
        except OverflowError:
            raise EncodeError(INTEGER_TOO_LARGE_FOR_REAL) from None

        element = ElementTree.Element(self.name)

        # The special values are empty elements (X.680 21.9).
        if math.isnan(data):
            ElementTree.SubElement(element, "NOT-A-NUMBER")
        elif math.isinf(data):
            ElementTree.SubElement(
                element, "PLUS-INFINITY" if data > 0 else "MINUS-INFINITY"
            )
        else:
            element.text = xml_real(data)

        return element

    def decode(self, element):
        children = list(element)

        if not children:
            return decode_real(text_in(element).strip(XML_SPACES), self.lenient)
        elif (
            len(children) == 1 and is_blank(element.text) and is_blank(children[0].tail)
        ):
            # The special values are empty elements (X.693 8.3.8).
            special = children[0]

            if special.text is None and len(special) == 0:
                if special.tag == "PLUS-INFINITY":
                    return math.inf
                elif special.tag == "MINUS-INFINITY":
                    return -math.inf
                elif special.tag == "NOT-A-NUMBER":
                    return math.nan

        raise DecodeError("Expected a real.")


def decode_real(text, lenient=False):
    """The REAL of an XER real number, which has to be one a float holds:
    a number too large is not infinite, and one not 0 is not 0. A "-"
    before the number is that of minus zero too (X.680 21.8).

    """

    if not (OLD_REAL_NUMBER if lenient else REAL_NUMBER).fullmatch(text):
        raise DecodeError("Expected a real.")

    value = float(text)

    if math.isinf(value):
        raise DecodeError(TOO_LARGE_FOR_REAL)

    if value == 0 and re.search("[1-9]", re.split("[eE]", text)[0]):
        raise DecodeError(TOO_CLOSE_TO_ZERO_FOR_REAL)

    return value


class Null(Type):
    def __init__(self, name):
        super(Null, self).__init__(name, "NULL")

    def encode(self, data):
        return ElementTree.Element(self.name)

    def decode(self, element):
        # Nothing, but white-space (X.680 24.3, X.693 8.3.4).
        if len(element) or not is_blank(element.text):
            raise DecodeError("Expected nothing in the element of a NULL.")

        return None

    def decode_of(self, element):
        # Named as an item was written before, the identifier the items
        # are given, if lenient.
        if self.lenient and element.tag == getattr(self, "old_name", None):
            return self.decode(element)

        return super().decode_of(element)


class BitString(Type):
    def __init__(self, name):
        super(BitString, self).__init__(name, "BIT STRING")

    def encode(self, data):
        element = ElementTree.Element(self.name)

        if data[1] > 0:
            encoded = int(binascii.hexlify(data[0]), 16)
            encoded |= 0x80 << (8 * len(data[0]))
            element.text = bin(encoded)[10 : 10 + data[1]].upper()

        return element

    def decode(self, element):
        # An xmlbstring may have space in it (X.680 12.10).
        encoded = without_space(text_or_nothing(element))

        if encoded.strip("01"):
            raise DecodeError("Expected 0 and 1 in a BIT STRING.")

        number_of_bits = len(encoded)

        if number_of_bits == 0:
            decoded = b""
        else:
            value = int(encoded, 2)
            value |= 0x80 << number_of_bits
            rest = number_of_bits % 8

            if rest != 0:
                value <<= 8 - rest

            decoded = binascii.unhexlify(hex(value).rstrip("L")[4:])

        return (decoded, number_of_bits)


class OctetString(Type):
    def __init__(self, name):
        super(OctetString, self).__init__(name, "OCTET STRING")

    def encode(self, data):
        element = ElementTree.Element(self.name)

        if len(data) > 0:
            element.text = format_bytes(data).upper()

        return element

    def decode(self, element):
        # An xmlhstring may have space in it (X.680 12.12), and an odd
        # number of digits is ended by a zero (X.680 22.3).
        encoded = without_space(text_or_nothing(element))

        if len(encoded) % 2:
            encoded += "0"

        try:
            return binascii.unhexlify(encoded)
        except (binascii.Error, ValueError):
            raise DecodeError("Expected hex.")


class ObjectIdentifier(StringType):
    def __init__(self, name):
        super(ObjectIdentifier, self).__init__(name, "OBJECT IDENTIFIER")

    def encode(self, data):
        if object_identifier_arcs(data) is None:
            raise EncodeError(
                "Expected an OBJECT IDENTIFIER, but got '{}'.".format(data)
            )

        return super().encode(data)

    def decode(self, element):
        # White-space may be around a lexical item (X.680 12.1.4, X.693
        # 8.3.4), as around the numbers of an OBJECT IDENTIFIER (X.680
        # 32.3).
        text = text_or_nothing(element).strip(XML_SPACES)

        if object_identifier_arcs(text) is None:
            raise DecodeError("Expected an OBJECT IDENTIFIER.")

        return text


class Enumerated(Type):
    bare_items = True

    def __init__(self, name, values, numeric):
        super(Enumerated, self).__init__(name, "ENUMERATED")

        if numeric:
            self.data_to_value = enum_values_as_dict(values)
            self.value_to_data = {v: k for k, v in self.data_to_value.items()}
        else:
            self.value_to_data = {k: k for k in enum_values_as_dict(values).values()}
            self.data_to_value = self.value_to_data

        self.has_extension_marker = EXTENSION_MARKER in values

    def format_names(self):
        return format_or(sorted(list(self.value_to_data.values())))

    def format_values(self):
        return format_or(sorted(list(self.value_to_data)))

    def encode(self, data):
        try:
            value = self.data_to_value[data]
        except KeyError:
            raise EncodeError(
                "Expected enumeration value {}, but got '{}'.".format(
                    self.format_names(), data
                )
            )

        element = ElementTree.Element(self.name)
        element.append(ElementTree.Element(value))

        return element

    def decode(self, element):
        # One empty element, of the item (X.693 8.3.7), which is one of a
        # later version if the type has an extension marker and does not
        # have it (X.693 8.6.4).
        only_elements(element)

        if len(element) == 0:
            raise DecodeError("Expected an enumeration value.")

        if len(element) > 1:
            raise DecodeError("Expected one enumeration value, not more.")

        check_empty(element[0], "Expected an enumeration value.")
        value = element[0].tag

        if value in self.value_to_data:
            return self.value_to_data[value]
        elif self.has_extension_marker:
            return None
        else:
            raise DecodeError("Expected an enumeration value.")

    def encode_of(self, data):
        try:
            value = self.data_to_value[data]
        except KeyError:
            raise EncodeError(
                "Expected enumeration value {}, but got '{}'.".format(
                    self.format_names(), data
                )
            )

        return ElementTree.Element(value)

    def decode_of(self, element):
        check_empty(element, "Expected an enumeration value.")
        value = element.tag

        try:
            return self.value_to_data[value]
        except KeyError:
            if self.has_extension_marker:
                return None

            raise DecodeError("Expected an enumeration value.")


class Sequence(MembersType):
    def __init__(self, name, members, additions=None):
        super(Sequence, self).__init__(name, members, "SEQUENCE", additions)


class CharacterString(Sequence):
    """A CHARACTER STRING, as its associated type, which never has a
    data-value-descriptor (X.680 44.5, X.693 8.3.1).

    """

    def decode(self, element):
        if element.find("data-value-descriptor") is not None:
            raise DecodeError("A CHARACTER STRING has no data-value-descriptor.")

        return super().decode(element)


class SequenceOf(ArrayType):
    def __init__(self, name, element_type):
        super(SequenceOf, self).__init__(name, element_type, "SEQUENCE OF")


class Set(MembersType):
    def __init__(self, name, members, additions=None):
        super(Set, self).__init__(name, members, "SET", additions)


class SetOf(ArrayType):
    def __init__(self, name, element_type):
        super(SetOf, self).__init__(name, element_type, "SET OF")


class Choice(Type):
    bare_items = True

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

        element = ElementTree.Element(self.name)

        try:
            element.append(member.encode(data[1]))
        except ErrorWithLocation as e:
            # Add member location
            e.add_location(member)
            raise e

        return element

    def decode(self, element):
        # One element, of the alternative (X.680 29.11), which is one of a
        # later version if the type has an extension marker and does not
        # have it (X.693 8.6.3).
        only_elements(element)

        if len(element) == 0:
            raise DecodeError("Expected an alternative of the CHOICE.")

        if len(element) > 1:
            raise DecodeError("Expected one alternative of the CHOICE, not more.")

        member_element = element[0]
        name = member_element.tag

        if name in self.name_to_member:
            member = self.name_to_member[name]
        elif self.has_extension_marker:
            return (None, None)
        else:
            raise DecodeError("Expected a name of an alternative of the CHOICE.")
        try:
            return (name, member.decode(member_element))
        except ErrorWithLocation as e:
            # Add member location
            at_element(e, member_element)
            e.add_location(member)
            raise e

    def encode_of(self, data):
        try:
            member = self.name_to_member[data[0]]
        except KeyError:
            e = EncodeError(
                "Expected choice {}, but got '{}'.".format(self.format_names(), data[0])
            )
            # e.add_location(self.name)
            raise e
        try:
            return member.encode(data[1])
        except ErrorWithLocation as e:
            # Add member location
            e.add_location(member)
            raise e

    def decode_of(self, element, item_name=None):
        """The element of the alternative (X.680 26.5, Table 5), or, if
        lenient, an element named as the items are, `item_name` or its own
        name, with that of the alternative in it, as XER of an item of a
        recursive type was written before.

        """

        name = element.tag

        try:
            member = self.name_to_member[name]
        except KeyError:
            if self.lenient and name == (item_name or self.name):
                # At the level of the item, as its own element.
                return depth.unbumped(self, self.decode, element)

            if self.has_extension_marker:
                return (None, None)

            raise DecodeError("Expected a name of an alternative of the CHOICE.")
        try:
            return (name, member.decode(element))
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


class UTCTime(Type):
    def __init__(self, name):
        super(UTCTime, self).__init__(name, "UTCTime")

    def encode(self, data):
        element = ElementTree.Element(self.name)
        element.text = utc_time_from_datetime(data, with_seconds=True)

        return element

    def decode(self, element):
        return read_or(TIME, utc_time_to_datetime, text_in(element))


class GeneralizedTime(Type):
    def __init__(self, name):
        super(GeneralizedTime, self).__init__(name, "GeneralizedTime")

    def encode(self, data):
        element = ElementTree.Element(self.name)
        element.text = generalized_time_from_datetime(data, with_seconds=True)

        return element

    def decode(self, element):
        return read_or(TIME, generalized_time_to_datetime, text_in(element))


class Date(StringType):
    def encode(self, data):
        element = ElementTree.Element(self.name)
        element.text = str(data)

        return element

    def decode(self, element):
        text = time_text(element)

        return read_or(
            TIME, lambda: datetime.date(*time.strptime(text, "%Y-%m-%d")[:3])
        )


class TimeOfDay(StringType):
    def encode(self, data):
        check_local_time(data)

        element = ElementTree.Element(self.name)
        element.text = str(data)

        return element

    def decode(self, element):
        text = time_text(element)

        return read_or(
            TIME, lambda: datetime.time(*time.strptime(text, "%H:%M:%S")[3:6])
        )


class Duration(StringType):
    def encode(self, data):
        validate_duration(data)
        element = ElementTree.Element(self.name)
        element.text = canonical_duration(data)
        return element

    def decode(self, element):
        text = text_or_nothing(element).strip(XML_SPACES)
        read_or("Invalid DURATION.", validate_duration, text)
        return text


class DateTime(StringType):
    def encode(self, data):
        check_local_time(data)

        element = ElementTree.Element(self.name)
        element.text = str(data).replace(" ", "T")

        return element

    def decode(self, element):
        text = time_text(element)

        return read_or(
            TIME,
            lambda: datetime.datetime(*time.strptime(text, "%Y-%m-%dT%H:%M:%S")[:6]),
        )


class Any(Type):
    """An ANY or an open type, which is encoded as the value of the type it
    is (X.693 8.5), and so can not be without it.

    """

    def __init__(self, name):
        super(Any, self).__init__(name, "ANY")

    def encode(self, data):
        raise NotImplementedError(
            "XER needs the type of the value of an ANY or an open type."
        )

    def decode(self, element):
        raise NotImplementedError(
            "XER needs the type of the value of an ANY or an open type."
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

    def decode(self, element, values=None):
        if not self.choices:
            return super(AnyDefinedBy, self).decode(element)

        choice = self.choice(values)

        if choice is None:
            raise DecodeError(self.bad_choice(values))

        return choice.decode(element)


class Recursive(compiler.Recursive, Type):
    def __init__(self, name, type_name, module_name):
        super(Recursive, self).__init__(name, "RECURSIVE")
        self.type_name = type_name
        self.module_name = module_name
        self._inner: typing.Any = None

    def set_inner_type(self, inner):
        self._inner = inner

    def encode(self, data):
        encoded = self._inner.encode(data)
        encoded.tag = self.name

        return encoded

    def decode(self, element):
        return self._inner.decode(element)

    def encode_of(self, data):
        # An item is written as one of the type referred to is (X.680
        # 26.8), named as the items are if it has an element of its own.
        if self._inner.bare_items:
            return self._inner.encode_of(data)

        return self.encode(data)

    def decode_of(self, element):
        if isinstance(self._inner, Choice):
            return self._inner.decode_of(element, self.name)

        if self._inner.bare_items:
            return self._inner.decode_of(element)

        return super().decode_of(element)


class CompiledType(compiler.CompiledType):
    def encode(self, data, indent=None):
        try:
            element = self._type.encode(data)
        except ErrorWithLocation as e:
            # Add member location
            e.add_location(self._type)
            raise e
        except depth.TooDeep:
            return depth.again(self).encode(data, indent)

        if indent is not None:
            indent_xml(element, indent * " ")

        # A carriage return written as it is would be read as a line feed.
        encoded = ElementTree.tostring(element).replace(b"\r", b"&#13;")

        return CONTROL_TAG.sub(rb"<\1/>", encoded)

    def __init__(self, type_, lenient=False):
        super().__init__(type_)
        self._lenient = lenient

    @reports_decode_errors
    def decode(self, data):
        try:
            element = parse(data, self._lenient)

            try:
                return self.decode_document(element)
            except ErrorWithLocation:
                pass

            # Read again, with where each element is, to tell where the
            # error is.
            element = parse(data, self._lenient, True)

            try:
                return self.decode_document(element)
            except ErrorWithLocation as e:
                at_element(e, element)
                raise
        except ErrorWithLocation as e:
            # Add member location
            if isinstance(e, DecodeError):
                e.offset_in_message = False

            e.add_location(self._type)
            raise e

    def decode_document(self, element):
        # The document element is named after the type (X.693 8.3.1).
        if element.tag != self._type.name:
            raise DecodeError(
                "The document element is not named as the type is.", offset_of(element)
            )

        return self._type.decode(element)


def additions_of(descriptors):
    """Where the additions begin and end in the members of `descriptors`,
    with those of a group each, or None if there is no extension marker.

    """

    markers = []
    count = 0

    for descriptor in descriptors:
        if descriptor == EXTENSION_MARKER:
            markers.append(count)
        elif isinstance(descriptor, list):
            count += len(additions_flattened(descriptor))
        else:
            count += 1

    if not markers:
        return None

    return (markers[0], markers[1] if len(markers) > 1 else count)


def data_too_deep(element, *_args):
    return DecodeError(depth.DATA_TOO_DEEP, offset_of(element))


def value_too_deep(*_args):
    return EncodeError(depth.VALUE_TOO_DEEP)


class DepthPolicy(depth.Policy):
    """The levels of XER, as the runtime for Rust has them: an ANY DEFINED
    BY is the type of its choice, and an item of a SEQUENCE OF or a SET
    OF that is a CHOICE is a level that is not checked, of which only the
    alternative is, nor is one that is a BOOLEAN or an ENUMERATED.

    """

    def children(self, node):
        if isinstance(node, ArrayType):
            return [node.element_type]
        elif isinstance(node, (MembersType, Choice)):
            return node.members
        elif isinstance(node, AnyDefinedBy):
            return list(node.choices.values()) if node.choices else []
        elif isinstance(node, Recursive):
            return [node._inner]

        return []

    def extra(self, node):
        return 0 if isinstance(node, (Recursive, AnyDefinedBy)) else 1

    def unchecked(self, node):
        # An item that is a CHOICE is a level of its own.
        return 1 if isinstance(node, Choice) else 0

    def entries(self, node):
        # An item is called as one, and may not be called as the type.
        names = ["encode", "decode"]

        if isinstance(node, (Choice, Recursive)):
            names += ["encode_of", "decode_of"]

        return names

    def install(self, node, extra):
        if not extra:
            return

        node.encode = depth.level(node.encode, value_too_deep)
        node.decode = depth.level(node.decode, data_too_deep)

        if isinstance(node, Choice):
            node.encode_of = depth.bump(node.encode_of)  # type: ignore[method-assign]
            node.decode_of = depth.bump(node.decode_of)  # type: ignore[method-assign]


class Compiler(compiler.Compiler):
    def __init__(self, specification, numeric_enums=False, lenient=False):
        super().__init__(specification, numeric_enums)
        self._lenient = lenient

    def depth_policy(self):
        return DepthPolicy()

    def process_type(self, type_name, type_descriptor, module_name):
        compiled_type = self.compile_type(type_name, type_descriptor, module_name)

        return CompiledType(compiled_type, self._lenient)

    def compile_type(self, name, type_descriptor, module_name):
        module_name = self.get_module_name(type_descriptor, module_name)
        type_name = type_descriptor["type"]

        compiled: Type
        if type_name == "SEQUENCE":
            members, _ = self.compile_members(type_descriptor["members"], module_name)
            compiled = Sequence(name, members, additions_of(type_descriptor["members"]))
        elif type_name == "SEQUENCE OF":
            compiled = SequenceOf(name, self.compile_item(type_descriptor, module_name))
        elif type_name == "SET":
            members, _ = self.compile_members(type_descriptor["members"], module_name)
            compiled = Set(name, members, additions_of(type_descriptor["members"]))
        elif type_name == "SET OF":
            compiled = SetOf(name, self.compile_item(type_descriptor, module_name))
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
            compiled = BitString(name)
        elif type_name in ["ANY", "OpenType"]:
            # An open type needs the type of its value (X.697 41, X.693 8.5).
            compiled = Any(name)
        elif type_name == "ANY DEFINED BY":
            choices = {}

            # Named after the member, as the element of the value is.
            for key, value in type_descriptor["choices"].items():
                choices[key] = self.compile_type(name, value, module_name)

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

        compiled.lenient = self._lenient

        if isinstance(compiled, MembersType) and type_name in ("SEQUENCE", "SET"):
            compiled.units = addition_units(type_descriptor["members"])

        return compiled

    def compile_item(self, type_descriptor, module_name):
        """The type of the items of a SEQUENCE OF or a SET OF, named as
        their elements are: a NULL as its type, whatever its items are
        named, as its value is empty (X.680 26.4, 26.9, 26.10, Table 5), and
        that name before, which a lenient decoder still reads.

        """

        item = self.compile_type(
            element_name_of(type_descriptor), type_descriptor["element"], module_name
        )

        if isinstance(item, Null):
            item = self.copy(item)
            item.old_name = item.name
            item.name = element_name_of(type_descriptor, False).replace(" ", "_")

        return item


class XERCodec(Codec):
    @staticmethod
    def compile_dict(specification, numeric_enums: bool = False, lenient=False):
        return Compiler(specification, numeric_enums, lenient).process()

    @staticmethod
    def decode_full_length(data):
        return decode_full_length(data)


def decode_full_length(_data):
    raise DecodeError("Decode length is not supported for this codec.")
