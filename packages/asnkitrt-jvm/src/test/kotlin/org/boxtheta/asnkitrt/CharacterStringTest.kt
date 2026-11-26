// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

package org.boxtheta.asnkitrt

import com.fasterxml.jackson.databind.DeserializationFeature
import com.fasterxml.jackson.databind.JsonNode
import com.fasterxml.jackson.databind.ObjectMapper
import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import java.io.File

/**
 * CHARACTER STRING (X.680 44) in the codecs of this runtime, held to what
 * `tests/files/character_string.json` says each makes of the types of
 * `tests/files/character_string.asn`, which was worked out of the
 * standards and not taken from a runtime.
 */
class CharacterStringTest {
    private val mapper = ObjectMapper().enable(DeserializationFeature.USE_BIG_INTEGER_FOR_INTS)
    private val cases = mapper.readTree(File(repository, "tests/files/character_string.json"))
    private val vectors = VectorsTest()
    private val codecs = listOf("ber", "der", "jer", "xer")

    private fun spec(codec: String): Specification =
        Specification.load(File(repository, "tests/files/character_string.asni"), Options(Codec.valueOf(codec.uppercase())))

    private fun encodingOf(
        codec: String,
        written: String,
    ): ByteArray = if (codec == "jer" || codec == "xer") written.toByteArray(Charsets.UTF_8) else hex(written)

    private fun cases(name: String): List<JsonNode> = cases[name].toList()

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

        assertTrue(tried > 50, "$tried")
    }

    @Test
    fun berTakesWhatDerDoesNot() {
        for (case in cases("decodes")) {
            val spec = spec(case["codec"].textValue())
            val type = case["type"].textValue()
            val decoded = spec.decode(type, hex(case["encoded"].textValue()))

            assertTrue(vectors.same(decoded, vectors.valueOf(spec, type, case["value"])), "$case")
        }
    }

    @Test
    fun whatIsWrongIsAnError() {
        for (case in cases("errors")) {
            val codec = case["codec"].textValue()

            if (codec !in codecs) continue

            val spec = spec(codec)
            val type = case["type"].textValue()
            val result =
                runCatching {
                    when (case["operation"].textValue()) {
                        "encode" -> spec.encode(type, vectors.valueOf(spec, type, case["value"]))
                        else -> spec.decode(type, hex(case["encoded"].textValue()))
                    }
                }

            assertTrue(result.isFailure, "$case")
        }
    }

    @Test
    fun valuesAreCheckedAgainstTheConstraints() {
        val spec = spec("ber")

        for (case in cases("constraints")) {
            val type = case["type"].textValue()
            val result = runCatching { spec.checkConstraints(type, vectors.valueOf(spec, type, case["value"])) }

            assertEquals(case["ok"].booleanValue(), result.isSuccess, "$case: $result")
        }
    }

    @Test
    fun aCutOrChangedEncodingIsAnErrorAndNotACrash() {
        for (codec in listOf("ber", "der")) {
            val spec = spec(codec)

            for (case in cases("cases")) {
                val encoded = hex(case[codec]?.textValue() ?: continue)
                val type = case["type"].textValue()

                for (end in encoded.indices) {
                    assertTrue(runCatching { spec.decode(type, encoded.copyOf(end)) }.exceptionOrNull() is AsnkitException, "$case $end")
                }

                for (index in encoded.indices) {
                    for (flip in listOf(0x01, 0x80, 0xff)) {
                        val changed = encoded.copyOf()

                        changed[index] = (changed[index].toInt() xor flip).toByte()

                        val error = runCatching { spec.decode(type, changed) }.exceptionOrNull()

                        assertTrue(error == null || error is AsnkitException, "$case $index: $error")
                    }
                }
            }
        }
    }
}
