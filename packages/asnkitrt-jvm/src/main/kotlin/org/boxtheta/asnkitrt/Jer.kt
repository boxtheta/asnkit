// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

package org.boxtheta.asnkitrt

import java.math.BigInteger

// JSON Encoding Rules (JER), X.697.
//
// A SEQUENCE and a SET are objects, a CHOICE an object with one name, a
// SEQUENCE OF and a SET OF arrays, an OCTET STRING and a BIT STRING hex in
// upper case, an INTEGER a number and the strings strings. What is written
// is compact and with ASCII only, as `json.dumps` of the runtime for Python
// writes it.

private const val MAX_DEPTH = 128

private const val TOO_LARGE_FOR_REAL = "The number is too large for a REAL, a float of 64 bits here."

/**
 * The error of a value of an alternative of a CHOICE with UNWRAPPED that is written as a kind of JSON value the
 * alternative is not, as a REAL that is a number only is of minus zero, an infinity or NaN.
 */
private const val NOT_OF_ALTERNATIVE =
    "The value is written as a kind of JSON value its alternative of the UNWRAPPED CHOICE is not, as the constraints " +
        "of the alternative leave it out (X.697 19.2.2)."

/** The bit of the kind of JSON value of which [first] is the first character, of compact JSON. */
private fun jsonKind(first: Char?): Int =
    when (first) {
        'n' -> JerKinds.NULL
        't', 'f' -> JerKinds.BOOLEAN
        '"' -> JerKinds.STRING
        '[' -> JerKinds.ARRAY
        '{' -> JerKinds.OBJECT
        else -> JerKinds.NUMBER
    }

/**
 * Where the UTF-8 in `data` stops being UTF-8: the offset of the first byte of the first sequence
 * that is not a character, or that the data ends in, as `valid_up_to()` of Rust tells it. -1 if
 * all of it is UTF-8. A surrogate, a character after U+10FFFF and an encoding longer than it has to
 * be are no UTF-8.
 */
internal fun invalidUtf8(data: ByteArray): Int {
    var at = 0
    val end = data.size

    while (at < end) {
        val first = data[at].toInt()

        if (first >= 0) {
            at += 1
            continue
        }

        val byte = first and 0xff
        // The number of bytes after the first, and the bounds of the second, which rule out
        // encodings that are too long, surrogates and what is after U+10FFFF.
        val more: Int
        var low = 0x80
        var high = 0xbf

        when (byte) {
            in 0xc2..0xdf -> more = 1
            0xe0 -> {
                more = 2
                low = 0xa0
            }
            0xed -> {
                more = 2
                high = 0x9f
            }
            in 0xe1..0xef -> more = 2
            0xf0 -> {
                more = 3
                low = 0x90
            }
            in 0xf1..0xf3 -> more = 3
            0xf4 -> {
                more = 3
                high = 0x8f
            }
            else -> return at
        }

        // The data ends in it.
        if (at + more >= end) return at

        val second = data[at + 1].toInt() and 0xff

        if (second !in low..high) return at

        for (index in at + 2..at + more) {
            if (data[index].toInt() and 0xc0 != 0x80) return at
        }

        at += more + 1
    }

    return -1
}

/** That `data` is UTF-8, or the error of where it is not. */
internal fun checkUtf8(data: ByteArray) {
    val invalid = invalidUtf8(data)

    if (invalid >= 0) decodeError("Expected UTF-8.", invalid)
}

/** JSON, as JER needs it, of which each value has the offset [at] of its first byte. */
internal sealed class Json(
    val at: Int,
) {
    class Null(
        at: Int,
    ) : Json(at)

    class Bool(
        val value: Boolean,
        at: Int,
    ) : Json(at)

    class Integer(
        val value: BigInteger,
        at: Int,
    ) : Json(at)

    class Float(
        val value: Double,
        at: Int,
    ) : Json(at)

    /**
     * A number with a fraction or an exponent that a double does not hold: one too large for it if
     * `large`, else one that is not 0 and too close to 0, which a double would make infinite or 0.
     */
    class Unheld(
        val large: Boolean,
        at: Int,
    ) : Json(at)

    class Str(
        val value: String,
        at: Int,
    ) : Json(at)

    class Array(
        val items: List<Json>,
        at: Int,
    ) : Json(at)

    /** In the order they are given in, with a name given twice as often as it is given: [twice] tells. */
    class Object(
        val members: List<Member>,
        at: Int,
    ) : Json(at) {
        /** The members by their name, the first of a name given twice, for an object of many. */
        private val byName: HashMap<String, Member>? =
            if (members.size <= 8) {
                null
            } else {
                HashMap<String, Member>(members.size * 2).also { map -> members.forEach { map.putIfAbsent(it.name, it) } }
            }

        /** The member `name`, the first if it is given twice. */
        fun member(name: String): Member? {
            if (byName != null) return byName[name]

            for (member in members) {
                if (member.name == name) return member
            }

            return null
        }

        /** The first member, in the order they are given in, whose name one before it has, if there is one. */
        fun twice(): Member? {
            // Few members are compared with those before them, and many looked up in a set, so
            // that it takes no time with the square of their number.
            if (members.size <= 16) {
                for (index in 1 until members.size) {
                    val name = members[index].name

                    for (before in 0 until index) {
                        if (members[before].name == name) return members[index]
                    }
                }

                return null
            }

            val seen = HashSet<String>(members.size * 2)

            return members.firstOrNull { !seen.add(it.name) }
        }
    }

    /** A member of an object: its name, the offset [nameAt] of the quote the name begins with, and its value. */
    class Member(
        val name: String,
        val nameAt: Int,
        val value: Json,
    )
}

/**
 * JSON, read by a parser that is strict, of which an error is where the JSON is found not to be
 * JSON, at the end of the data if it ends too soon, as the runtime for Rust tells it.
 */
internal object JsonText {
    /** Reads the JSON in `data`, which is UTF-8, and nothing after it. */
    fun parse(data: ByteArray): Json {
        checkUtf8(data)

        val parser = JsonParser(data)
        val value = parser.value(0)

        parser.skipSpace()

        if (parser.at != data.size) decodeError("Data after the JSON value.", parser.at)

        return value
    }

    /** Writes `text` as a JSON string, with all but ASCII as `\u` escapes, as `json.dumps` of Python does. */
    fun writeString(
        out: StringBuilder,
        text: String,
    ) {
        out.append('"')

        for (c in text) {
            when (c) {
                '"' -> out.append("\\\"")
                '\\' -> out.append("\\\\")
                '\n' -> out.append("\\n")
                '\r' -> out.append("\\r")
                '\t' -> out.append("\\t")
                '\b' -> out.append("\\b")
                '\u000c' -> out.append("\\f")
                in ' '..'~' -> out.append(c)
                // Each UTF-16 code unit, as a character is in Java already.
                else -> out.append("\\u").append(Integer.toHexString(c.code).padStart(4, '0'))
            }
        }

        out.append('"')
    }

    /**
     * JSON written with no spaces, as JER writes it, with `indent` spaces for
     * each level, as `json.dumps` of Python does with `indent`: an item and a
     * member on a line of its own, `": "` after a name, and an empty `{}`
     * and `[]` as they are.
     */
    fun indent(
        compact: String,
        indent: Int,
    ): String {
        val out = StringBuilder(compact.length * 2)
        var level = 0
        var inString = false
        var escaped = false
        var index = 0

        fun newLine() {
            out.append('\n')
            repeat(level * indent) { out.append(' ') }
        }

        while (index < compact.length) {
            val c = compact[index++]

            if (inString) {
                out.append(c)

                when {
                    escaped -> escaped = false
                    c == '\\' -> escaped = true
                    c == '"' -> inString = false
                }

                continue
            }

            when (c) {
                '"' -> {
                    inString = true
                    out.append(c)
                }
                '{', '[' -> {
                    out.append(c)

                    if (index < compact.length && (compact[index] == '}' || compact[index] == ']')) {
                        out.append(compact[index++])
                    } else {
                        level += 1
                        newLine()
                    }
                }
                '}', ']' -> {
                    level -= 1
                    newLine()
                    out.append(c)
                }
                ',' -> {
                    out.append(c)
                    newLine()
                }
                ':' -> out.append(": ")
                else -> out.append(c)
            }
        }

        return out.toString()
    }
}

/** Reads JSON of bytes that are UTF-8. */
private class JsonParser(
    private val bytes: ByteArray,
) {
    var at = 0

    private fun error(
        what: String,
        offset: Int,
    ): Nothing = decodeError(what, offset)

    private fun byteAt(index: Int): Int = if (index < bytes.size) bytes[index].toInt() and 0xff else -1

    fun skipSpace() {
        while (at < bytes.size) {
            val byte = bytes[at].toInt()

            if (byte != ' '.code && byte != '\t'.code && byte != '\n'.code && byte != '\r'.code) return

            at += 1
        }
    }

    private fun startsWith(
        index: Int,
        word: String,
    ): Boolean {
        if (index + word.length > bytes.size) return false

        for (offset in word.indices) {
            if (bytes[index + offset].toInt() != word[offset].code) return false
        }

        return true
    }

    private fun literal(word: String): Boolean {
        if (!startsWith(at, word)) return false

        at += word.length

        return true
    }

    /** The value after the white-space at [at]. */
    fun value(depth: Int): Json {
        skipSpace()

        val start = at

        if (depth > MAX_DEPTH) error("The JSON is nested too deeply.", start)

        return when (byteAt(at)) {
            '{'.code -> obj(depth)
            '['.code -> array(depth)
            '"'.code -> Json.Str(string(), start)
            't'.code if literal("true") -> Json.Bool(true, start)
            'f'.code if literal("false") -> Json.Bool(false, start)
            'n'.code if literal("null") -> Json.Null(start)
            // Not `NaN`, `Infinity` or `-Infinity`, which are no JSON (ECMA-404 8), and which JER
            // writes as strings (X.697 23.2).
            '-'.code if startsWith(at + 1, "Infinity") -> error("Expected a JSON value.", at)
            '-'.code, in '0'.code..'9'.code -> number()
            else -> error("Expected a JSON value.", at)
        }
    }

    private fun digits(): Int {
        val begin = at

        while (at < bytes.size && bytes[at] in '0'.code.toByte()..'9'.code.toByte()) at += 1

        return at - begin
    }

    private fun number(): Json {
        val start = at

        if (byteAt(at) == '-'.code) at += 1

        when (byteAt(at)) {
            '0'.code -> at += 1
            in '1'.code..'9'.code -> digits()
            else -> error("Bad JSON number.", start)
        }

        var isFloat = false

        if (byteAt(at) == '.'.code) {
            at += 1
            isFloat = true

            if (digits() == 0) error("Bad JSON number.", start)
        }

        if (byteAt(at) == 'e'.code || byteAt(at) == 'E'.code) {
            at += 1
            isFloat = true

            if (byteAt(at) == '+'.code || byteAt(at) == '-'.code) at += 1

            if (digits() == 0) error("Bad JSON number.", start)
        }

        // Only ASCII digits and signs.
        val text = String(bytes, start, at - start, Charsets.ISO_8859_1)

        if (isFloat) {
            val value = text.toDouble()

            return when {
                value.isInfinite() -> Json.Unheld(true, start)
                // Of digits that are not all 0.
                value == 0.0 && text.takeWhile { it != 'e' && it != 'E' }.any { it in '1'..'9' } -> Json.Unheld(false, start)
                else -> Json.Float(value, start)
            }
        }

        val length = if (text.startsWith('-')) text.length - 1 else text.length

        return when {
            length > MAX_DIGITS -> error("A JSON integer with too many digits.", start)
            length <= 18 -> Json.Integer(BigInteger.valueOf(text.toLong()), start)
            else -> Json.Integer(BigInteger(text), start)
        }
    }

    private fun hexDigit(byte: Int): Int =
        when (byte) {
            in '0'.code..'9'.code -> byte - '0'.code
            in 'a'.code..'f'.code -> byte - 'a'.code + 10
            in 'A'.code..'F'.code -> byte - 'A'.code + 10
            else -> -1
        }

    private fun hex4(): Int {
        var value = 0

        for (index in at until at + 4) {
            val digit = hexDigit(byteAt(index))

            if (digit < 0) error("Bad \\u escape in a JSON string.", at)

            value = value * 16 + digit
        }

        at += 4

        return value
    }

    private fun string(): String {
        // At the quote.
        at += 1

        var out: StringBuilder? = null

        while (true) {
            // What is not an escape is UTF-8, which is checked already.
            var end = at

            while (end < bytes.size) {
                val byte = bytes[end].toInt()

                if (byte == '"'.code || byte == '\\'.code || byte in 0..0x1f) break

                end += 1
            }

            if (end == bytes.size) error("A JSON string is not ended.", bytes.size)

            val run = String(bytes, at, end - at, Charsets.UTF_8)

            at = end

            when (bytes[at].toInt()) {
                '"'.code -> {
                    at += 1

                    return out?.append(run)?.toString() ?: run
                }
                '\\'.code -> {
                    val text = (out ?: StringBuilder().also { out = it }).append(run)

                    at += 1

                    val escape = byteAt(at)

                    if (escape < 0) error("A JSON string is not ended.", at)

                    at += 1

                    when (escape) {
                        '"'.code -> text.append('"')
                        '\\'.code -> text.append('\\')
                        '/'.code -> text.append('/')
                        'b'.code -> text.append('\b')
                        'f'.code -> text.append('\u000c')
                        'n'.code -> text.append('\n')
                        'r'.code -> text.append('\r')
                        't'.code -> text.append('\t')
                        'u'.code -> {
                            // At the backslash of the escape.
                            val backslash = at - 2
                            val first = hex4()

                            when (first) {
                                // A pair.
                                in 0xd800 until 0xdc00 -> {
                                    if (!literal("\\u")) error("A lone surrogate in a JSON string.", backslash)

                                    val second = hex4()

                                    if (second !in 0xdc00 until 0xe000) error("A lone surrogate in a JSON string.", backslash)

                                    text.append(first.toChar()).append(second.toChar())
                                }
                                in 0xdc00 until 0xe000 -> error("A lone surrogate in a JSON string.", backslash)
                                else -> text.append(first.toChar())
                            }
                        }
                        else -> error("Bad escape in a JSON string.", at - 1)
                    }
                }
                else -> error("A control character in a JSON string.", at)
            }
        }
    }

    private fun array(depth: Int): Json {
        val start = at

        at += 1

        val items = ArrayList<Json>()

        skipSpace()

        if (byteAt(at) == ']'.code) {
            at += 1

            return Json.Array(items, start)
        }

        while (true) {
            items.add(value(depth + 1))
            skipSpace()

            when (byteAt(at)) {
                ','.code -> at += 1
                ']'.code -> {
                    at += 1

                    return Json.Array(items, start)
                }
                else -> error("Expected , or ] in a JSON array.", at)
            }
        }
    }

    private fun obj(depth: Int): Json {
        val start = at

        at += 1

        val members = ArrayList<Json.Member>()

        skipSpace()

        if (byteAt(at) == '}'.code) {
            at += 1

            return Json.Object(members, start)
        }

        while (true) {
            skipSpace()

            if (byteAt(at) != '"'.code) error("Expected a name in a JSON object.", at)

            val nameAt = at
            val name = string()

            skipSpace()

            if (byteAt(at) != ':'.code) error("Expected : in a JSON object.", at)

            at += 1
            members.add(Json.Member(name, nameAt, value(depth + 1)))
            skipSpace()

            when (byteAt(at)) {
                ','.code -> at += 1
                '}'.code -> {
                    at += 1

                    return Json.Object(members, start)
                }
                else -> error("Expected , or } in a JSON object.", at)
            }
        }
    }
}

internal class Jer(
    private val types: Types,
) {
    fun encode(
        id: Int,
        value: Value,
        indent: Int? = null,
    ): ByteArray {
        val out = StringBuilder()

        encode(id, value, out, 0)

        val text = if (indent == null) out.toString() else JsonText.indent(out.toString(), indent)

        return text.toByteArray(Charsets.US_ASCII)
    }

    /**
     * Decodes `data` as the type `id`.
     *
     * The offset of an error is in bytes: where the JSON is found not to be JSON, at the end of the
     * data if it ends too soon; the quote of the name of a member that is not one of the type or is
     * given twice; the object a member is not found in; and else the first byte of the value that
     * is wrong.
     */
    fun decode(
        id: Int,
        data: ByteArray,
    ): Value = decode(id, JsonText.parse(data), 0)

    /** The size of a BIT STRING that has one size only. */
    private fun fixedSize(id: Int): Int? {
        val size = types.constraints(id).size ?: return null
        val min = size.min ?: return null

        return if (min == size.max && min.bitLength() < 31) min.toInt() else null
    }

    private fun encode(
        id: Int,
        value: Value,
        out: StringBuilder,
        depth: Int,
    ) {
        if (depth > MAX_DEPTH) encodeError("The value is nested too deeply.")

        val jer = types.node(id).jer

        when (val kind = types.kind(id)) {
            is Kind.Boolean -> out.append((value as? Value.Boolean ?: encodeError("Expected data of type bool.")).value)
            is Kind.Integer ->
                when (value) {
                    is Value.Integer -> writeInteger(value.value, out)
                    is Value.Text -> writeInteger(kind.number(value.value) ?: encodeError("Expected an integer or a named number."), out)
                    else -> encodeError("Expected data of type int or str.")
                }
            is Kind.Real ->
                when (value) {
                    // The special values are strings (X.697 23.2).
                    is Value.Real ->
                        out.append(
                            when {
                                value.value.isNaN() -> "\"NaN\""
                                value.value == Double.POSITIVE_INFINITY -> "\"INF\""
                                value.value == Double.NEGATIVE_INFINITY -> "\"-INF\""
                                value.value == 0.0 && 1.0 / value.value < 0 -> "\"-0\""
                                else -> floatRepr(value.value)
                            },
                        )
                    // An integer is written as it is, if a double holds it, if only to the nearest
                    // one, as the decoder reads it.
                    is Value.Integer -> {
                        Ber.realOfInteger(value.value)
                        writeInteger(value.value, out)
                    }
                    else -> encodeError("Expected data of type float or int.")
                }
            is Kind.Null -> if (value == Value.Null) out.append("null") else encodeError("Expected None.")
            is Kind.BitString -> {
                if (value !is Value.Bits) encodeError("Expected data of type tuple(bytes, int).")

                if (value.length < 0 || value.bytes.size.toLong() * 8 < value.length) encodeError("Expected more bits of data.")

                // The bytes of the bits, with those past them 0 (X.697 24.2.1).
                var (bytes, bits) = cleanBits(value.bytes, value.length, false)
                val size = fixedSize(id)

                if (size != null) {
                    // With named bits, trailing 0 bits are added or removed to
                    // make the size (X.697 24.2.2).
                    if (kind.named.isNotEmpty()) {
                        val (trimmed, length) = cleanBits(bytes, bits, true)

                        if (length <= size) {
                            bytes = trimmed.copyOf((size + 7) / 8)
                            bits = size
                        }
                    }

                    if (bits != size) encodeError("The BIT STRING is not of its size.")

                    JsonText.writeString(out, hexUpper(bytes))
                } else {
                    out.append("{\"value\":")
                    JsonText.writeString(out, hexUpper(bytes))
                    out.append(",\"length\":").append(bits).append('}')
                }
            }
            is Kind.OctetString -> {
                val bytes = (value as? Value.Bytes ?: encodeError("Expected data of type bytes or bytearray.")).value

                // In base64, with BASE64 (X.697 25.2).
                JsonText.writeString(out, if (jer != null && jer.base64) base64Encode(bytes) else hexUpper(bytes))
            }
            is Kind.ObjectIdentifier -> JsonText.writeString(out, (value as? Value.ObjectIdentifier ?: encodeError("Expected an OBJECT IDENTIFIER.")).toString())
            is Kind.Str -> JsonText.writeString(out, (value as? Value.Text ?: encodeError("Expected data of type str.")).value)
            is Kind.Enumerated -> {
                // The name, also of a value given as its number, or the text TEXT gives it (X.697 22).
                val index =
                    when {
                        value is Value.Text && !types.numericEnums -> kind.items.indexOfFirst { it.first == value.value }
                        value is Value.Integer && types.numericEnums -> kind.items.indexOfFirst { BigInteger.valueOf(it.second) == value.value }
                        else -> -1
                    }

                if (index < 0) encodeError("Expected an enumeration value.")

                JsonText.writeString(out, itemText(kind, jer, index))
            }
            // An object, with OBJECT (X.697 30.3).
            is Kind.SetOf if jer != null && jer.obj -> encodeObject(kind.element, value, out, depth)
            is Kind.SequenceOf, is Kind.SetOf -> {
                if (value !is Value.List) encodeError("Expected data of type list.")

                val element = (kind as? Kind.SequenceOf)?.element ?: (kind as Kind.SetOf).element

                out.append('[')

                value.items.forEachIndexed { index, item ->
                    if (index > 0) out.append(',')

                    inElement(index) { encode(element, item, out, depth + 1) }
                }

                out.append(']')
            }
            is Kind.Utc -> JsonText.writeString(out, utcTimeToString(value as? Value.DateTime ?: encodeError("Expected data of type datetime.datetime."), false, seconds = true))
            is Kind.Generalized ->
                JsonText.writeString(out, generalizedTimeToString(value as? Value.DateTime ?: encodeError("Expected data of type datetime.datetime."), false, seconds = true))
            is Kind.Date -> JsonText.writeString(out, Iso.dateToString((value as? Value.Date ?: encodeError("Expected data of type datetime.date.")).date))
            is Kind.TimeOfDay -> {
                val time = value as? Value.Time ?: encodeError("Expected data of type datetime.time.")

                JsonText.writeString(out, Iso.timeToString(time.time, time.offsetMinutes))
            }
            is Kind.DateTime -> JsonText.writeString(out, Iso.dateTimeToString(value as? Value.DateTime ?: encodeError("Expected data of type datetime.datetime.")))
            is Kind.Duration -> {
                val text = (value as? Value.Text ?: encodeError("Expected data of type str.")).value

                validateDuration(text)
                JsonText.writeString(out, text)
            }
            is Kind.Choice -> {
                if (value !is Value.Choice) encodeError("Expected data of type tuple(str, object).")

                val member = kind.members.named(value.name) ?: encodeError("Expected a name of an alternative of the CHOICE.")

                // The alternative alone, with UNWRAPPED (X.697 31.2), as a kind of JSON value it is written as, which
                // a decoder takes as it.
                val kinds = jer?.unwrapped
                if (kinds != null) {
                    inMember(value.name) {
                        val start = out.length

                        encode(member.type, value.value, out, depth + 1)

                        val index = kind.members.defined.indexOfFirst { it === member }
                        val of = kinds.getOrNull(index)

                        if (of != null && (of and jsonKind(out.getOrNull(start))) == 0) encodeError(NOT_OF_ALTERNATIVE)
                    }

                    return
                }

                out.append('{')
                JsonText.writeString(out, member.jerName)
                out.append(':')
                inMember(value.name) { encode(member.type, value.value, out, depth + 1) }
                out.append('}')
            }
            // The value of the type it is (X.697 41), which only an ANY
            // DEFINED BY with choices tells, as a member.
            is Kind.Any, is Kind.AnyDefinedBy, is Kind.OpenType -> unsupported("JER needs the type of the value of an ANY or an open type.")
            is Kind.Ref -> encodeError("The type has no contents of its own.")
            // An array, with ARRAY (X.697 27.2).
            is Kind.Sequence if jer != null && jer.array -> encodeArray(kind.members, value, out, depth)
            is Kind.Sequence, is Kind.Set, is Kind.External, is Kind.CharacterString -> encodeMembers(kind.mapMembers!!, value, out, depth)
        }
    }

    private fun writeInteger(
        value: BigInteger,
        out: StringBuilder,
    ) {
        val text = value.toString()

        if (text.length > MAX_DIGITS + 1) encodeError("The integer has too many digits.")

        out.append(text)
    }

    private fun encodeMembers(
        members: Members,
        value: Value,
        out: StringBuilder,
        depth: Int,
    ) {
        if (value !is Value.Map) encodeError("Expected data of type dict.")

        var first = true
        val missing = members.missing { value.members.containsKey(it.name) }

        out.append('{')

        // In the order they are defined in, as XER writes them, the additions before the root
        // members after them.
        for (member in members.defined) {
            val found = value.members[member.name]

            if (found == null) {
                if (missing[members.all.indexOfFirst { it === member }] != Missing.ERROR) continue

                encodeError("A member is not found in the SEQUENCE or SET.")
            }

            if (!first) out.append(',')

            first = false
            JsonText.writeString(out, member.jerName)
            out.append(':')

            val type = memberType(member, value.members) ?: encodeError("Bad AnyDefinedBy choice.")

            inMember(member.name) { encode(type, found, out, depth + 1) }
        }

        out.append('}')
    }

    /**
     * A SEQUENCE with ARRAY: an array of the root members in the order they are defined in, and then of the
     * additions, of which one that is not there is null, but those after the last one that is (X.697 27.2).
     */
    private fun encodeArray(
        members: Members,
        value: Value,
        out: StringBuilder,
        depth: Int,
    ) {
        if (value !is Value.Map) encodeError("Expected data of type dict.")

        val missing = members.missing { value.members.containsKey(it.name) }
        var nulls = 0
        var first = true

        out.append('[')

        for ((index, member) in members.all.withIndex()) {
            val found = value.members[member.name]

            if (found == null) {
                if (missing[index] == Missing.ERROR) encodeError("A member is not found in the SEQUENCE or SET.")

                nulls += 1
                continue
            }

            repeat(nulls) {
                if (!first) out.append(',')

                first = false
                out.append("null")
            }

            nulls = 0

            if (!first) out.append(',')

            first = false
            inMember(member.name) { encode(member.type, found, out, depth + 1) }
        }

        out.append(']')
    }

    /**
     * A SET OF with OBJECT: an object with a member for each item, named by the first member of the item, of which
     * the value is the second (X.697 30.3). Two items of the same name are an error, as the decoder rejects such an
     * object.
     */
    private fun encodeObject(
        element: Int,
        value: Value,
        out: StringBuilder,
        depth: Int,
    ) {
        if (value !is Value.List) encodeError("Expected data of type list.")

        val (key, member) = pair(element)
        val names = HashSet<String>()

        out.append('{')

        value.items.forEachIndexed { index, item ->
            inElement(index) {
                if (item !is Value.Map) encodeError("Expected data of type dict.")

                fun find(info: MemberInfo): Value = item.members[info.name] ?: encodeError("A member is not found in the SEQUENCE or SET.")

                val name = StringBuilder()
                val keyValue = find(key)

                inMember(key.name) { encode(key.type, keyValue, name, depth + 2) }

                val text = name.toString()

                if (!names.add(text)) encodeError("The name is given by more than one item of the SET OF.")

                if (index > 0) out.append(',')

                out.append(text).append(':')

                val memberValue = find(member)

                inMember(member.name) { encode(member.type, memberValue, out, depth + 2) }
            }
        }

        out.append('}')
    }

    /** The members of the items of a SET OF with OBJECT, the name and the value, which the compiler checks it has (X.697 17.2). */
    private fun pair(element: Int): Pair<MemberInfo, MemberInfo> {
        val root = (types.kind(element) as? Kind.Sequence)?.members?.root

        if (root == null || root.size != 2) badNodes("The items of an OBJECT are not pairs.")

        return root[0] to root[1]
    }

    /**
     * The type of a member, which for an ANY DEFINED BY with choices is that
     * of the choice of the value of the member it names, if there is one.
     */
    private fun memberType(
        member: MemberInfo,
        siblings: Map<String, Value>,
    ): Int? =
        when (val chosen = types.definedBy(member.type, siblings)) {
            null -> member.type
            Types.NO_CHOICE -> null
            else -> chosen
        }

    /** An error of `json`, at its first byte. */
    private fun error(
        what: String,
        json: Json,
    ): Nothing = decodeError(what, json.at)

    private inline fun <T> time(
        json: Json,
        block: () -> T,
    ): T =
        try {
            block()
        } catch (_: ValueException) {
            error("Expected a date or a time.", json)
        }

    private fun string(json: Json): String = (json as? Json.Str)?.value ?: error("Expected a JSON string.", json)

    /**
     * The object `json`, which has each name once (X.697 27.3.1, 31.3.1, 24.3). A name given again
     * is an error where it is given again.
     */
    private fun members(json: Json): Json.Object {
        if (json !is Json.Object) error("Expected a JSON object.", json)

        json.twice()?.let { inMember(it.name) { decodeError("The name is given more than once in the object.", it.nameAt) } }

        return json
    }

    private fun decode(
        id: Int,
        json: Json,
        depth: Int,
    ): Value {
        fun error(what: String): Nothing = decodeError(what, json.at)

        if (depth > MAX_DEPTH) error("The data is nested too deeply.")

        val jer = types.node(id).jer

        return when (val kind = types.kind(id)) {
            is Kind.Boolean -> Value.Boolean((json as? Json.Bool ?: error("Expected a JSON boolean.")).value)
            is Kind.Integer -> Value.Integer((json as? Json.Integer ?: error("Expected a JSON integer.")).value)
            is Kind.Real ->
                when (json) {
                    // A number is the value it denotes (X.697 23.3), and the digits of -0 or -0.0
                    // that of 0: minus zero is only the string "-0" (X.697 23.1.1, 23.2).
                    is Json.Float -> Value.Real(if (json.value == 0.0) 0.0 else json.value)
                    is Json.Integer ->
                        Value.Real(
                            try {
                                Ber.realOfInteger(json.value)
                            } catch (_: EncodeException) {
                                error(TOO_LARGE_FOR_REAL)
                            },
                        )
                    // A REAL is a double here, which never becomes another value.
                    is Json.Unheld ->
                        if (json.large) {
                            error(TOO_LARGE_FOR_REAL)
                        } else {
                            error("The number is not 0 and too close to 0 for a REAL, a float of 64 bits here.")
                        }
                    is Json.Str ->
                        Value.Real(
                            when (json.value) {
                                "INF" -> Double.POSITIVE_INFINITY
                                "-INF" -> Double.NEGATIVE_INFINITY
                                "NaN" -> Double.NaN
                                "-0" -> -0.0
                                else -> error("Expected a JSON number or INF, -INF, NaN or -0.")
                            },
                        )
                    else -> error("Expected a JSON number.")
                }
            is Kind.Null -> if (json is Json.Null) Value.Null else error("Expected JSON null.")
            is Kind.BitString -> {
                val size = fixedSize(id)
                val (hex, bits) =
                    when {
                        size != null && json is Json.Str -> json.value to size
                        size == null && json is Json.Object -> {
                            val members = members(json)

                            // These two members only (X.697 24.3).
                            members.members.firstOrNull { it.name != "value" && it.name != "length" }?.let {
                                inMember(it.name) { decodeError("A BIT STRING has no member of this name.", it.nameAt) }
                            }

                            val hex = members.member("value")?.value as? Json.Str
                            val length = members.member("length")?.value as? Json.Integer

                            if (hex == null || length == null) error("Expected a value and a length of a BIT STRING.")

                            if (length.value.signum() < 0 || length.value.bitLength() > 31) error("Bad length of a BIT STRING.")

                            hex.value to length.value.toInt()
                        }
                        else -> error("Expected a BIT STRING.")
                    }
                val bytes = hexDecode(hex) ?: error("Expected hex.")

                if (bytes.size.toLong() * 8 < bits || bytes.size > (bits + 7L) / 8) error("The length of a BIT STRING is not that of its value.")

                Value.Bits(bytes, bits)
            }
            is Kind.OctetString ->
                if (jer != null && jer.base64) {
                    Value.Bytes(base64Decode(string(json)) ?: error("Expected base64."))
                } else {
                    Value.Bytes(hexDecode(string(json)) ?: error("Expected hex."))
                }
            is Kind.ObjectIdentifier ->
                try {
                    Value.ObjectIdentifier.parse(string(json))
                } catch (_: EncodeException) {
                    error("Expected an OBJECT IDENTIFIER.")
                }
            is Kind.Str -> Value.Text(string(json))
            is Kind.Enumerated -> {
                // A string, also of an item of a later version (X.697 22).
                val name = string(json)
                val found =
                    if (jer?.text == null) {
                        kind.items.firstOrNull { it.first == name }
                    } else {
                        kind.items.indices.firstOrNull { itemText(kind, jer, it) == name }?.let { kind.items[it] }
                    }

                when {
                    found != null && types.numericEnums -> Value.Integer(found.second)
                    found != null -> Value.Text(found.first)
                    kind.additions != null -> Value.Null
                    else -> error("Expected an enumeration value.")
                }
            }
            is Kind.SetOf if jer != null && jer.obj -> decodeObject(kind.element, json, depth)
            is Kind.SequenceOf, is Kind.SetOf -> {
                val element = (kind as? Kind.SequenceOf)?.element ?: (kind as Kind.SetOf).element
                val items = (json as? Json.Array ?: error("Expected a JSON array.")).items

                Value.List(items.mapIndexed { index, item -> inElement(index) { decode(element, item, depth + 1) } })
            }
            is Kind.Utc -> time(json) { utcTimeFromString(string(json), false) }
            is Kind.Generalized -> time(json) { generalizedTimeFromString(string(json), false) }
            is Kind.Date -> Value.Date(time(json) { Iso.dateFromString(string(json)) })
            is Kind.TimeOfDay -> Value.Time(time(json) { Iso.timeFromString(string(json)) })
            is Kind.DateTime -> Value.DateTime(time(json) { Iso.dateTimeFromString(string(json)) })
            is Kind.Duration -> {
                val text = string(json)

                try {
                    validateDuration(text)
                } catch (_: EncodeException) {
                    error("Invalid DURATION.")
                }

                Value.Text(text)
            }
            is Kind.Choice if jer?.unwrapped != null -> decodeUnwrapped(kind.members, jer.unwrapped, json, depth)
            is Kind.Choice -> {
                // An object of exactly one member (X.697 31.3.1).
                val members = members(json).members

                if (members.size > 1) error("Expected one alternative of the CHOICE, not more.")

                val given = members.firstOrNull() ?: error("Expected an alternative of the CHOICE.")
                val member = kind.members.jerNamed(given.name)

                when {
                    member != null -> Value.Choice(member.name, inMember(given.name) { decode(member.type, given.value, depth + 1) })
                    // An alternative of a later version (X.680 6, 7.2).
                    kind.members.additions != null -> Value.Choice("", Value.Null)
                    else -> error("Expected a name of an alternative of the CHOICE.")
                }
            }
            is Kind.Any, is Kind.AnyDefinedBy, is Kind.OpenType -> unsupported("JER needs the type of the value of an ANY or an open type.")
            is Kind.Ref -> error("The type has no contents of its own.")
            is Kind.Sequence, is Kind.Set, is Kind.External, is Kind.CharacterString -> {
                // A CHARACTER STRING never has a data-value-descriptor (X.680 44.5, X.697 39).
                if (kind is Kind.CharacterString && json is Json.Object && json.member("data-value-descriptor") != null) {
                    error("A CHARACTER STRING has no data-value-descriptor.")
                }

                if (kind is Kind.Sequence && jer != null && jer.array) {
                    decodeArray(kind.members, json, depth)
                } else {
                    decodeMembers(kind.mapMembers!!, json, depth)
                }
            }
        }
    }

    private fun decodeMembers(
        members: Members,
        json: Json,
        depth: Int,
    ): Value {
        // A member for each component that is there (X.697 27.3.1, 29). One of no member of a type
        // with an extension marker is an addition of a later version, which is left out (X.680 6,
        // 7.1). Of one without, it is left out only when the decoder is told to be lenient, as BER
        // leaves out what is after the members.
        val given = members(json)

        if (members.additions == null && !types.lenient) {
            given.members.firstOrNull { members.jerNamed(it.name) == null }?.let {
                inMember(it.name) { decodeError("The type has no member of this name.", it.nameAt) }
            }
        }

        val map = LinkedHashMap<String, Value>()
        // An OPTIONAL or DEFAULT member that is not there may be given as null, if its type has no
        // value that is null (X.697 27.3.4).
        val present = { member: MemberInfo -> given.member(member.jerName).let { it != null && !nullIsAbsent(member, it.value) } }
        val missing = members.missing(present)

        for ((index, member) in members.all.withIndex()) {
            if (present(member)) {
                val inner = given.member(member.jerName)!!.value
                val type = memberType(member, map) ?: error("Bad AnyDefinedBy choice.", inner)

                map[member.name] = inMember(member.name) { decode(type, inner, depth + 1) }
            } else {
                when (missing[index]) {
                    Missing.ABSENT -> {}
                    Missing.DEFAULT -> map[member.name] = member.default!!
                    // Where the object is that it is not found in.
                    Missing.ERROR -> inMember(member.name) { error("A member is not found in the object.", json) }
                }
            }
        }

        return Value.Map(map)
    }

    /** Whether `json` of `member` is null that stands for the member not being there (X.697 27.3.4). */
    private fun nullIsAbsent(
        member: MemberInfo,
        json: Json,
    ): Boolean =
        json is Json.Null &&
            (member.optional || member.hasDefault) &&
            !types.jerNullIsValue(member.type)

    /**
     * A SEQUENCE with ARRAY, from an array of the root members and then of the additions (X.697 27.2). A member that
     * may be absent is so if it is null, as its type has no value that is (14.2), or if the array ends before it.
     * One that is not there in a type with an extension marker is of a later version, and left out (X.680 6, 7.1), as
     * it is if the decoder is told to be lenient.
     */
    private fun decodeArray(
        members: Members,
        json: Json,
        depth: Int,
    ): Value {
        val items = (json as? Json.Array ?: error("Expected a JSON array.", json)).items
        val all = members.all
        val count = all.size

        if (count < items.size && members.additions == null && !types.lenient) {
            error("The type has no member at this place in the array.", items[count])
        }

        // A root member that must be there is its value, also null.
        val present =
            arrayOfNulls<Json>(count).also { present ->
                for ((index, member) in all.withIndex()) {
                    val item = items.getOrNull(index)
                    val mandatory = index < members.root.size && !member.optional && !member.hasDefault

                    present[index] = if (item is Json.Null && !mandatory && !types.jerNullIsValue(member.type)) null else item
                }
            }
        val missing = members.missing { member -> present[all.indexOfFirst { it === member }] != null }
        val map = LinkedHashMap<String, Value>()

        for ((index, member) in all.withIndex()) {
            val item = present[index]

            if (item != null) {
                map[member.name] = inMember(member.name) { decode(member.type, item, depth + 1) }
            } else {
                when (missing[index]) {
                    Missing.ABSENT -> {}
                    Missing.DEFAULT -> map[member.name] = member.default!!
                    Missing.ERROR -> inMember(member.name) { error("A member is not found in the array.", json) }
                }
            }
        }

        return Value.Map(map)
    }

    /**
     * A SET OF with OBJECT, from an object of which each member is an item, its name the first member of the item
     * and its value the second (X.697 30.3).
     */
    private fun decodeObject(
        element: Int,
        json: Json,
        depth: Int,
    ): Value {
        val given = members(json).members
        val (key, member) = pair(element)

        return Value.List(
            given.mapIndexed { index, pair ->
                inElement(index) {
                    val keyValue = inMember(key.name) { decode(key.type, Json.Str(pair.name, pair.nameAt), depth + 2) }
                    val value = inMember(member.name) { decode(member.type, pair.value, depth + 2) }

                    Value.Map(linkedMapOf(key.name to keyValue, member.name to value))
                }
            },
        )
    }

    /**
     * A CHOICE with UNWRAPPED, from the value of one of its alternatives: the one written as the kind of JSON value it
     * is, which is one only, but of an object, which may be several SEQUENCEs and SETs, each of which has a member the
     * others do not (X.697 19.2.2, 19.2.3, 31.2): the one of which the object has all the members that must be there,
     * and no other. A decoder told to be lenient takes one with other members too, as it would, if it is the only
     * one. One that is none of them, of a type with an extension marker, is an alternative of a later version, which
     * decodes to nothing.
     */
    private fun decodeUnwrapped(
        members: Members,
        kinds: IntArray,
        json: Json,
        depth: Int,
    ): Value {
        val kind =
            when (json) {
                is Json.Null -> JerKinds.NULL
                is Json.Bool -> JerKinds.BOOLEAN
                is Json.Str -> JerKinds.STRING
                is Json.Array -> JerKinds.ARRAY
                is Json.Object -> JerKinds.OBJECT
                else -> JerKinds.NUMBER
            }
        val candidates = members.defined.filterIndexed { index, _ -> (kinds.getOrElse(index) { 0 } and kind) != 0 }
        val chosen =
            when (candidates.size) {
                0 -> null
                1 -> candidates[0]
                else -> {
                    val given = members(json).members

                    fun fits(
                        member: MemberInfo,
                        strict: Boolean,
                    ): Boolean {
                        val inner = types.kind(member.type).let { (it as? Kind.Sequence)?.members ?: (it as? Kind.Set)?.members } ?: return false

                        return inner.all.all { component -> component.optional || component.hasDefault || given.any { it.name == component.jerName } } &&
                            (!strict || given.all { name -> inner.all.any { it.jerName == name.name } })
                    }

                    fun one(strict: Boolean): MemberInfo? = candidates.filter { fits(it, strict) }.singleOrNull()

                    one(true) ?: if (types.lenient) one(false) else null
                }
            }

        return when {
            chosen != null -> Value.Choice(chosen.name, inMember(chosen.name) { decode(chosen.type, json, depth + 1) })
            // An alternative of a later version (X.680 6, 7.2).
            members.additions != null -> Value.Choice("", Value.Null)
            kind == JerKinds.OBJECT && candidates.isNotEmpty() -> error("Expected the members of an alternative of the CHOICE.", json)
            else -> error("Expected a JSON value that an alternative of the CHOICE is written as.", json)
        }
    }
}

/** What the item of an enumeration at `index`, of those defined, is written as: its name, or the text TEXT gives it (X.697 22.2). */
private fun itemText(
    kind: Kind.Enumerated,
    jer: JerInstructions?,
    index: Int,
): String = jer?.text?.getOrNull(index) ?: kind.items[index].first

private const val BASE64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"

/** Bytes in base64, with the alphabet of RFC 4648 4, and `=` to make the length a multiple of 4, in one line however long (X.697 25.2, RFC 2045 6.8). */
internal fun base64Encode(bytes: ByteArray): String {
    val out = StringBuilder((bytes.size + 2) / 3 * 4)

    for (start in bytes.indices step 3) {
        val length = minOf(3, bytes.size - start)
        var word = 0

        for (offset in 0 until 3) {
            word = (word shl 8) or (if (offset < length) bytes[start + offset].toInt() and 0xff else 0)
        }

        for (index in 0 until 4) {
            out.append(if (index <= length) BASE64[(word shr (18 - 6 * index)) and 63] else '=')
        }
    }

    return out.toString()
}

/** The bytes of base64 as [base64Encode] writes it, and nothing else: no other character, as a line break, and the bits past the bytes 0. */
internal fun base64Decode(text: String): ByteArray? {
    if (text.length % 4 != 0) return null

    val chunks = text.length / 4
    val out = java.io.ByteArrayOutputStream(chunks * 3)

    for (chunk in 0 until chunks) {
        val start = chunk * 4
        var padding = 0

        while (padding < 4 && text[start + 3 - padding] == '=') padding += 1

        if (padding > 2 || (padding > 0 && chunk != chunks - 1)) return null

        var word = 0

        for (index in start until start + 4 - padding) {
            val value = BASE64.indexOf(text[index])

            if (value < 0) return null

            word = (word shl 6) or value
        }

        word = word shl (6 * padding)

        val bytes = intArrayOf((word shr 16) and 0xff, (word shr 8) and 0xff, word and 0xff)
        val count = 3 - padding

        // The bits past the bytes are 0.
        for (index in count until 3) {
            if (bytes[index] != 0) return null
        }

        for (index in 0 until count) out.write(bytes[index])
    }

    return out.toByteArray()
}
