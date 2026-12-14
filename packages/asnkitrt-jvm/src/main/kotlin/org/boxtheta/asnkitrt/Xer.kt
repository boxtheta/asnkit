// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

package org.boxtheta.asnkitrt

import com.ctc.wstx.api.WstxInputProperties
import com.ctc.wstx.stax.WstxInputFactory
import org.codehaus.stax2.XMLStreamReader2
import java.io.StringReader
import java.math.BigInteger
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.CodingErrorAction
import javax.xml.stream.XMLInputFactory
import javax.xml.stream.XMLStreamConstants
import javax.xml.stream.XMLStreamException

// XML Encoding Rules (XER), X.693.
//
// A value is an element named after its type or its member. A SEQUENCE and
// a SET have an element for each member, a CHOICE one for the alternative, a
// SEQUENCE OF and a SET OF one for each item, named after the type of the
// items. A BOOLEAN is `<true />` or `<false />` and an ENUMERATED the element
// of its value, in an element. What is written is the text of
// `ElementTree.tostring` of the runtime for Python, in ASCII.

private const val MAX_DEPTH = 128

/**
 * An element of XML, as far as XER needs it, and the offset [at] of the `<` of its start tag in
 * chars of the text it was read from, which [XmlDocument.bytes] makes bytes of the document, 0 in
 * one that is written.
 */
internal class XmlElement(
    val name: String,
    val at: Int = 0,
) {
    /** The text before the first child, `null` if there is none. */
    var text: String? = null

    val children: ArrayList<XmlElement> = ArrayList()

    /** The text after the element, before the next one, in the element it is in. */
    var tail: String? = null

    fun child(name: String): XmlElement? = children.firstOrNull { it.name == name }

    val isEmpty: Boolean get() = text == null && children.isEmpty()

    companion object {
        /** An element to write, of which a space in the name is `_`. */
        fun of(
            name: String,
            text: String? = null,
        ): XmlElement = XmlElement(name.replace(' ', '_')).also { if (!text.isNullOrEmpty()) it.text = text }
    }
}

/**
 * XML, read with Woodstox and written as `ElementTree.tostring` of Python
 * writes it, in ASCII.
 *
 * A document type declaration is refused, so there are no entities to grow
 * and none that are fetched, and how deep elements are and how many events
 * there are is limited. BASIC-XER has no attributes, namespaces, comments,
 * processing instructions or CDATA sections, and no XML declaration but one
 * (X.693 8.1.2, 8.2.1, 8.3.1), so each is an error, but to a lenient reader,
 * which leaves them out, takes the local name of an element, what comes after
 * its first `:`, as its name, and takes any declaration of XML 1.0 in UTF-8.
 *
 * What is not XML is told by [diagnose], which the runtimes for Rust and
 * Python have too, so that each tells the same of the same XML whatever its
 * reader found.
 */
internal object XmlText {
    /** How many events a document may have. */
    private const val MAX_EVENTS = 4_000_000

    /**
     * The names of the control characters in an `xmlcstring`, by their code
     * (X.680 12.15.5, Table 3). Tab, line feed and carriage return are written
     * as they are.
     */
    private val CONTROLS =
        arrayOf(
            "nul", "soh", "stx", "etx", "eot", "enq", "ack", "bel", "bs", "", "", "vt", "ff", "", "so", "si",
            "dle", "dc1", "dc2", "dc3", "dc4", "nak", "syn", "etb", "can", "em", "sub", "esc", "is4", "is3", "is2", "is1",
        )

    /** The control character an empty element in an `xmlcstring` stands for, as `<bel/>` (X.680 12.15.5). */
    fun control(name: String): Char? {
        val code = CONTROLS.indexOf(name)

        return if (name.isEmpty() || code < 0) null else code.toChar()
    }

    // A factory of Woodstox, and not whatever `XMLInputFactory.newInstance()`
    // finds, is thread-safe once it is set up.
    private val factory: XMLInputFactory =
        WstxInputFactory().apply {
            setProperty(XMLInputFactory.SUPPORT_DTD, false)
            setProperty(XMLInputFactory.IS_SUPPORTING_EXTERNAL_ENTITIES, false)
            setProperty(XMLInputFactory.IS_NAMESPACE_AWARE, false)
            // Not coalescing, so a CDATA section is an event of its own, which is
            // an error but to a lenient reader; text is added up as it comes.
            setProperty(XMLInputFactory.IS_COALESCING, false)
            setProperty("http://java.sun.com/xml/stream/properties/report-cdata-event", true)
            setProperty(XMLInputFactory.IS_REPLACING_ENTITY_REFERENCES, true)
            setProperty(WstxInputProperties.P_MAX_ELEMENT_DEPTH, MAX_DEPTH + 1)
        }

    /** The XML declaration of XER (X.693 8.2.1, 8.2.2). */
    const val DECLARATION = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>"

    private fun isSpace(c: Char): Boolean = c == ' ' || c == '\t' || c == '\r' || c == '\n'

    /** The value of the pseudo-attribute `name` of an XML declaration, if it has it. */
    private fun pseudoAttribute(
        declaration: String,
        name: String,
    ): String? {
        val at = declaration.indexOf(name)

        if (at < 0) return null

        var rest = declaration.substring(at + name.length).trimStart(::isSpace)

        if (!rest.startsWith('=')) return null

        rest = rest.substring(1).trimStart(::isSpace)

        val quote = rest.firstOrNull()?.takeIf { it == '"' || it == '\'' } ?: return null
        val end = rest.indexOf(quote, 1)

        return if (end < 0) null else rest.substring(1, end)
    }

    /**
     * What comes before the document element (X.693 8.2): nothing, or the declaration of XER and
     * white-space, or if `lenient`, a byte order mark, white-space, and any declaration of XML 1.0
     * in UTF-8. Another version or encoding would be read as another text, and is an error even
     * then. Returns the text after the byte order mark.
     *
     * An error is at the start of the document, or at the declaration, after the byte order mark,
     * which is 3 bytes.
     */
    internal fun prolog(
        whole: String,
        lenient: Boolean,
    ): String {
        var text = whole
        var at = 0

        if (text.startsWith('\uFEFF')) {
            if (!lenient) decodeError("XER has no byte order mark.", 0)

            text = text.substring(1)
            at = 3
        }

        val declared = text.startsWith("<?xml") && (text.getOrNull(5)?.let(::isSpace) == true || text.startsWith("?>", 5))

        if (declared) {
            val end = text.indexOf("?>")
            val declaration = if (end < 0) text else text.substring(0, end + 2)

            if (pseudoAttribute(declaration, "version") != "1.0") decodeError("The document is not of XML 1.0.", at)

            if (pseudoAttribute(declaration, "encoding")?.equals("UTF-8", ignoreCase = true) == false) {
                decodeError("The document is not in UTF-8.", at)
            }

            if (!lenient && !text.startsWith(DECLARATION)) {
                decodeError("The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.", at)
            }
        } else if (!lenient && text.firstOrNull()?.let(::isSpace) == true) {
            decodeError("XER has white-space before the document element only after the XML declaration.", at)
        }

        return text
    }

    private fun isXmlChar(code: Int): Boolean =
        code == 0x9 || code == 0xa || code == 0xd || code in 0x20..0xd7ff || code in 0xe000..0xfffd || code in 0x10000..0x10ffff

    /**
     * Where a char of the text Woodstox reads, a char offset as it tells them, is in bytes of the
     * document: of the UTF-8 of the text, after the `base` bytes of the byte order mark. It is
     * counted only for an error, so that reading what has none does not count.
     */
    class Offsets(
        private val text: String,
        private val base: Int,
    ) {
        fun of(offset: Long): Int {
            val to = offset.coerceIn(0L, text.length.toLong()).toInt()
            var bytes = base

            for (index in 0 until to) {
                val c = text[index]

                bytes +=
                    when {
                        c.code < 0x80 -> 1
                        c.code < 0x800 -> 2
                        // The four bytes of a pair, counted at its first half.
                        Character.isHighSurrogate(c) -> 4
                        Character.isLowSurrogate(c) -> 0
                        else -> 3
                    }
            }

            return bytes
        }
    }

    /**
     * Reads the document in `data`, which is UTF-8, leaving out what XER does not have if `lenient`.
     *
     * Each element has the offset of its start tag, in chars, and an error the offset of what it is
     * about, in bytes of `data`: an element, a comment, a processing instruction, a CDATA section or
     * a document type declaration, where it begins; what [diagnose] finds of XML that is not XML.
     */
    fun parse(
        data: ByteArray,
        lenient: Boolean,
    ): XmlDocument {
        // Decoded by the decoder of Java, which refuses what `invalidUtf8()` does, and which tells
        // where only then.
        val text =
            try {
                Charsets.UTF_8
                    .newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(data))
                    .toString()
            } catch (_: CharacterCodingException) {
                decodeError("Expected UTF-8.", invalidUtf8(data))
            }
        val body = prolog(text, lenient)
        val base = if (body.length == text.length) 0 else 3
        val offsets = Offsets(body, base)

        return try {
            val reader = factory.createXMLStreamReader(StringReader(body)) as XMLStreamReader2

            try {
                XmlDocument(read(reader, lenient, data, offsets), offsets)
            } finally {
                reader.close()
            }
        } catch (error: AsnkitException) {
            throw error
        } catch (error: XMLStreamException) {
            malformed(data, error.location?.characterOffset?.let { offsets.of(it.toLong()) } ?: 0)
        } catch (error: RuntimeException) {
            // Woodstox throws some of its errors unchecked, as it reads text
            // only when it is asked for.
            val location = (error.cause as? XMLStreamException)?.location

            malformed(data, location?.characterOffset?.let { offsets.of(it.toLong()) } ?: 0)
        }
    }

    /** The error of XML that the reader refused at `at`: what [diagnose] finds, or else that it is not XML, where the reader found it. */
    private fun malformed(
        data: ByteArray,
        at: Int,
    ): Nothing = throw diagnose(data) ?: DecodeException("Bad XML.", at)

    private fun read(
        reader: XMLStreamReader2,
        lenient: Boolean,
        data: ByteArray,
        offsets: Offsets,
    ): XmlElement {
        val stack = ArrayList<XmlElement>()
        var root: XmlElement? = null
        var events = 0
        val info = reader.locationInfo

        // Text goes to the element that is open, or after its last child.
        // Whether it may be there is told to the caller.
        fun add(more: String): Boolean {
            var index = 0

            while (index < more.length) {
                val code = more.codePointAt(index)

                if (!isXmlChar(code)) return false

                index += Character.charCount(code)
            }

            val open = stack.lastOrNull()

            // Between the elements and around the root, only space.
            if (open == null) return more.all { it == ' ' || it == '\t' || it == '\r' || it == '\n' }

            if (more.isEmpty()) return true

            val last = open.children.lastOrNull()

            if (last != null) last.tail = (last.tail ?: "") + more else open.text = (open.text ?: "") + more

            return true
        }

        // Where the event begins, asked for only when it is needed.
        fun at(): Int = offsets.of(info.startingCharOffset)

        while (true) {
            val event = reader.next()

            events += 1

            if (events > MAX_EVENTS) decodeError("The XML has too many parts.", at())

            when (event) {
                XMLStreamConstants.START_ELEMENT -> {
                    if (root != null) malformed(data, at())

                    // The attributes have to be of characters of XML, even to be left out,
                    // which a tag too deep is not before, as the runtime for Python reads it.
                    for (index in 0 until reader.attributeCount) {
                        if (!reader.getAttributeValue(index).codePoints().allMatch(::isXmlChar)) malformed(data, at())
                    }

                    if (stack.size >= MAX_DEPTH) decodeError("The XML is nested too deeply.", at())

                    // A namespace is declared with an attribute.
                    if (!lenient && reader.attributeCount > 0) decodeError("XER has no attributes.", at())

                    if (!lenient && ':' in reader.localName) decodeError("XER has no namespaces.", at())

                    stack.add(XmlElement(reader.localName.substringAfter(':'), info.startingCharOffset.toInt()))
                }
                XMLStreamConstants.END_ELEMENT -> {
                    val done = stack.removeLastOrNull() ?: malformed(data, at())
                    val parent = stack.lastOrNull()

                    if (parent != null) parent.children.add(done) else root = done
                }
                XMLStreamConstants.CHARACTERS, XMLStreamConstants.SPACE -> if (!add(reader.text)) malformed(data, at())
                // Read whole before what is not XER is told, so that what is not XML is told first,
                // as the readers of the other runtimes do.
                XMLStreamConstants.CDATA -> {
                    val text = reader.text

                    if (stack.isEmpty()) malformed(data, at())

                    if (!lenient) decodeError("XER has no CDATA sections.", at())

                    if (!add(text)) malformed(data, at())
                }
                // A document type declaration, and so any entity but the five XML has.
                XMLStreamConstants.DTD -> decodeError("A document type declaration is not supported.", at())
                XMLStreamConstants.ENTITY_REFERENCE, XMLStreamConstants.ENTITY_DECLARATION -> malformed(data, at())
                XMLStreamConstants.END_DOCUMENT -> break
                XMLStreamConstants.COMMENT -> {
                    val text = reader.text

                    if (!text.codePoints().allMatch(::isXmlChar)) malformed(data, at())

                    if (!lenient) decodeError("XER has no comments.", at())
                }
                XMLStreamConstants.PROCESSING_INSTRUCTION -> {
                    val text = reader.piData.orEmpty()

                    if (!text.codePoints().allMatch(::isXmlChar)) malformed(data, at())

                    if (!lenient) decodeError("XER has no processing instructions.", at())
                }
                // An XML declaration.
                else -> {}
            }
        }

        return if (stack.isEmpty()) root ?: malformed(data, data.size) else malformed(data, data.size)
    }

    /** The XML ends before its document element does, or has none. */
    private const val ENDS = "The XML ends before the document element is closed."
    private const val END_TAG = "The XML has an end tag that does not match its start tag."
    private const val TAG = "The XML has a tag that is not well formed."
    private const val REFERENCE = "The XML has a reference that is not to a character."
    private const val CHARACTER = "The XML has a character that XML does not allow."
    private const val OUTSIDE = "The XML has something other than white-space outside the document element."
    private const val DECLARED_AGAIN = "The XML has an XML declaration that is not at its start."
    private const val MARKUP = "The XML has markup that is not well formed."
    private const val DOCTYPE = "A document type declaration is not supported."

    private class Diagnosed(
        val error: DecodeException,
    ) : Exception(null, null, false, false)

    private fun fail(
        what: String,
        offset: Int,
    ): Nothing = throw Diagnosed(DecodeException(what, offset))

    /**
     * What is wrong with `data`, XML that a reader refused, and where: the first thing in it that
     * XML does not allow, at the `<` of the tag or the markup, the `&` of the reference or the
     * character it is, or at the end of `data` if it ends too soon. `null` if it finds nothing
     * wrong.
     *
     * The readers of the runtimes refuse the same XML, but each tells it in its own words and at
     * its own place, so the runtimes for Rust, Python and the JVM each look at it this same way to
     * tell why. It reads only as much as XER needs, without the document type declaration, which is
     * refused, and with names of any characters that are not ASCII. `data` is UTF-8.
     */
    internal fun diagnose(data: ByteArray): DecodeException? =
        try {
            diagnoseOrFail(data)

            null
        } catch (diagnosed: Diagnosed) {
            diagnosed.error
        }

    private fun startsWith(
        data: ByteArray,
        at: Int,
        what: String,
    ): Boolean {
        if (at < 0 || at + what.length > data.size) return false

        for (index in what.indices) {
            if (data[at + index].toInt() != what[index].code) return false
        }

        return true
    }

    private fun byteAt(
        data: ByteArray,
        at: Int,
    ): Int = if (at in data.indices) data[at].toInt() and 0xff else -1

    /** The character at `at` of UTF-8, and how many bytes it is. */
    private fun charAt(
        data: ByteArray,
        at: Int,
    ): Pair<Int, Int> {
        val first = data[at].toInt() and 0xff

        return when {
            first < 0x80 -> first to 1
            first < 0xe0 -> ((first and 0x1f) shl 6 or (data[at + 1].toInt() and 0x3f)) to 2
            first < 0xf0 -> ((first and 0x0f) shl 12 or ((data[at + 1].toInt() and 0x3f) shl 6) or (data[at + 2].toInt() and 0x3f)) to 3
            else ->
                (
                    (first and 0x07) shl 18 or ((data[at + 1].toInt() and 0x3f) shl 12) or ((data[at + 2].toInt() and 0x3f) shl 6) or
                        (data[at + 3].toInt() and 0x3f)
                ) to 4
        }
    }

    private fun isSpaceByte(byte: Int): Boolean = byte == ' '.code || byte == '\t'.code || byte == '\r'.code || byte == '\n'.code

    private fun nameStarts(byte: Int): Boolean = byte in 'a'.code..'z'.code || byte in 'A'.code..'Z'.code || byte == '_'.code || byte == ':'.code || byte >= 0x80

    /** The offset after the name of XML at `at`, `at` if there is none, as the reader of Rust takes it. */
    private fun xmlName(
        data: ByteArray,
        at: Int,
    ): Int {
        if (!nameStarts(byteAt(data, at))) return at

        var end = at

        while (true) {
            val byte = byteAt(data, end)

            if (byte < 0 || !(nameStarts(byte) || byte in '0'.code..'9'.code || byte == '-'.code || byte == '.'.code)) return end

            end += 1
        }
    }

    private fun sameBytes(
        data: ByteArray,
        from: Int,
        to: Int,
        otherFrom: Int,
        otherTo: Int,
    ): Boolean = to - from == otherTo - otherFrom && (0 until to - from).all { data[from + it] == data[otherFrom + it] }

    private fun skipSpace(
        data: ByteArray,
        from: Int,
    ): Int {
        var at = from

        while (isSpaceByte(byteAt(data, at))) at += 1

        return at
    }

    /** Where `what` is first in `data` from `from`, -1 if it is not. */
    private fun find(
        data: ByteArray,
        from: Int,
        what: String,
    ): Int {
        var at = maxOf(from, 0)

        while (at + what.length <= data.size) {
            if (startsWith(data, at, what)) return at

            at += 1
        }

        return -1
    }

    /** Where the first character of `data[from until to]` that XML does not allow is, -1 if there is none. */
    private fun badCharacter(
        data: ByteArray,
        from: Int,
        to: Int,
    ): Int {
        var at = from

        while (at < to) {
            val (code, length) = charAt(data, at)

            if (!isXmlChar(code)) return at

            at += length
        }

        return -1
    }

    private fun diagnoseOrFail(data: ByteArray) {
        val end = data.size
        val start = if (startsWith(data, 0, "\u00ef\u00bb\u00bf")) 3 else 0
        var at = start
        // The names of the elements that are open, as where they are.
        val open = ArrayList<IntArray>()
        var rooted = false

        while (true) {
            if (at >= end) {
                if (rooted && open.isEmpty()) return

                fail(ENDS, end)
            }

            val byte = data[at].toInt() and 0xff

            if (byte == '&'.code) {
                if (open.isEmpty()) fail(OUTSIDE, at)

                at = diagnoseReference(data, at)
            } else if (byte != '<'.code) {
                val (code, length) = charAt(data, at)

                if (!isXmlChar(code)) fail(CHARACTER, at)

                if (open.isEmpty() && !isSpaceByte(code)) fail(OUTSIDE, at)

                if (startsWith(data, at, "]]>")) fail(MARKUP, at)

                at += length
            } else if (startsWith(data, at, "<?")) {
                val after = xmlName(data, at + 2)
                val close = find(data, at + 2, "?>")

                if (close < 0) fail(ENDS, end)

                if (after == at + 2 || (after < close && !isSpaceByte(byteAt(data, after)))) fail(MARKUP, at)

                if (after - (at + 2) == 3 && String(data, at + 2, 3, Charsets.ISO_8859_1).equals("xml", ignoreCase = true) && at != start) {
                    fail(DECLARED_AGAIN, at)
                }

                val bad = badCharacter(data, after, close)

                if (bad >= 0) fail(CHARACTER, bad)

                at = close + 2
            } else if (startsWith(data, at, "<!--")) {
                // A comment has no -- but the one it ends with.
                val dashes = find(data, at + 4, "--")

                if (dashes < 0) fail(ENDS, end)

                when (byteAt(data, dashes + 2)) {
                    -1 -> fail(ENDS, end)
                    '>'.code -> {}
                    else -> fail(MARKUP, at)
                }

                val bad = badCharacter(data, at + 4, dashes)

                if (bad >= 0) fail(CHARACTER, bad)

                at = dashes + 3
            } else if (startsWith(data, at, "<![CDATA[")) {
                if (open.isEmpty()) fail(OUTSIDE, at)

                val close = find(data, at + 9, "]]>")

                if (close < 0) fail(ENDS, end)

                val bad = badCharacter(data, at + 9, close)

                if (bad >= 0) fail(CHARACTER, bad)

                at = close + 3
            } else if (startsWith(data, at, "<!DOCTYPE")) {
                fail(DOCTYPE, at)
            } else if (startsWith(data, at, "<!")) {
                // Of which the XML ends before it can be told.
                val rest = String(data, at, end - at, Charsets.ISO_8859_1)
                val cut = listOf("<!--", "<![CDATA[", "<!DOCTYPE").any { it.startsWith(rest) }

                if (cut) fail(ENDS, end) else fail(MARKUP, at)
            } else if (startsWith(data, at, "</")) {
                val after = xmlName(data, at + 2)
                val name = intArrayOf(at + 2, after)
                val spaced = skipSpace(data, after)

                when (byteAt(data, spaced)) {
                    -1 -> fail(ENDS, end)
                    '>'.code if after > at + 2 -> {}
                    else -> fail(TAG, at)
                }

                val last = open.lastOrNull()

                if (last == null || !sameBytes(data, last[0], last[1], name[0], name[1])) fail(END_TAG, at)

                open.removeAt(open.size - 1)
                at = spaced + 1
            } else {
                if (rooted && open.isEmpty()) fail(OUTSIDE, at)

                // The name, where the start tag ends, and whether the element is empty.
                val (name, after, empty) = diagnoseStartTag(data, at)

                if (!empty) open.add(name)

                rooted = true
                at = after
            }
        }
    }

    /** The name, the offset after the start tag at `at` and whether the element is empty, or the error of the tag. */
    private fun diagnoseStartTag(
        data: ByteArray,
        at: Int,
    ): Triple<IntArray, Int, Boolean> {
        val end = data.size
        var after = xmlName(data, at + 1)
        val name = intArrayOf(at + 1, after)
        val attributes = ArrayList<IntArray>()

        if (after == at + 1) {
            if (after >= end) fail(ENDS, end) else fail(TAG, at)
        }

        while (true) {
            val spaced = skipSpace(data, after)

            when (byteAt(data, spaced)) {
                -1 -> fail(ENDS, end)
                '>'.code -> return Triple(name, spaced + 1, false)
                '/'.code ->
                    when (byteAt(data, spaced + 1)) {
                        -1 -> fail(ENDS, end)
                        '>'.code -> return Triple(name, spaced + 2, true)
                        else -> fail(TAG, at)
                    }
                // An attribute is after white-space.
                else -> if (spaced == after) fail(TAG, at)
            }

            val next = xmlName(data, spaced)

            if (next == spaced || attributes.any { sameBytes(data, it[0], it[1], spaced, next) }) fail(TAG, at)

            attributes.add(intArrayOf(spaced, next))

            val equals = skipSpace(data, next)

            when (byteAt(data, equals)) {
                -1 -> fail(ENDS, end)
                '='.code -> {}
                else -> fail(TAG, at)
            }

            val open = skipSpace(data, equals + 1)
            val quote =
                when (val byte = byteAt(data, open)) {
                    -1 -> fail(ENDS, end)
                    '"'.code, '\''.code -> byte
                    else -> fail(TAG, at)
                }
            var close = open + 1

            while (close < end && data[close].toInt() != quote) close += 1

            if (close >= end) fail(ENDS, end)

            // The value has no <, and its references and characters are of XML.
            var inside = open + 1

            while (inside < close) {
                when (data[inside].toInt()) {
                    '<'.code -> fail(TAG, at)
                    '&'.code -> inside = diagnoseReference(data, inside)
                    else -> {
                        val (code, length) = charAt(data, inside)

                        if (!isXmlChar(code)) fail(CHARACTER, inside)

                        inside += length
                    }
                }
            }

            after = close + 1
        }
    }

    /** The offset after the reference at `at`, or its error: one of the five names XML has, or the number of a character it has, then `;`. */
    private fun diagnoseReference(
        data: ByteArray,
        at: Int,
    ): Int {
        val end = data.size

        if (byteAt(data, at + 1) == '#'.code) {
            val hex = byteAt(data, at + 2) == 'x'.code
            val first = at + 2 + (if (hex) 1 else 0)
            var after = first

            while (true) {
                val byte = byteAt(data, after)
                val digit = if (hex) Character.digit(byte, 16) >= 0 && byte < 0x80 else byte in '0'.code..'9'.code

                if (byte < 0 || !digit) break

                after += 1
            }

            when (byteAt(data, after)) {
                -1 -> fail(ENDS, end)
                ';'.code if after > first -> {
                    val code = String(data, first, after - first, Charsets.ISO_8859_1).toIntOrNull(if (hex) 16 else 10)

                    if (code != null && isXmlChar(code)) return after + 1

                    fail(REFERENCE, at)
                }
                else -> fail(REFERENCE, at)
            }
        }

        val after = xmlName(data, at + 1)

        when (byteAt(data, after)) {
            -1 -> fail(ENDS, end)
            ';'.code if String(data, at + 1, after - at - 1, Charsets.ISO_8859_1) in setOf("lt", "gt", "amp", "quot", "apos") -> return after + 1
            else -> fail(REFERENCE, at)
        }
    }

    private fun writeText(
        out: StringBuilder,
        text: String,
    ) {
        var index = 0

        while (index < text.length) {
            val code = text.codePointAt(index)

            index += Character.charCount(code)

            when {
                code == '&'.code -> out.append("&amp;")
                code == '<'.code -> out.append("&lt;")
                code == '>'.code -> out.append("&gt;")
                // Written as it is, a reader would make it a line feed.
                code == '\r'.code -> out.append("&#13;")
                // The control characters XML does not have (X.680 12.15.5).
                code < 0x20 && code != '\t'.code && code != '\n'.code -> out.append('<').append(CONTROLS[code]).append("/>")
                code < 0x80 -> out.append(code.toChar())
                code in 0xd800..0xdfff -> encodeError("A lone surrogate is no character.")
                else -> out.append("&#").append(code).append(';')
            }
        }
    }

    /** Writes `element` as `ElementTree.tostring` of Python does, in ASCII. */
    fun write(
        element: XmlElement,
        out: StringBuilder,
    ) {
        out.append('<').append(element.name)

        if (element.text.isNullOrEmpty() && element.children.isEmpty()) {
            out.append(" />")

            return
        }

        out.append('>')
        element.text?.let { writeText(out, it) }
        element.children.forEach { write(it, out) }
        out.append("</").append(element.name).append('>')
    }

    /**
     * Writes `element` as [write] does, with `indent` spaces for each level, as
     * the runtime for Python does: each child on a line of its own, and a line
     * feed after the root if it has children.
     */
    fun writeIndented(
        element: XmlElement,
        out: StringBuilder,
        indent: Int,
    ) {
        fun level(
            element: XmlElement,
            level: Int,
        ) {
            if (element.children.isEmpty()) {
                write(element, out)

                return
            }

            out.append('<').append(element.name).append('>')
            element.text?.takeIf { it.isNotBlank() }?.let { writeText(out, it) }

            for (child in element.children) {
                out.append('\n')
                repeat((level + 1) * indent) { out.append(' ') }
                level(child, level + 1)
            }

            out.append('\n')
            repeat(level * indent) { out.append(' ') }
            out.append("</").append(element.name).append('>')
        }

        level(element, 0)

        if (element.children.isNotEmpty()) out.append('\n')
    }
}

/** A document that was read: its element, and where its chars are in bytes. */
internal class XmlDocument(
    val root: XmlElement,
    private val offsets: XmlText.Offsets,
) {
    /** The offset in bytes of the document of the char offset `at` of an element. */
    fun bytes(at: Int): Int = offsets.of(at.toLong())
}

/** If `c` is white-space in Unicode (`White_Space`), as `str::trim` of Rust has it. */
private fun isUnicodeSpace(c: Char): Boolean =
    c in '\u0009'..'\u000d' || c == ' ' || c == '\u0085' || c == ' ' || c == ' ' || c in ' '..' ' ||
        c == ' ' || c == ' ' || c == ' ' || c == ' ' || c == '　'

/** Whether `c` is white-space in XML. */
private fun isXmlSpace(c: Char): Boolean = c == ' ' || c == '\t' || c == '\n' || c == '\r'

/** Whether `text` is nothing but white-space in XML. */
private fun isBlank(text: String?): Boolean = text.orEmpty().all(::isXmlSpace)

/**
 * If the text is an XER real number: a `realnumber` (X.680 12.9), after a `-` or not (X.680 21.6),
 * of which the first digit is 0 only if it is its only digit or is before a point and a fraction
 * that is not all 0, and of which the exponent has no 0 before its first digit (X.693 9.2.4). If
 * `lenient`, any digits, as XER was written with, as `0.0E0`.
 */
internal fun isXmlReal(
    text: String,
    lenient: Boolean = false,
): Boolean {
    val start = if (text.startsWith('-')) 1 else 0
    var at = start

    fun digits(): Int {
        val from = at

        while (at < text.length && text[at] in '0'..'9') at += 1

        return at - from
    }

    val whole = digits()

    if (whole == 0) return false

    var fraction = ""

    if (at < text.length && text[at] == '.') {
        at += 1

        val from = at

        digits()
        fraction = text.substring(from, at)
    }

    var exponent: String? = null

    if (at < text.length && (text[at] == 'e' || text[at] == 'E')) {
        at += 1

        if (at < text.length && (text[at] == '-' || text[at] == '+')) at += 1

        val from = at

        if (digits() == 0 || at != text.length) return false

        exponent = text.substring(from, at)
    }

    if (at != text.length) return false

    return lenient ||
        (
            (text[start] != '0' || (whole == 1 && fraction.any { it != '0' }) || (whole == 1 && fraction.isEmpty() && exponent == null)) &&
                (exponent == null || exponent.length == 1 || exponent[0] != '0')
        )
}

private const val TOO_LARGE_FOR_REAL = "The number is too large for a REAL, a float of 64 bits here."

/**
 * The REAL of an XER real number, which has to be one a double holds: a number
 * too large is not infinite, and one not 0 is not 0. A `-` before the number is
 * that of minus zero too (X.680 21.8).
 */
private fun xmlRealValue(
    text: String,
    lenient: Boolean,
    at: Int,
): Double {
    if (!isXmlReal(text, lenient)) decodeError("Expected a real.", at)

    val value = text.toDouble()

    return when {
        value.isInfinite() -> decodeError(TOO_LARGE_FOR_REAL, at)
        value == 0.0 && text.substringBefore('e').substringBefore('E').any { it in '1'..'9' } ->
            decodeError("The number is not 0 and too close to 0 for a REAL, a float of 64 bits here.", at)
        else -> value
    }
}

/**
 * If `text` is an `XMLSignedNumber` (X.693 8.3.6): a `number`, with no zero
 * before its first digit (X.680 12.8), after a `-` or not, but `-0` (X.680
 * 19.9, 19.13).
 */
private fun isXmlInteger(text: String): Boolean {
    val digits = text.removePrefix("-")

    return digits.isNotEmpty() && digits.all { it in '0'..'9' } && (digits.length == 1 || digits[0] != '0') && text != "-0"
}

/**
 * That `element` has no text but white-space, before, between and after its
 * elements, as a value of elements has (X.680 16.2, X.693 8.3.4).
 */
private fun onlyElements(element: XmlElement) {
    if (!isBlank(element.text) || !element.children.all { isBlank(it.tail) }) decodeError("Expected elements, not text.", element.at)
}

/** That `element` is empty, as an element of a value that is its name, or an error of the element at `at`. */
private fun empty(
    element: XmlElement,
    what: String,
    at: Int = element.at,
) {
    if (!element.isEmpty) decodeError(what, at)
}

/**
 * A finite REAL as XER writes it: 0 as `0` and minus zero as `-0` (X.680 21.6,
 * X.693 9.2.1), the digits of JER then `E0` if it is less than 10 away from 0
 * and JER writes it with no `e`, and else the fewest digits that read back,
 * with one before the `.` and one after it at least, then `E` and the exponent.
 */
internal fun xmlReal(value: Double): String {
    val repr = floatRepr(value)

    if (value == 0.0) return if (1.0 / value < 0) "-0" else "0"

    if (Math.abs(value) < 10.0 && 'e' !in repr) return repr + "E0"

    val (digits, exponent) = shortestDigits(value)
    val sign = if (value < 0) "-" else ""
    val mantissa = digits.substring(0, 1) + "." + (if (digits.length > 1) digits.substring(1) else "0")

    return "${sign}${mantissa}E$exponent"
}

internal class Xer(
    private val types: Types,
) {
    fun encode(
        id: Int,
        value: Value,
        indent: Int? = null,
    ): ByteArray {
        val element = encode(id, nameOf(id), value, 0)
        val out = StringBuilder()

        if (indent == null) XmlText.write(element, out) else XmlText.writeIndented(element, out, indent)

        return out.toString().toByteArray(Charsets.US_ASCII)
    }

    /**
     * Decodes `data` as the type `id`.
     *
     * What is not of the type is an error: an element a SEQUENCE or a SET does
     * not have, but one of an addition of a later version if it has an
     * extension marker (X.693 8.6), or one it has out of order or twice, an
     * alternative of a CHOICE after the first, text where there are elements,
     * an element where there is text, and a REAL that a double does not hold.
     * Told to be lenient, a decoder leaves out the elements a SEQUENCE or a SET
     * does not have, and attributes, namespaces, comments and processing
     * instructions.
     *
     * The offset of an error is in bytes: what the XML has that XML or XER does
     * not, where it begins, as [XmlText.parse] tells; the `<` of the start tag of
     * an element that is not one of the type, is given twice or out of order;
     * that of the element a member is not found in; and else that of the element
     * of the value that is wrong.
     */
    fun decode(
        id: Int,
        data: ByteArray,
    ): Value {
        val document = XmlText.parse(data, types.lenient)
        val root = document.root

        // The offsets of the elements, and so of the errors of their values, are in chars, which
        // are counted in bytes only for an error.
        try {
            // The document element is named after the type (X.693 8.3.1).
            if (root.name != nameOf(id).replace(' ', '_')) error("The document element is not named as the type is.", root)

            return decode(id, root, 0)
        } catch (error: DecodeException) {
            throw error.at(document.bytes(error.offset))
        }
    }

    /**
     * The name of the elements of the items of a SEQUENCE OF or a SET OF: a NULL is named as its
     * type, whatever name the items are given, as its value is empty (X.680 26.4, 26.9, 26.10,
     * Table 5), and any other as they are given.
     */
    private fun itemName(
        kind: Kind,
        item: Int,
    ): String =
        when {
            types.kind(item) is Kind.Null -> (kind as? Kind.SequenceOf)?.itemTypeName ?: (kind as Kind.SetOf).itemTypeName
            else -> (kind as? Kind.SequenceOf)?.elementName ?: (kind as Kind.SetOf).elementName
        }

    /** The name a type is given at the top, that of its definition. */
    private fun nameOf(id: Int): String =
        types.modules
            .asSequence()
            .flatMap { it.second }
            .firstOrNull { it.second == id }
            ?.first ?: ""

    private fun enumerationName(
        kind: Kind.Enumerated,
        value: Value,
    ): String =
        when {
            value is Value.Text && !types.numericEnums -> kind.items.firstOrNull { it.first == value.value }?.first
            value is Value.Integer && types.numericEnums -> kind.items.firstOrNull { BigInteger.valueOf(it.second) == value.value }?.first
            else -> null
        } ?: encodeError("Expected an enumeration value.")

    private fun integerText(value: BigInteger): String {
        val text = value.toString()

        if (text.length > MAX_DIGITS + 1) encodeError("The integer has too many digits.")

        return text
    }

    private fun alternative(
        kind: Kind.Choice,
        value: Value,
    ): Pair<MemberInfo, Value> {
        if (value !is Value.Choice) encodeError("Expected data of type tuple(str, object).")

        val member = kind.members.named(value.name) ?: encodeError("Expected a name of an alternative of the CHOICE.")

        return member to value.value
    }

    /**
     * The element of a value that is an item of a SEQUENCE OF or a SET OF: a
     * BOOLEAN, an ENUMERATED and a CHOICE are not in an element of their own
     * then (X.693 9.3.6).
     */
    private fun encodeOf(
        id: Int,
        name: String,
        value: Value,
        depth: Int,
    ): XmlElement =
        when (val kind = types.kind(id)) {
            is Kind.Boolean -> XmlElement.of(if ((value as? Value.Boolean ?: encodeError("Expected data of type bool.")).value) "true" else "false")
            is Kind.Enumerated -> XmlElement.of(enumerationName(kind, value))
            is Kind.Choice -> {
                val (member, inner) = alternative(kind, value)

                inMember(member.name) { encode(member.type, member.name, inner, depth + 1) }
            }
            else -> encode(id, name, value, depth)
        }

    private fun encode(
        id: Int,
        name: String,
        value: Value,
        depth: Int,
    ): XmlElement {
        if (depth > MAX_DEPTH) encodeError("The value is nested too deeply.")

        val element = XmlElement.of(name)

        when (val kind = types.kind(id)) {
            is Kind.Ref -> encodeError("The type has no contents of its own.")
            is Kind.Boolean ->
                element.children.add(XmlElement.of(if ((value as? Value.Boolean ?: encodeError("Expected data of type bool.")).value) "true" else "false"))
            is Kind.Integer ->
                element.text =
                    when (value) {
                        is Value.Text -> (kind.number(value.value) ?: encodeError("Expected an integer or a named number.")).toString()
                        is Value.Integer -> integerText(value.value)
                        else -> encodeError("Expected data of type int or str.")
                    }
            is Kind.Real -> {
                val number =
                    when (value) {
                        is Value.Real -> value.value
                        is Value.Integer -> Ber.realOfInteger(value.value)
                        else -> encodeError("Expected data of type float or int.")
                    }

                // The special values are empty elements (X.680 21.9).
                when {
                    number.isNaN() -> element.children.add(XmlElement.of("NOT-A-NUMBER"))
                    number == Double.POSITIVE_INFINITY -> element.children.add(XmlElement.of("PLUS-INFINITY"))
                    number == Double.NEGATIVE_INFINITY -> element.children.add(XmlElement.of("MINUS-INFINITY"))
                    else -> element.text = xmlReal(number)
                }
            }
            is Kind.Null -> if (value != Value.Null) encodeError("Expected None.")
            is Kind.BitString -> {
                if (value !is Value.Bits) encodeError("Expected data of type tuple(bytes, int).")

                if (value.length < 0 || value.bytes.size.toLong() * 8 < value.length) encodeError("Expected more bits of data.")

                if (value.length > 0) {
                    val bits = StringBuilder(value.length)

                    for (bit in 0 until value.length) {
                        bits.append(if (value.bytes[bit / 8].toInt() and (0x80 ushr (bit % 8)) != 0) '1' else '0')
                    }

                    element.text = bits.toString()
                }
            }
            is Kind.OctetString -> {
                val bytes = (value as? Value.Bytes ?: encodeError("Expected data of type bytes or bytearray.")).value

                if (bytes.isNotEmpty()) element.text = hexUpper(bytes)
            }
            is Kind.ObjectIdentifier ->
                return XmlElement.of(name, (value as? Value.ObjectIdentifier ?: encodeError("Expected an OBJECT IDENTIFIER.")).toString())
            is Kind.Str -> return XmlElement.of(name, (value as? Value.Text ?: encodeError("Expected data of type str.")).value)
            is Kind.Enumerated -> element.children.add(XmlElement.of(enumerationName(kind, value)))
            is Kind.Sequence, is Kind.Set, is Kind.External, is Kind.CharacterString -> {
                if (value !is Value.Map) encodeError("Expected data of type dict.")

                // The members of a SEQUENCE in the order they are defined in (X.680
                // 25.20), the additions before the root members after them; those of
                // a SET in any (X.680 27.9).
                val mapMembers = kind.mapMembers!!
                val members = if (kind is Kind.Set) mapMembers.all else mapMembers.defined
                val missing = mapMembers.missing { value.members.containsKey(it.name) }

                for (member in members) {
                    val found = value.members[member.name]

                    if (found == null) {
                        if (missing[mapMembers.all.indexOfFirst { it === member }] != Missing.ERROR) continue

                        encodeError("A member is not found in the SEQUENCE or SET.")
                    }

                    val type = memberType(member, value.members) ?: encodeError("Bad AnyDefinedBy choice.")

                    element.children.add(inMember(member.name) { encode(type, member.name, found, depth + 1) })
                }
            }
            is Kind.SequenceOf, is Kind.SetOf -> {
                if (value !is Value.List) encodeError("Expected data of type list.")

                val item = (kind as? Kind.SequenceOf)?.element ?: (kind as Kind.SetOf).element
                val itemName = itemName(kind, item)

                value.items.forEachIndexed { index, entry ->
                    element.children.add(inElement(index) { encodeOf(item, itemName, entry, depth + 1) })
                }
            }
            is Kind.Utc -> element.text = utcTimeToString(value as? Value.DateTime ?: encodeError("Expected data of type datetime.datetime."), false, seconds = true)
            is Kind.Generalized ->
                element.text = generalizedTimeToString(value as? Value.DateTime ?: encodeError("Expected data of type datetime.datetime."), false, seconds = true)
            is Kind.Date -> element.text = Iso.dateToString((value as? Value.Date ?: encodeError("Expected data of type datetime.date.")).date)
            is Kind.TimeOfDay -> {
                val time = value as? Value.Time ?: encodeError("Expected data of type datetime.time.")

                element.text = Iso.timeToString(time.time, time.offsetMinutes)
            }
            is Kind.DateTime -> element.text = Iso.dateTimeToString(value as? Value.DateTime ?: encodeError("Expected data of type datetime.datetime."))
            is Kind.Duration -> {
                val text = (value as? Value.Text ?: encodeError("Expected data of type str.")).value

                validateDuration(text)
                element.text = durationToCanonical(text)
            }
            is Kind.Choice -> {
                val (member, inner) = alternative(kind, value)

                element.children.add(inMember(member.name) { encode(member.type, member.name, inner, depth + 1) })
            }
            // The value of the type it is (X.693 8.5), which only an ANY
            // DEFINED BY with choices tells, as a member.
            is Kind.Any, is Kind.AnyDefinedBy, is Kind.OpenType -> unsupported("XER needs the type of the value of an ANY or an open type.")
        }

        return element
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

    /** An error of `element`, at the `<` of its start tag. */
    private fun error(
        what: String,
        element: XmlElement,
    ): Nothing = decodeError(what, element.at)

    private inline fun <T> time(
        element: XmlElement,
        block: () -> T,
    ): T =
        try {
            block()
        } catch (_: ValueException) {
            error("Expected a date or a time.", element)
        }

    /** The text of `element`, which has no elements in it. */
    private fun text(element: XmlElement): String {
        if (element.children.isNotEmpty()) error("Expected text, not elements.", element)

        return element.text ?: error("Expected text in the XML element.", element)
    }

    /** The text of `element`, which has no elements in it, or nothing. */
    private fun textOrNothing(element: XmlElement): String {
        if (element.children.isNotEmpty()) error("Expected text, not elements.", element)

        return element.text.orEmpty()
    }

    /** A BOOLEAN, `<true/>` or `<false/>` (X.680 18.3): an empty element and nothing else, in `outer`. */
    private fun boolean(
        element: XmlElement,
        outer: XmlElement,
    ): Value.Boolean =
        if ((element.name == "true" || element.name == "false") && element.isEmpty) {
            Value.Boolean(element.name == "true")
        } else {
            error("Expected <true/> or <false/>.", outer)
        }

    private fun enumerationValue(item: Pair<String, Long>): Value = if (types.numericEnums) Value.Integer(item.second) else Value.Text(item.first)

    /** The text of a character string, in which a control character is an empty element, as `<bel/>` (X.680 12.15.5). */
    private fun string(element: XmlElement): String {
        val text = StringBuilder(element.text.orEmpty())

        for (child in element.children) {
            val control = XmlText.control(child.name)?.takeIf { child.isEmpty } ?: error("Expected text in the XML element.", element)

            text.append(control).append(child.tail.orEmpty())
        }

        return text.toString()
    }

    /**
     * Decodes an item of a SEQUENCE OF or a SET OF, named `name` but for a
     * BOOLEAN, an ENUMERATED and a CHOICE, which are their value (X.680 26.5,
     * Table 5).
     */
    private fun decodeOf(
        id: Int,
        name: String,
        element: XmlElement,
        depth: Int,
    ): Value =
        when (val kind = types.kind(id)) {
            is Kind.Boolean -> boolean(element, element)
            is Kind.Enumerated -> {
                empty(element, "Expected an enumeration value.")

                val found = kind.items.firstOrNull { it.first == element.name }

                when {
                    found != null -> enumerationValue(found)
                    kind.additions != null -> Value.Null
                    else -> error("Expected an enumeration value.", element)
                }
            }
            is Kind.Choice -> {
                val member = kind.members.named(element.name)

                when {
                    member != null -> Value.Choice(member.name, inMember(member.name) { decode(member.type, element, depth + 1) })
                    // An element named as the items are, with that of the alternative in it, as
                    // the Python runtime wrote an item of a recursive type before, if lenient.
                    types.lenient && element.name == name.replace(' ', '_') -> decode(id, element, depth)
                    kind.members.additions != null -> Value.Choice("", Value.Null)
                    else -> error("Expected a name of an alternative of the CHOICE.", element)
                }
            }
            else -> {
                if (element.name != name.replace(' ', '_')) error("Expected an element named as the items of the type are.", element)

                decode(id, element, depth)
            }
        }

    /**
     * The members of a SEQUENCE or a SET: an element for each one that is there,
     * those of a SEQUENCE in the order they are defined in (X.680 25.20), those of
     * a SET in any (X.680 27.9). An element the type does not have is an addition
     * of a later version if the type has an extension marker, which is left out
     * (X.693 8.6.2, X.680 7.1): in a SEQUENCE, after the root members before the
     * additions and before those after them. It is an error otherwise, but to a
     * lenient decoder, which leaves it out too.
     */
    private fun decodeMembers(
        members: Members,
        set: Boolean,
        element: XmlElement,
        depth: Int,
    ): Value {
        onlyElements(element)

        val defined = members.defined
        // Where the root members after the additions begin.
        val after = defined.size - members.rootAfterAdditions
        val found = arrayOfNulls<XmlElement>(defined.size)
        // Where the next member of a SEQUENCE may be.
        var next = 0

        for (child in element.children) {
            val index = defined.indexOfFirst { it.name == child.name }

            when {
                index >= 0 -> {
                    if (found[index] != null) inMember(child.name) { error("The member is given more than once.", child) }

                    if (!set && index < next) inMember(child.name) { error("The member is out of the order of the SEQUENCE.", child) }

                    found[index] = child
                    next = index + 1
                }
                types.lenient -> {}
                members.additions != null && (set || next <= after) -> next = maxOf(next, after)
                else -> inMember(child.name) { error("The type has no member of this name.", child) }
            }
        }

        val map = LinkedHashMap<String, Value>()
        val foundOf = { member: MemberInfo -> found[defined.indexOfFirst { it === member }] }
        val missing = members.missing { foundOf(it) != null }

        // In the order of the members the runtime has, in which the member an ANY
        // DEFINED BY is defined by is before it.
        for ((index, member) in members.all.withIndex()) {
            val inner = foundOf(member)

            if (inner != null) {
                val type = memberType(member, map) ?: error("Bad AnyDefinedBy choice.", inner)

                map[member.name] = inMember(member.name) { decode(type, inner, depth + 1) }
            } else {
                when (missing[index]) {
                    Missing.ABSENT -> {}
                    Missing.DEFAULT -> map[member.name] = member.default!!
                    // Where the element is that it is not found in.
                    Missing.ERROR -> inMember(member.name) { error("A member is not found in the element.", element) }
                }
            }
        }

        return Value.Map(map)
    }

    private fun decode(
        id: Int,
        element: XmlElement,
        depth: Int,
    ): Value {
        fun error(what: String): Nothing = decodeError(what, element.at)

        if (depth > MAX_DEPTH) error("The data is nested too deeply.")

        return when (val kind = types.kind(id)) {
            is Kind.Ref -> error("The type has no contents of its own.")
            is Kind.Boolean -> {
                val value = element.children.singleOrNull()

                if (value == null || !isBlank(element.text) || !isBlank(value.tail)) error("Expected <true/> or <false/>.")

                boolean(value, element)
            }
            // Space around it is white-space of XML only (X.693 8.3.4).
            is Kind.Integer -> {
                val text = text(element).trim(::isXmlSpace)

                if (!isXmlInteger(text) || text.removePrefix("-").length > MAX_DIGITS) error("Expected an integer.")

                Value.Integer(BigInteger(text))
            }
            is Kind.Real -> {
                val special = element.children.singleOrNull()

                when {
                    element.children.isEmpty() -> Value.Real(xmlRealValue(text(element).trim(::isXmlSpace), types.lenient, element.at))
                    // The special values are empty elements (X.693 8.3.8).
                    special != null && isBlank(element.text) && isBlank(special.tail) && special.isEmpty ->
                        Value.Real(
                            when (special.name) {
                                "PLUS-INFINITY" -> Double.POSITIVE_INFINITY
                                "MINUS-INFINITY" -> Double.NEGATIVE_INFINITY
                                "NOT-A-NUMBER" -> Double.NaN
                                else -> error("Expected a real.")
                            },
                        )
                    else -> error("Expected a real.")
                }
            }
            // Nothing, but white-space (X.680 24.3, X.693 8.3.4).
            is Kind.Null -> if (element.children.isEmpty() && isBlank(element.text)) Value.Null else error("Expected nothing in the element of a NULL.")
            // An `xmlbstring` may have space in it (X.680 12.10).
            is Kind.BitString -> {
                val text = textOrNothing(element).filterNot(::isXmlSpace)
                val bytes = ByteArray((text.length + 7) / 8)

                text.forEachIndexed { bit, c ->
                    when (c) {
                        '0' -> {}
                        '1' -> bytes[bit / 8] = (bytes[bit / 8].toInt() or (0x80 ushr (bit % 8))).toByte()
                        else -> error("Expected 0 and 1 in a BIT STRING.")
                    }
                }

                Value.Bits(bytes, text.length)
            }
            // An `xmlhstring` may have space in it (X.680 12.12), and an odd
            // number of digits is ended by a zero (X.680 22.3).
            is Kind.OctetString -> {
                val text = textOrNothing(element).filterNot(::isXmlSpace)

                Value.Bytes(hexDecode(if (text.length % 2 == 1) text + "0" else text) ?: error("Expected hex."))
            }
            is Kind.ObjectIdentifier ->
                try {
                    // White-space may be around a lexical item (X.680 12.1.4, X.693 8.3.4), as
                    // around the numbers of an OBJECT IDENTIFIER (X.680 32.3).
                    Value.ObjectIdentifier.parse(text(element).trim(::isXmlSpace))
                } catch (_: EncodeException) {
                    error("Expected an OBJECT IDENTIFIER.")
                }
            is Kind.Str -> Value.Text(string(element))
            // One empty element, of the item (X.693 8.3.7), which is one of a later
            // version if the type has an extension marker and does not have it
            // (X.693 8.6.4).
            is Kind.Enumerated -> {
                onlyElements(element)

                val inner =
                    when (element.children.size) {
                        0 -> error("Expected an enumeration value.")
                        1 -> element.children[0]
                        else -> error("Expected one enumeration value, not more.")
                    }

                empty(inner, "Expected an enumeration value.", element.at)

                val found = kind.items.firstOrNull { it.first == inner.name }

                when {
                    found != null -> enumerationValue(found)
                    kind.additions != null -> Value.Null
                    else -> error("Expected an enumeration value.")
                }
            }
            is Kind.Sequence, is Kind.Set, is Kind.External, is Kind.CharacterString -> {
                // A CHARACTER STRING never has a data-value-descriptor (X.680 44.5, X.693 8.3.1).
                if (kind is Kind.CharacterString && element.child("data-value-descriptor") != null) {
                    error("A CHARACTER STRING has no data-value-descriptor.")
                }

                decodeMembers(kind.mapMembers!!, kind is Kind.Set, element, depth)
            }
            is Kind.SequenceOf, is Kind.SetOf -> {
                val item = (kind as? Kind.SequenceOf)?.element ?: (kind as Kind.SetOf).element
                val itemName = itemName(kind, item)
                // Named as an item that is a NULL was written before, the name the items are
                // given, which a lenient decoder still reads.
                val oldName = ((kind as? Kind.SequenceOf)?.elementName ?: (kind as Kind.SetOf).elementName).replace(' ', '_')

                onlyElements(element)

                Value.List(
                    element.children.mapIndexed { index, child ->
                        inElement(index) {
                            if (types.lenient && types.kind(item) is Kind.Null && child.name == oldName) {
                                decode(item, child, depth + 1)
                            } else {
                                decodeOf(item, itemName, child, depth + 1)
                            }
                        }
                    },
                )
            }
            is Kind.Utc -> time(element) { utcTimeFromString(text(element), false) }
            is Kind.Generalized -> time(element) { generalizedTimeFromString(text(element), false) }
            // An `xmltstring`, with no white-space around it (X.680 12.1.4, 38.3.2), but
            // not the `xmlcstring` of a UTCTime and a GeneralizedTime, of which it is a
            // character.
            is Kind.Date -> Value.Date(time(element) { Iso.dateFromString(text(element).trim(::isXmlSpace)) })
            is Kind.TimeOfDay -> Value.Time(time(element) { Iso.timeFromString(text(element).trim(::isXmlSpace)) })
            is Kind.DateTime -> Value.DateTime(time(element) { Iso.dateTimeFromString(text(element).trim(::isXmlSpace)) })
            is Kind.Duration -> {
                val text = text(element).trim(::isXmlSpace)

                try {
                    validateDuration(text)
                } catch (_: EncodeException) {
                    error("Invalid DURATION.")
                }

                Value.Text(text)
            }
            // One element, of the alternative (X.680 29.11), which is one of a later
            // version if the type has an extension marker and does not have it
            // (X.693 8.6.3).
            is Kind.Choice -> {
                onlyElements(element)

                val inner =
                    when (element.children.size) {
                        0 -> error("Expected an alternative of the CHOICE.")
                        1 -> element.children[0]
                        else -> error("Expected one alternative of the CHOICE, not more.")
                    }
                val member = kind.members.named(inner.name)

                when {
                    member != null -> Value.Choice(member.name, inMember(member.name) { decode(member.type, inner, depth + 1) })
                    kind.members.additions != null -> Value.Choice("", Value.Null)
                    else -> error("Expected a name of an alternative of the CHOICE.")
                }
            }
            is Kind.Any, is Kind.AnyDefinedBy, is Kind.OpenType -> unsupported("XER needs the type of the value of an ANY or an open type.")
        }
    }
}
