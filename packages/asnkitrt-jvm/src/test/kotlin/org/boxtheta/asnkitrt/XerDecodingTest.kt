// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

package org.boxtheta.asnkitrt

import com.fasterxml.jackson.databind.DeserializationFeature
import com.fasterxml.jackson.databind.JsonNode
import com.fasterxml.jackson.databind.ObjectMapper
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertThrows
import java.io.File

/**
 * What XER decodes of XML given as the types of `tests/files/xer_decoding.asn`, and what it
 * rejects, held to what `tests/files/xer_decoding.json` says, which was worked out of X.693 and
 * X.680 and not taken from a runtime.
 */
class XerDecodingTest {
    private val mapper = ObjectMapper().enable(DeserializationFeature.USE_BIG_INTEGER_FOR_INTS)
    private val cases = mapper.readTree(File(repository, "tests/files/xer_decoding.json"))
    private val vectors = VectorsTest()

    private fun spec(lenient: Boolean): Specification =
        Specification.load(File(repository, "tests/files/xer_decoding.asni"), Options(Codec.XER, lenient = lenient))

    private fun lenient(case: JsonNode): Boolean = case["lenient"]?.booleanValue() ?: false

    @Test
    fun whatIsXerIsDecoded() {
        for (case in cases["decodes"]) {
            val spec = spec(lenient(case))
            val type = case["type"].textValue()
            val decoded = spec.decode(type, case["xer"].textValue().toByteArray())

            assertTrue(vectors.same(decoded, vectors.valueOf(spec, type, case["value"])), "$case: $decoded")

            // Which tells the sign of a zero too.
            case["reencoded"]?.let { assertEquals(it.textValue(), String(spec.encode(type, decoded)), "$case") }
        }
    }

    /** Each error tells where it is and, when the runtimes give the same, what is wrong. */
    @Test
    fun whatIsNotXerIsAnErrorWhereItIs() {
        for (case in cases["errors"]) {
            val spec = spec(lenient(case))
            val type = case["type"].textValue()
            val error = assertThrows<DecodeException>("$case") { spec.decode(type, case["xer"].textValue().toByteArray()) }
            val location = case["location"].textValue()

            assertEquals(location, error.path, "$case")
            assertEquals(type, (error.location.first() as Step.Name).name, "$case")
            assertEquals("$location: ${case["message"].textValue()}", error.message, "$case")
            assertEquals(case["offset"].intValue(), error.offset, "$case")
        }
    }

    /**
     * The offset of an error is in bytes of the data, of which a character that is not ASCII is
     * more than one, and UTF-8 that is not UTF-8 is an error at its first byte.
     */
    @Test
    fun anOffsetIsInBytes() {
        val strict = spec(false)
        val lenient = spec(true)

        for ((spec, data, expected) in listOf(
            // The examples of the issue that asked for it.
            Triple(strict, "<S><a>1</a><zzz>2</zzz></S>".toByteArray(), Triple("S.zzz", "The type has no member of this name.", 11)),
            Triple(strict, "<S><a>1</a".toByteArray(), Triple("S", "The XML ends before the document element is closed.", 10)),
            Triple(strict, "<S><a>\u00e9\ud83d\ude00</a></S>".toByteArray(), Triple("S.a", "Expected an integer.", 3)),
            Triple(strict, "<S><!-- \u00e9\ud83d\ude00 --><a>x</a></S>".toByteArray(), Triple("S", "XER has no comments.", 3)),
            Triple(lenient, "<S><!-- \u00e9\ud83d\ude00 --><a>x</a></S>".toByteArray(), Triple("S.a", "Expected an integer.", 18)),
            Triple(lenient, "\uFEFF<S><a>x</a></S>".toByteArray(), Triple("S.a", "Expected an integer.", 6)),
            Triple(lenient, "\uFEFF<?xml version=\"1.1\"?><S/>".toByteArray(), Triple("S", "The document is not of XML 1.0.", 3)),
            Triple(strict, "<S><a>\u00e9</b></S>".toByteArray(), Triple("S", "The XML has an end tag that does not match its start tag.", 8)),
            Triple(strict, "<S><a>\ud83d\ude00&nope;</a></S>".toByteArray(), Triple("S", "The XML has a reference that is not to a character.", 10)),
            Triple(strict, "<S><a>\ufffe</a></S>".toByteArray(), Triple("S", "The XML has a character that XML does not allow.", 6)),
            Triple(strict, byteArrayOf('<'.code.toByte(), 'S'.code.toByte(), '>'.code.toByte(), 0xc3.toByte(), 0xa9.toByte(), 0xff.toByte()), Triple("S", "Expected UTF-8.", 5)),
        )) {
            val error = assertThrows<DecodeException>(expected.toString()) { spec.decode("S", data) }

            assertEquals("${expected.first}: ${expected.second}", error.message, expected.toString())
            assertEquals(expected.third, error.offset, expected.toString())
        }
    }

    @Test
    fun realsADoubleDoesNotHoldAreErrors() {
        val spec = spec(false)

        for ((xml, message) in listOf(
            "<R><r>1E400</r></R>" to "The number is too large for a REAL, a float of 64 bits here.",
            "<R><r>1E-400</r></R>" to "The number is not 0 and too close to 0 for a REAL, a float of 64 bits here.",
        )) {
            val error = assertThrows<DecodeException>(xml) { spec.decode("R", xml.toByteArray()) }

            assertEquals(listOf(Step.Name("R"), Step.Name("r")), error.location, xml)
            assertEquals("R.r: $message", error.message, xml)
        }
    }

    /**
     * What XER writes of a REAL is as it was: the special values are empty elements (X.693
     * 8.3.8), and the digits those of `repr()` of Python.
     */
    @Test
    fun aRealIsWrittenAsItWas() {
        val spec = spec(false)

        for ((value, written) in listOf(
            Double.POSITIVE_INFINITY to "<R><r><PLUS-INFINITY /></r></R>",
            Double.NEGATIVE_INFINITY to "<R><r><MINUS-INFINITY /></r></R>",
            Double.NaN to "<R><r><NOT-A-NUMBER /></r></R>",
            -0.0 to "<R><r>-0</r></R>",
            0.0 to "<R><r>0</r></R>",
            0.1 to "<R><r>0.1E0</r></R>",
            40.0 to "<R><r>4.0E1</r></R>",
            4.9e-324 to "<R><r>5.0E-324</r></R>",
            1.5e16 to "<R><r>1.5E16</r></R>",
            1e-7 to "<R><r>1.0E-7</r></R>",
            Double.MAX_VALUE to "<R><r>1.7976931348623157E308</r></R>",
        )) {
            assertEquals(written, String(spec.encode("R", Value.Map("r" to Value.Real(value)))), "$value")
        }
    }

    /** The additions before the root members after them (X.680 25.20). */
    @Test
    fun membersOfASequenceAreWrittenInTheirOrder() {
        val spec = spec(false)
        val value = Value.Map("a" to Value.Integer(1), "b" to Value.Integer(2), "c" to Value.Integer(3))

        assertEquals("<M><a>1</a><b>2</b><c>3</c></M>", String(spec.encode("M", value)))
    }
}
