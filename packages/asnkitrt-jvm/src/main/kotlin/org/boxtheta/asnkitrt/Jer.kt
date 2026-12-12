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
            is Kind.OctetString -> JsonText.writeString(out, hexUpper((value as? Value.Bytes ?: encodeError("Expected data of type bytes or bytearray.")).value))
            is Kind.ObjectIdentifier -> JsonText.writeString(out, (value as? Value.ObjectIdentifier ?: encodeError("Expected an OBJECT IDENTIFIER.")).toString())
            is Kind.Str -> JsonText.writeString(out, (value as? Value.Text ?: encodeError("Expected data of type str.")).value)
            is Kind.Enumerated -> {
                // The name, also of a value given as its number (X.697 22).
                val name =
                    when {
                        value is Value.Text && !types.numericEnums -> kind.items.firstOrNull { it.first == value.value }?.first
                        value is Value.Integer && types.numericEnums -> kind.items.firstOrNull { BigInteger.valueOf(it.second) == value.value }?.first
                        else -> null
                    } ?: encodeError("Expected an enumeration value.")

                JsonText.writeString(out, name)
            }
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
            is Kind.Utc -> JsonText.writeString(out, utcTimeToString(value as? Value.DateTime ?: encodeError("Expected data of type datetime.datetime."), false))
            is Kind.Generalized ->
                JsonText.writeString(out, generalizedTimeToString(value as? Value.DateTime ?: encodeError("Expected data of type datetime.datetime."), false))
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

                out.append('{')
                JsonText.writeString(out, value.name)
                out.append(':')
                inMember(value.name) { encode(member.type, value.value, out, depth + 1) }
                out.append('}')
            }
            // The value of the type it is (X.697 41), which only an ANY
            // DEFINED BY with choices tells, as a member.
            is Kind.Any, is Kind.AnyDefinedBy, is Kind.OpenType -> unsupported("JER needs the type of the value of an ANY or an open type.")
            is Kind.Ref -> encodeError("The type has no contents of its own.")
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
            JsonText.writeString(out, member.name)
            out.append(':')

            val type = memberType(member, value.members) ?: encodeError("Bad AnyDefinedBy choice.")

            inMember(member.name) { encode(type, found, out, depth + 1) }
        }

        out.append('}')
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
            is Kind.OctetString -> Value.Bytes(hexDecode(string(json)) ?: error("Expected hex."))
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
                val found = kind.items.firstOrNull { it.first == name }

                when {
                    found != null && types.numericEnums -> Value.Integer(found.second)
                    found != null -> Value.Text(found.first)
                    kind.additions != null -> Value.Null
                    else -> error("Expected an enumeration value.")
                }
            }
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
            is Kind.Choice -> {
                // An object of exactly one member (X.697 31.3.1).
                val members = members(json).members

                if (members.size > 1) error("Expected one alternative of the CHOICE, not more.")

                val given = members.firstOrNull() ?: error("Expected an alternative of the CHOICE.")
                val member = kind.members.named(given.name)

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

                decodeMembers(kind.mapMembers!!, json, depth)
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
            given.members.firstOrNull { members.named(it.name) == null }?.let {
                inMember(it.name) { decodeError("The type has no member of this name.", it.nameAt) }
            }
        }

        val map = LinkedHashMap<String, Value>()
        // An OPTIONAL or DEFAULT member that is not there may be given as null, if its type has no
        // value that is null (X.697 27.3.4).
        val present = { member: MemberInfo -> given.member(member.name).let { it != null && !nullIsAbsent(member, it.value) } }
        val missing = members.missing(present)

        for ((index, member) in members.all.withIndex()) {
            if (present(member)) {
                val inner = given.member(member.name)!!.value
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
            types.kind(member.type).let { it !is Kind.Null && it !is Kind.Any && it !is Kind.AnyDefinedBy && it !is Kind.OpenType }
}
