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
 * What JER decodes and encodes of the types of `tests/files/jer_instructions.asn`, which have JER
 * encoding instructions, and what it rejects, held to what `tests/files/jer_instructions.json`
 * says, which was worked out of X.697 and not taken from a runtime.
 */
class JerInstructionsTest {
    private val mapper = ObjectMapper().enable(DeserializationFeature.USE_BIG_INTEGER_FOR_INTS)
    private val cases = mapper.readTree(File(repository, "tests/files/jer_instructions.json"))
    private val vectors = VectorsTest()
    private val file = File(repository, "tests/files/jer_instructions.asni")

    private fun spec(lenient: Boolean): Specification = Specification.load(file, Options(Codec.JER, lenient = lenient))

    private fun lenient(case: JsonNode): Boolean = case["lenient"]?.booleanValue() ?: false

    @Test
    fun whatIsJerIsDecoded() {
        assertTrue(cases["decodes"].size() > 0)

        for (case in cases["decodes"]) {
            val spec = spec(lenient(case))
            val type = case["type"].textValue()
            val decoded = spec.decode(type, case["jer"].textValue().toByteArray())

            assertTrue(vectors.same(decoded, vectors.valueOf(spec, type, case["value"])), "$case: $decoded")

            // Which tells the sign of a zero too.
            case["reencoded"]?.let { assertEquals(it.textValue(), String(spec.encode(type, decoded)), "$case") }
        }
    }

    /** Each error tells where it is, in the value and in the data, and what is wrong. */
    @Test
    fun whatIsNotJerIsAnErrorWhereItIs() {
        assertTrue(cases["errors"].size() > 0)

        for (case in cases["errors"]) {
            val spec = spec(lenient(case))
            val type = case["type"].textValue()
            val error = assertThrows<DecodeException>("$case") { spec.decode(type, case["jer"].textValue().toByteArray()) }
            val location = case["location"].textValue()

            assertEquals(location, error.path, "$case")
            assertEquals(case["message"].textValue(), error.what, "$case")
            assertEquals("$location: ${case["message"].textValue()}", error.message, "$case")
            assertEquals(case["offset"].intValue(), error.offset, "$case")
        }
    }

    /** What is not a value of the type as JER writes it is an error where it is. */
    @Test
    fun whatJerDoesNotWriteIsAnErrorWhereItIs() {
        assertTrue(cases["encode_errors"].size() > 0)

        val spec = spec(false)

        for (case in cases["encode_errors"]) {
            val type = case["type"].textValue()
            val value = vectors.valueOf(spec, type, case["value"])
            val error = assertThrows<EncodeException>("$case") { spec.encode(type, value) }

            assertEquals(case["location"].textValue(), error.path, "$case")
            assertEquals(case["message"].textValue(), error.what, "$case")
        }
    }

    /** The file is of version 3.0, as it has JER encoding instructions, and is read. */
    @Test
    fun theFileIsOfVersion3() {
        val data = file.readBytes()

        assertEquals(listOf<Byte>(3, 0), data.slice(4 until 6))
        assertEquals(3 to 0, Asni.readHeader(data).let { it.majorVersion to it.minorVersion })
    }

    /** Base64 is that of RFC 4648 with padding, and nothing else is read as it. */
    @Test
    fun base64IsStrict() {
        for ((bytes, text) in listOf(
            "" to "",
            "f" to "Zg==",
            "fo" to "Zm8=",
            "foo" to "Zm9v",
            "foob" to "Zm9vYg==",
            "fooba" to "Zm9vYmE=",
            "foobar" to "Zm9vYmFy",
        )) {
            assertEquals(text, base64Encode(bytes.toByteArray()))
            assertEquals(bytes, base64Decode(text)?.let { String(it) })
        }

        val all = ByteArray(256) { it.toByte() }

        assertEquals(java.util.Base64.getEncoder().encodeToString(all), base64Encode(all))
        assertTrue(all.contentEquals(base64Decode(base64Encode(all))))

        // No padding, padding too long or in the middle, bits past the bytes, a line break and
        // what is not of the alphabet.
        for (bad in listOf("Zg", "Zg=", "Z===", "Zg==Zg==", "Zh==", "Zm9=", "Zm9v\nYmFy", "Zm9v-_8=", "Zm=v")) {
            assertEquals(null, base64Decode(bad), bad)
        }
    }
}
