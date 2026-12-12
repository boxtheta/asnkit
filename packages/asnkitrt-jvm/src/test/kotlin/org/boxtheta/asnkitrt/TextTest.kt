// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

package org.boxtheta.asnkitrt

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertThrows
import java.math.BigInteger

/** The numbers, hex and JSON of the text codecs. */
class TextTest {
    @Test
    fun floatsAsPythonWritesThem() {
        for ((value, text) in listOf(
            1.0 to "1.0",
            0.1 to "0.1",
            -2.5 to "-2.5",
            0.0001 to "0.0001",
            0.00001 to "1e-05",
            1e16 to "1e+16",
            1.5e16 to "1.5e+16",
            123456789012345.6 to "123456789012345.6",
            9999999999999998.0 to "9999999999999998.0",
            1e22 to "1e+22",
            1.7976931348623157e308 to "1.7976931348623157e+308",
            5e-324 to "5e-324",
            2.2250738585072014e-308 to "2.2250738585072014e-308",
            0.3 to "0.3",
            2.0 / 3.0 to "0.6666666666666666",
            // A power of two, of which the float below is nearer.
            Math.pow(2.0, -1022.0) to "2.2250738585072014e-308",
            Math.pow(2.0, 60.0) to "1.152921504606847e+18",
            -0.0 to "-0.0",
            Double.NaN to "nan",
            Double.NEGATIVE_INFINITY to "-inf",
        )) {
            assertEquals(text, floatRepr(value), "$value")
        }
    }

    @Test
    fun hex() {
        assertEquals("00FF7F", hexUpper(hex("00ff7f")))
        assertEquals("00ff7f", hexDecode("00Ff7F")?.toHex())

        for (bad in listOf("0", "0g", "\u0661\u0662")) assertEquals(null, hexDecode(bad), bad)
    }

    /** JSON as text, with where each value is, to compare. */
    private fun show(json: Json): String =
        "@${json.at}" +
            when (json) {
                is Json.Null -> "null"
                is Json.Bool -> "${json.value}"
                is Json.Integer -> "${json.value}"
                is Json.Float -> "${json.value}f"
                is Json.Unheld -> if (json.large) "large" else "small"
                is Json.Str -> "'${json.value}'"
                is Json.Array -> json.items.joinToString(",", "[", "]") { show(it) }
                is Json.Object -> json.members.joinToString(",", "{", "}") { "${it.name}@${it.nameAt}:${show(it.value)}" }
            }

    @Test
    fun readsJson() {
        fun parse(text: String) = JsonText.parse(text.toByteArray())

        assertEquals("@1null", show(parse(" null ")))
        assertEquals("@0true", show(parse("true")))
        assertEquals("@0" + BigInteger.ZERO, show(parse("-0")))
        assertEquals("@015.0f", show(parse("1.5e1")))
        assertEquals("@0'a\u00e9\ud83d\ude00\n'", show(parse("\"a\\u00e9\\ud83d\\ude00\\n\"")))

        val obj = parse("{\"a\":[1, {\"b\":null}],\"a\" : 2,\"c\":\"\"}")

        assertEquals("@0{a@1:@5[@61,@9{b@10:@14null}],a@21:@272,c@29:@33''}", show(obj))
        assertEquals(21, (obj as Json.Object).twice()?.nameAt)
        assertEquals(1, obj.member("a")?.nameAt)
        assertEquals(null, Json.Object(obj.members.drop(1), 0).twice())
        assertEquals("@0large", show(parse("1e400")))
        assertEquals("@0large", show(parse("-1e400")))
        assertEquals("@0small", show(parse("1e-400")))
        assertEquals("@0-0.0f", show(parse("-0.0e-400")))
        assertEquals("@00.0f", show(parse("0e400")))
        assertEquals("@04.9E-324f", show(parse("5e-324")))
        assertEquals("@0123456789012345678901234567890", show(parse("123456789012345678901234567890")))
        assertEquals("@0-999999999999999999", show(parse("-999999999999999999")))

        // The first name given twice, in the order of the members, of few members and of many.
        for (count in listOf(3, 40)) {
            val text = (0 until count).joinToString("", "{") { "\"m$it\":0," } + "\"m2\":0,\"m1\":0}"
            val many = parse(text) as Json.Object

            assertEquals("m2" to text.lastIndexOf("\"m2\""), many.twice()?.let { it.name to it.nameAt })
            assertEquals(null, Json.Object(many.members.take(count), 0).twice())
            assertEquals(1, many.member("m0")?.nameAt)
        }

        for (bad in listOf(
            "", "{", "[1,]", "{\"a\":1,}", "01", "1.", ".5", "+1", "\"\\x\"", "\"a", "nul", "[] []",
            "\"\u0001\"", "\"\\ud800\"", "{1:2}", "'a'", "1 2", "NaN", "Infinity", "-Infinity", "[".repeat(130) + "]".repeat(130),
        )) {
            assertThrows<DecodeException>(bad) { parse(bad) }
        }

        assertEquals(1, assertThrows<DecodeException> { JsonText.parse(byteArrayOf(0x22, 0xff.toByte(), 0x22)) }.offset)
    }

    /** Where UTF-8 stops being UTF-8 is where the decoder of Java finds it to, of bytes of any sort. */
    @Test
    fun whereUtf8IsNotUtf8() {
        val random = java.util.Random(38)
        val pieces = listOf(0x41, 0x7f, 0x80, 0xbf, 0xc0, 0xc1, 0xc2, 0xdf, 0xe0, 0xa0, 0xed, 0x9f, 0xef, 0xf0, 0x90, 0xf4, 0x8f, 0xf5, 0xff)

        repeat(20000) {
            val data = ByteArray(random.nextInt(8)) { pieces[random.nextInt(pieces.size)].toByte() }
            val decoder =
                Charsets.UTF_8
                    .newDecoder()
                    .onMalformedInput(java.nio.charset.CodingErrorAction.REPORT)
                    .onUnmappableCharacter(java.nio.charset.CodingErrorAction.REPORT)
            val input = java.nio.ByteBuffer.wrap(data)
            val result = decoder.decode(input, java.nio.CharBuffer.allocate(16), true)
            val expected = if (result.isError) input.position() else -1

            assertEquals(expected, invalidUtf8(data), data.toHex())
        }
    }

    /** An error is where the JSON is found not to be JSON, and at the end of the data if it ends too soon, as in the runtime for Rust. */
    @Test
    fun jsonErrorsTellWhereTheyAre() {
        for ((text, what, offset) in listOf(
            Triple("", "Expected a JSON value.", 0),
            Triple("{\"p\":1,", "Expected a name in a JSON object.", 7),
            Triple("{\"p\":1", "Expected , or } in a JSON object.", 6),
            Triple("{\"p\" 1}", "Expected : in a JSON object.", 5),
            Triple("[1 2]", "Expected , or ] in a JSON array.", 3),
            Triple("{\"\u00e9\":x}", "Expected a JSON value.", 6),
            Triple("\"abc", "A JSON string is not ended.", 4),
            Triple("\"a\\", "A JSON string is not ended.", 3),
            Triple("\"a\\qb\"", "Bad escape in a JSON string.", 3),
            Triple("\"a\\u12x4\"", "Bad \\u escape in a JSON string.", 4),
            Triple("\"a\\ud800b\"", "A lone surrogate in a JSON string.", 2),
            Triple("\"a\\ud800\\u0041\"", "A lone surrogate in a JSON string.", 2),
            Triple("\"a\\udc00\"", "A lone surrogate in a JSON string.", 2),
            Triple("\"a\u0001\"", "A control character in a JSON string.", 2),
            Triple("[1,-x]", "Bad JSON number.", 3),
            Triple("1.e5", "Bad JSON number.", 0),
            Triple("NaN", "Expected a JSON value.", 0),
            Triple("[-Infinity]", "Expected a JSON value.", 1),
            Triple("{} x", "Data after the JSON value.", 3),
            Triple("[".repeat(129) + " [", "The JSON is nested too deeply.", 130),
            Triple("[" + "1".repeat(4301) + "]", "A JSON integer with too many digits.", 1),
        )) {
            val error = assertThrows<DecodeException>(text) { JsonText.parse(text.toByteArray()) }

            assertEquals(what, error.message, text)
            assertEquals(offset, error.offset, text)
        }
    }

    @Test
    fun writesStringsAsPython() {
        val out = StringBuilder()

        JsonText.writeString(out, "a\"\\/\n\t\u0001\u00e9\u007f\ud83d\ude00")

        assertEquals("\"a\\\"\\\\/\\n\\t\\u0001\\u00e9\\u007f\\ud83d\\ude00\"", out.toString())
        assertEquals("{\n  \"a\": [\n    1,\n    {}\n  ]\n}", JsonText.indent("{\"a\":[1,{}]}", 2))
    }
}
