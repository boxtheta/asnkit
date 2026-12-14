// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

package org.boxtheta.asnkitrt

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test
import java.io.File
import java.time.LocalDateTime

/** The seconds of a UTCTime and a GeneralizedTime in the codecs that write text. */
class TimeTest {
    private fun spec(codec: Codec): Specification =
        Specification.load(File(repository, "tests/vectors/specs/01756e6c0a7733e7.asni"), Options(codec))

    private val jer = spec(Codec.JER)
    private val xer = spec(Codec.XER)
    private val ber = spec(Codec.BER)
    private val der = spec(Codec.DER)

    private fun time(
        second: Int,
        nano: Int = 0,
        offset: Int? = null,
    ) = Value.DateTime(LocalDateTime.of(2026, 12, 13, 3, 51, second, nano), offset)

    private fun json(
        type: String,
        value: Value,
    ): String = String(jer.encode(type, value))

    private fun xml(
        type: String,
        value: Value,
    ): String = String(xer.encode(type, value))

    private fun ascii(
        spec: Specification,
        type: String,
        value: Value,
    ): String = String(spec.encode(type, value), Charsets.ISO_8859_1)

    @Test
    fun jerWritesTheSecondsThatAre0() {
        assertEquals("\"261213035100Z\"", json("Utctime", time(0)))
        assertEquals("\"20261213035100\"", json("GeneralizedTime1", time(0)))
        assertEquals("\"20261213035100Z\"", json("GeneralizedTime1", time(0, offset = 0)))
        assertEquals("\"20261213035100+0130\"", json("GeneralizedTime1", time(0, offset = 90)))
        assertEquals("\"261213035100-0200\"", json("Utctime", time(0, offset = -120)))
    }

    @Test
    fun xerWritesTheSecondsThatAre0() {
        assertEquals("<Utctime>261213035100Z</Utctime>", xml("Utctime", time(0)).trim())
        assertEquals("<GeneralizedTime1>20261213035100</GeneralizedTime1>", xml("GeneralizedTime1", time(0)).trim())
        assertEquals("<GeneralizedTime1>20261213035100Z</GeneralizedTime1>", xml("GeneralizedTime1", time(0, offset = 0)).trim())
        assertEquals("<GeneralizedTime1>20261213035100+0130</GeneralizedTime1>", xml("GeneralizedTime1", time(0, offset = 90)).trim())
        assertEquals("<Utctime>261213035100-0200</Utctime>", xml("Utctime", time(0, offset = -120)).trim())
    }

    @Test
    fun theRestOfTheStringIsAsItWas() {
        assertEquals("\"261213035107Z\"", json("Utctime", time(7)))
        assertEquals("\"20261213035107.5Z\"", json("GeneralizedTime1", time(7, 500_000_000, 0)))
        assertEquals("\"20261213035100.25\"", json("GeneralizedTime1", time(0, 250_000_000)))
        assertEquals("<Utctime>261213035107+0100</Utctime>", xml("Utctime", time(7, offset = 60)).trim())
        assertEquals("<GeneralizedTime1>20261213035107.5Z</GeneralizedTime1>", xml("GeneralizedTime1", time(7, 500_000_000, 0)).trim())
        assertEquals("<GeneralizedTime1>20261213035100.25</GeneralizedTime1>", xml("GeneralizedTime1", time(0, 250_000_000)).trim())
    }

    @Test
    fun theShortFormIsStillRead() {
        assertEquals(jer.decode("Utctime", "\"261213035100Z\"".toByteArray()), jer.decode("Utctime", "\"2612130351Z\"".toByteArray()))
        assertEquals(jer.decode("GeneralizedTime1", "\"20261213035100Z\"".toByteArray()), jer.decode("GeneralizedTime1", "\"202612130351Z\"".toByteArray()))
        assertEquals(time(0, offset = 0), jer.decode("GeneralizedTime1", "\"202612130351Z\"".toByteArray()))
        assertEquals(
            xer.decode("Utctime", "<Utctime>261213035100Z</Utctime>".toByteArray()),
            xer.decode("Utctime", "<Utctime>2612130351Z</Utctime>".toByteArray()),
        )
        assertEquals(
            xer.decode("GeneralizedTime1", "<GeneralizedTime1>20261213035100Z</GeneralizedTime1>".toByteArray()),
            xer.decode("GeneralizedTime1", "<GeneralizedTime1>202612130351Z</GeneralizedTime1>".toByteArray()),
        )
    }

    @Test
    fun berKeepsTheShortFormAndDerTheSeconds() {
        assertEquals("\u0017\u000b2612130351Z", ascii(ber, "Utctime", time(0)))
        assertEquals("\u0018\r202612130351Z", ascii(ber, "GeneralizedTime1", time(0, offset = 0)))
        assertEquals("\u0017\r261213035107Z", ascii(ber, "Utctime", time(7)))
        assertEquals("\u0017\r261213035100Z", ascii(der, "Utctime", time(0)))
        assertEquals("\u0018\u000f20261213035100Z", ascii(der, "GeneralizedTime1", time(0, offset = 0)))
    }
}
