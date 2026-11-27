// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

package org.boxtheta.asnkitrt

import com.fasterxml.jackson.databind.DeserializationFeature
import com.fasterxml.jackson.databind.JsonNode
import com.fasterxml.jackson.databind.ObjectMapper
import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.File

/**
 * Defaults of members in the codecs of this runtime, held to what
 * `tests/files/defaults.json` says each makes of the types of
 * `tests/files/defaults.asn`, which was worked out of the standards and
 * not taken from a runtime.
 */
class DefaultsTest {
    private val mapper = ObjectMapper().enable(DeserializationFeature.USE_BIG_INTEGER_FOR_INTS)
    private val cases = mapper.readTree(File(repository, "tests/files/defaults.json"))
    private val vectors = VectorsTest()
    private val codecs = listOf("ber", "der", "jer", "xer")

    private fun spec(codec: String): Specification =
        Specification.load(File(repository, "tests/files/defaults.asni"), Options(Codec.valueOf(codec.uppercase())))

    private fun encodingOf(
        codec: String,
        written: String,
    ): ByteArray = if (codec == "jer" || codec == "xer") written.toByteArray(Charsets.UTF_8) else hex(written)

    private fun cases(name: String): List<JsonNode> = cases[name]?.toList() ?: emptyList()

    @Test
    fun valuesAreEncodedAndDecodedAsTheStandardsSay() {
        var tried = 0

        for (codec in codecs) {
            val spec = spec(codec)

            for (case in cases("cases")) {
                val written = case[codec]?.textValue() ?: continue
                val type = case["type"].textValue()
                val value = vectors.valueOf(spec, type, case["value"])
                val expected = encodingOf(codec, written)
                val what = "$codec $type ${case["value"]}"

                assertArrayEquals(expected, spec.encode(type, value), what)

                val decoded = spec.decode(type, expected)
                val wanted = case["decoded"]?.let { vectors.valueOf(spec, type, it) } ?: value

                assertTrue(vectors.same(decoded, wanted), "$what: $decoded")
                tried += 1
            }
        }

        assertTrue(tried > 0, "$tried")
    }

    @Test
    fun encodingsOfOthersAreDecoded() {
        for (case in cases("decodes")) {
            val codec = case["codec"].textValue()

            if (codec !in codecs) continue

            val spec = spec(codec)
            val type = case["type"].textValue()
            val decoded = spec.decode(type, encodingOf(codec, case["encoded"].textValue()))

            assertTrue(vectors.same(decoded, vectors.valueOf(spec, type, case["value"])), "$case: $decoded")
        }
    }

    @Test
    fun whatIsWrongIsAnError() {
        for (case in cases("errors")) {
            val codec = case["codec"].textValue()

            if (codec !in codecs) continue

            val spec = spec(codec)
            val type = case["type"].textValue()

            assertTrue(runCatching { spec.decode(type, encodingOf(codec, case["encoded"].textValue())) }.isFailure, "$case")
        }
    }
}
