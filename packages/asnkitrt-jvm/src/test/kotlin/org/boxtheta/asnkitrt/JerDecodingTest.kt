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
import java.math.BigInteger

/**
 * What JER decodes of JSON given as the types of `tests/files/jer_decoding.asn`, and what it
 * rejects, held to what `tests/files/jer_decoding.json` says, which was worked out of X.697 and
 * not taken from a runtime.
 */
class JerDecodingTest {
    private val mapper = ObjectMapper().enable(DeserializationFeature.USE_BIG_INTEGER_FOR_INTS)
    private val cases = mapper.readTree(File(repository, "tests/files/jer_decoding.json"))
    private val vectors = VectorsTest()

    private fun spec(lenient: Boolean): Specification =
        Specification.load(File(repository, "tests/files/jer_decoding.asni"), Options(Codec.JER, lenient = lenient))

    private fun lenient(case: JsonNode): Boolean = case["lenient"]?.booleanValue() ?: false

    @Test
    fun whatIsJerIsDecoded() {
        for (case in cases["decodes"]) {
            val spec = spec(lenient(case))
            val type = case["type"].textValue()
            val decoded = spec.decode(type, case["jer"].textValue().toByteArray())

            assertTrue(vectors.same(decoded, vectors.valueOf(spec, type, case["value"])), "$case: $decoded")

            // Which tells the sign of a zero too.
            case["reencoded"]?.let { assertEquals(it.textValue(), String(spec.encode(type, decoded)), "$case") }
        }
    }

    /** Each error tells where it is and what is wrong. */
    @Test
    fun whatIsNotJerIsAnErrorWhereItIs() {
        for (case in cases["errors"]) {
            val spec = spec(lenient(case))
            val type = case["type"].textValue()
            val error = assertThrows<DecodeException>("$case") { spec.decode(type, case["jer"].textValue().toByteArray()) }
            val location = case["location"].textValue()

            assertEquals(location, error.path, "$case")
            assertEquals(type, (error.location.first() as Step.Name).name, "$case")
            assertEquals("$location: ${case["message"].textValue()}", error.message, "$case")
        }
    }

    /**
     * What JER writes of a REAL is as it was: the special values, of a type that has them, are the
     * strings of X.697 23.2, and the digits those of `repr()` of Python.
     */
    @Test
    fun aRealIsWrittenAsItWas() {
        val spec = spec(false)

        for ((value, written) in listOf(
            Double.POSITIVE_INFINITY to """{"r":"INF"}""",
            Double.NEGATIVE_INFINITY to """{"r":"-INF"}""",
            Double.NaN to """{"r":"NaN"}""",
            -0.0 to """{"r":"-0"}""",
            0.0 to """{"r":0.0}""",
            0.1 to """{"r":0.1}""",
            40.0 to """{"r":40.0}""",
            4.9e-324 to """{"r":5e-324}""",
            1.5e16 to """{"r":1.5e+16}""",
            1e-7 to """{"r":1e-07}""",
            Double.MAX_VALUE to """{"r":1.7976931348623157e+308}""",
        )) {
            assertEquals(written, String(spec.encode("R", Value.Map("r" to Value.Real(value)))), "$value")
        }
    }

    @Test
    fun aRealGivenAsAnIntegerIsWrittenAsOne() {
        val spec = spec(false)

        assertEquals("""{"r":40}""", String(spec.encode("R", Value.Map("r" to Value.Integer(40)))))
        assertEquals("""{"r":40.0}""", String(spec.encode("R", Value.Map("r" to Value.Real(40.0)))))
        assertEquals(Value.Map("r" to Value.Real(40.0)), spec.decode("R", """{"r":40}""".toByteArray()))

        // One a double holds only to the nearest one is written as it is, and one it does not hold
        // is not a REAL here: 2**1024 - 2**970 is as near the largest double as 2**1024.
        val tie = BigInteger.TWO.pow(1024) - BigInteger.TWO.pow(970)
        val largest = tie - BigInteger.ONE

        assertEquals("""{"r":1152921504606846977}""", String(spec.encode("R", Value.Map("r" to Value.Integer(BigInteger.TWO.pow(60) + BigInteger.ONE)))))
        assertEquals("""{"r":$largest}""", String(spec.encode("R", Value.Map("r" to Value.Integer(largest)))))

        for (big in listOf(tie, tie.negate(), BigInteger.TEN.pow(400))) {
            val error = assertThrows<EncodeException>("$big") { spec.encode("R", Value.Map("r" to Value.Integer(big))) }

            assertEquals("R.r: The integer is too large for a REAL.", error.message, "$big")
        }
    }
}
