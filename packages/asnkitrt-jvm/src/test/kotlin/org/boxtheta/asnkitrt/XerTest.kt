// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

package org.boxtheta.asnkitrt

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertThrows
import java.io.File

/** The XML XER reads and writes, past what the vectors have. */
class XerTest {
    /** A spec of the vectors in which `A` is a character string. */
    private val strings = Specification.load(File(repository, "tests/vectors/specs/7109b8113d927714.asni"), Options(Codec.XER))

    private fun read(xml: String): Value = strings.decode("A", xml.toByteArray())

    /** The same, but lenient. */
    private val lenientStrings = Specification.load(File(repository, "tests/vectors/specs/7109b8113d927714.asni"), Options(Codec.XER, lenient = true))

    @Test
    fun readsWhatXmlAllows() {
        assertEquals(Value.Text("t&AB<c>"), read("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<A>t&amp;&#65;&#x42;&lt;c></A>\n"))
        // Line ends are line feeds, but for a reference.
        assertEquals(Value.Text("a\nb\nc\r"), read("<A>a\r\nb\rc&#13;</A>"))
    }

    /**
     * BASIC-XER has no attributes, namespaces, comments, processing instructions or CDATA
     * sections, and no XML declaration but one (X.693 8.1.2, 8.2.1, 8.3.1), which a lenient
     * decoder leaves out, takes the local name of an element, also with a prefix that is not
     * declared, and reads any declaration of XML 1.0 in UTF-8.
     */
    @Test
    fun leavesOutWhatXerDoesNotHaveIfLenient() {
        for ((xml, message) in listOf(
            "<!-- c --><A x='1' y=\"&lt;\">x</A>" to "A: XER has no comments.",
            "<A x='1' y=\"&lt;\">x</A>" to "A: XER has no attributes.",
            "<n:A xmlns:n='urn:x'>x</n:A>" to "A: XER has no attributes.",
            "<n:A>x</n:A>" to "A: XER has no namespaces.",
            "<?pi?><A>x</A>" to "A: XER has no processing instructions.",
            "<A>x</A><!-- c -->" to "A: XER has no comments.",
            "<A><![CDATA[x]]></A>" to "A: XER has no CDATA sections.",
            "<?xml version=\"1.0\"?><A>x</A>" to "A: The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
            "<?xml version='1.0' encoding='utf-8' standalone='yes'?><A>x</A>" to
                "A: The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
            "\uFEFF<A>x</A>" to "A: XER has no byte order mark.",
            "\n<A>x</A>" to "A: XER has white-space before the document element only after the XML declaration.",
        )) {
            assertEquals(message, assertThrows<DecodeException>(xml) { read(xml) }.message, xml)
            assertEquals(Value.Text("x"), lenientStrings.decode("A", xml.toByteArray()), xml)
        }
    }

    /** XML of another version or in another encoding is read otherwise, and is an error even to a lenient decoder. */
    @Test
    fun readsOnlyXml10InUtf8() {
        for ((xml, message) in listOf(
            "<?xml version=\"1.1\" encoding=\"UTF-8\"?><A>x</A>" to "A: The document is not of XML 1.0.",
            "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><A>x</A>" to "A: The document is not in UTF-8.",
            "<!DOCTYPE A><A>x</A>" to "A: A document type declaration is not supported.",
        )) {
            assertEquals(message, assertThrows<DecodeException>(xml) { read(xml) }.message, xml)
            assertEquals(message, assertThrows<DecodeException>(xml) { lenientStrings.decode("A", xml.toByteArray()) }.message, xml)
        }
    }

    @Test
    fun refusesWhatIsNotXmlOrMayGrow() {
        val laughs =
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE A [<!ENTITY a \"aaaaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;\">" +
                "<!ENTITY c \"&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;\">]><A>&c;</A>"

        val ends = "The XML ends before the document element is closed."
        val outside = "The XML has something other than white-space outside the document element."
        val reference = "The XML has a reference that is not to a character."
        val tag = "The XML has a tag that is not well formed."
        val character = "The XML has a character that XML does not allow."
        val endTag = "The XML has an end tag that does not match its start tag."

        // What is wrong, and where, the same as the runtimes for Rust and Python tell, to a lenient
        // decoder too.
        for ((bad, expected) in listOf(
            "" to (ends to 0),
            "<A>" to (ends to 3),
            "<A></B>" to (endTag to 3),
            "<A/><B/>" to (outside to 4),
            "<A>&nope;</A>" to (reference to 3),
            "<A>&#0;</A>" to (reference to 3),
            "<A x=1/>" to (tag to 0),
            "<A x='1' x='2'/>" to (tag to 0),
            "text<A/>" to (outside to 0),
            "<A/>text" to (outside to 4),
            "<A>\u0001</A>" to (character to 3),
            "<A>&#xD800;</A>" to (reference to 3),
            "</A>" to (endTag to 0),
            "<A>" + "<x>".repeat(200) + "</x>".repeat(200) + "</A>" to ("The XML is nested too deeply." to 384),
            "<A>\uFFFE</A>" to (character to 3),
            "<A x='\uFFFE'/>" to (character to 6),
            "<A/><![CDATA[]]>" to (outside to 4),
            "<A>x</A>\n<?xml version=\"1.0\"?>" to ("The XML has an XML declaration that is not at its start." to 9),
            "<A>x</A><!-- \u0001 -->" to (character to 13),
            "<A>x</A><?pi \uFFFE?>" to (character to 13),
        )) {
            for (spec in listOf(strings, lenientStrings)) {
                val error = assertThrows<DecodeException>(bad) { spec.decode("A", bad.toByteArray()) }

                assertEquals("A: ${expected.first}", error.message, bad)
                assertEquals(expected.second, error.offset, bad)
            }
        }

        // A document type declaration can define entities, which are made as large as they say and
        // read from where they say.
        for ((bad, offset) in listOf(
            "<!DOCTYPE A [<!ENTITY e 'x'>]><A>&e;</A>" to 0,
            "<!DOCTYPE A SYSTEM \"file:///etc/passwd\"><A/>" to 0,
            "<!DOCTYPE A><A/>" to 0,
            laughs to 38,
        )) {
            for (spec in listOf(strings, lenientStrings)) {
                val error = assertThrows<DecodeException>(bad) { spec.decode("A", bad.toByteArray()) }

                assertEquals("A: A document type declaration is not supported.", error.message, bad)
                assertEquals(offset, error.offset, bad)
            }
        }

        assertEquals("A: The document is not of XML 1.0.", assertThrows<DecodeException> { read("<?xml version=\"1.1\"?><A>&#1;</A>") }.message)

        val utf8 = assertThrows<DecodeException> { strings.decode("A", byteArrayOf(0x3c, 0x41, 0x3e, 0xff.toByte())) }

        assertEquals("A: Expected UTF-8.", utf8.message)
        assertEquals(3, utf8.offset)
    }

    @Test
    fun charactersXmlDoesNotHave() {
        // As an empty element of its name (X.680 12.15.5).
        assertEquals("<A>a<bel/>b&#13;&lt;&amp;&gt;&#233;&#128512;</A>", String(strings.encode("A", Value.Text("a\u0007b\r<&>é😀"))))
        assertEquals(Value.Text("a\u0007b\u0000"), read("<A>a<bel/>b<nul /></A>"))
        assertThrows<DecodeException> { read("<A>a<bell/></A>") }
        assertThrows<DecodeException> { read("<A>a<bel>x</bel></A>") }
        assertThrows<EncodeException> { strings.encode("A", Value.Text("\ud800")) }
    }

    @Test
    fun reals() {
        for ((value, text) in listOf(
            0.0 to "0",
            -0.0 to "-0",
            1.0 to "1.0E0",
            0.001 to "0.001E0",
            -2.25 to "-2.25E0",
            10.0 to "1.0E1",
            12345.0 to "1.2345E4",
            1e-5 to "1.0E-5",
            -1.5e-300 to "-1.5E-300",
            Double.MAX_VALUE to "1.7976931348623157E308",
            Double.MIN_VALUE to "5.0E-324",
        )) {
            assertEquals(text, xmlReal(value))
            assertTrue(isXmlReal(text), text)
            assertEquals(value, text.toDouble())
        }

        for (text in listOf("1", "-1", "1.", "1.5", "1e5", "1E-5", "1.e+5", "-0", "0", "0.", "0.5", "0.05E3", "1E0", "1E-0")) {
            assertTrue(isXmlReal(text), text)
            assertTrue(isXmlReal(text, lenient = true), text)
        }

        // The first digit is 0 only if it is the only one, or before a point and a fraction that is
        // not all 0, and an exponent has no 0 before its first digit (X.680 12.9, X.693 9.2.4); as XER
        // was written, as 0.0E0, a lenient decoder reads them.
        for (text in listOf("00", "01", "007.50", "0.0", "0.0E0", "-0.0E0", "0E0", "0.E5", "1E05", "1e-07")) {
            assertFalse(isXmlReal(text), text)
            assertTrue(isXmlReal(text, lenient = true), text)
        }

        for (text in listOf("", "-", ".5", "+1", "1.5.", "1e", "1e+", "inf", "NaN", "INF", "1 ", "--1", "1d", "0x1p3")) {
            assertFalse(isXmlReal(text), text)
            assertFalse(isXmlReal(text, lenient = true), text)
        }
    }
}
