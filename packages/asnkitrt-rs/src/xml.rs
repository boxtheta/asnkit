// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: MIT

//! XML, as far as XER needs it: a tree of elements with the text before
//! their first child, and a writer.
//!
//! The reading is done by `quick-xml`, a reader that takes one event at
//! a time. A document type declaration is refused, so there are no
//! entities to grow and none that are fetched, and how deep elements
//! are and how many events there are is limited. BASIC-XER has no
//! attributes, namespaces, comments, processing instructions or CDATA
//! sections, and no XML declaration but one (X.693 8.1.2, 8.2.1, 8.3.1),
//! so each is an error, but to a lenient reader, which leaves them out,
//! takes the local name of an element as its name and any declaration
//! of XML 1.0 in UTF-8.
//!
//! What is not XML is told by `diagnose()`, which the runtimes for Python
//! and the JVM have too, so that each tells the same of the same XML
//! whatever its reader found.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{Error, Result};

/// How deep elements may be nested.
pub(crate) const MAX_DEPTH: usize = 128;

/// How many events a document may have.
const MAX_EVENTS: usize = 4_000_000;

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Element<'t> {
    /// Borrowed from the document it was read from.
    pub name: Cow<'t, str>,
    /// The offset of the `<` of its start tag in the document it was read
    /// from, 0 in one that is written.
    pub at: usize,
    /// The text before the first child.
    pub text: Option<String>,
    pub children: Vec<Element<'t>>,
    /// The text after the element, before the next one, in the element
    /// it is in.
    pub tail: Option<String>,
}

/// The names of the control characters in an `xmlcstring`, by their
/// code (X.680 12.15.5, Table 3). Tab, line feed and carriage return
/// are written as they are.
const CONTROLS: [&str; 32] = [
    "nul", "soh", "stx", "etx", "eot", "enq", "ack", "bel", "bs", "", "", "vt", "ff", "", "so",
    "si", "dle", "dc1", "dc2", "dc3", "dc4", "nak", "syn", "etb", "can", "em", "sub", "esc", "is4",
    "is3", "is2", "is1",
];

/// The control character an empty element in an `xmlcstring` stands
/// for, as `<bel/>` (X.680 12.15.5).
pub(crate) fn control(name: &str) -> Option<char> {
    CONTROLS
        .iter()
        .position(|candidate| !candidate.is_empty() && *candidate == name)
        .and_then(|code| char::from_u32(code as u32))
}

impl Element<'_> {
    pub fn new(name: &str) -> Element<'static> {
        Element {
            name: Cow::Owned(name.replace(' ', "_")),
            at: 0,
            text: None,
            children: Vec::new(),
            tail: None,
        }
    }

    pub fn with_text(name: &str, text: &str) -> Element<'static> {
        let mut element = Element::new(name);

        if !text.is_empty() {
            element.text = Some(String::from(text));
        }

        element
    }

    pub fn child(&self, name: &str) -> Option<&Element<'_>> {
        self.children.iter().find(|child| child.name == name)
    }
}

fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
}

/// The character a reference is: one of the five names XML has, or a
/// number. Nothing else is, as a document type declaration is refused.
fn reference(name: &str) -> Option<char> {
    let c = match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => name
            .strip_prefix('#')
            .and_then(|number| match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => number.parse().ok(),
            })
            .and_then(char::from_u32),
    };

    c.filter(|c| is_xml_char(*c))
}

/// If `name` is a name of XML (XML 1.0 2.3), of which the characters
/// that are not ASCII are not looked at.
fn is_name(name: &str) -> bool {
    let starts =
        |byte: u8| byte.is_ascii_alphabetic() || matches!(byte, b'_' | b':') || byte >= 0x80;

    match name.as_bytes().split_first() {
        Some((first, rest)) => {
            starts(*first)
                && rest.iter().all(|byte| {
                    starts(*byte) || byte.is_ascii_digit() || matches!(byte, b'-' | b'.')
                })
        }
        None => false,
    }
}

/// The XML declaration of XER (X.693 8.2.1, 8.2.2).
pub(crate) const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}

/// The value of the pseudo-attribute `name` of an XML declaration, if it
/// has it.
fn pseudo_attribute<'t>(declaration: &'t str, name: &str) -> Option<&'t str> {
    let at = declaration.find(name)?;
    let rest = declaration[at + name.len()..].trim_start_matches(is_space);
    let rest = rest.strip_prefix('=')?.trim_start_matches(is_space);
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let rest = &rest[1..];

    rest.find(quote).map(|end| &rest[..end])
}

/// What comes before the document element (X.693 8.2): nothing, or the
/// declaration of XER and white-space, or if `lenient`, a byte order
/// mark, white-space, and any declaration of XML 1.0 in UTF-8. Another
/// version or encoding would be read as another text, and is an error
/// even then. Returns the text after the byte order mark.
///
/// An error is at the start of the document, or at the declaration, after
/// the byte order mark.
pub(crate) fn prolog(whole: &str, lenient: bool) -> Result<&str> {
    let text = match whole.strip_prefix('\u{feff}') {
        Some(_) if !lenient => return Err(Error::decode("XER has no byte order mark.", 0)),
        Some(rest) => rest,
        None => whole,
    };
    let at = whole.len() - text.len();
    let declared = text
        .strip_prefix("<?xml")
        .is_some_and(|rest| rest.starts_with(is_space) || rest.starts_with("?>"));

    if declared {
        let declaration = &text[..text.find("?>").map_or(text.len(), |end| end + 2)];

        if pseudo_attribute(declaration, "version") != Some("1.0") {
            return Err(Error::decode("The document is not of XML 1.0.", at));
        }

        if pseudo_attribute(declaration, "encoding")
            .is_some_and(|encoding| !encoding.eq_ignore_ascii_case("UTF-8"))
        {
            return Err(Error::decode("The document is not in UTF-8.", at));
        }

        if !lenient && !text.starts_with(DECLARATION) {
            return Err(Error::decode(
                "The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
                at,
            ));
        }
    } else if !lenient && text.starts_with(is_space) {
        return Err(Error::decode(
            "XER has white-space before the document element only after the XML declaration.",
            at,
        ));
    }

    Ok(text)
}

/// The error of XML that a reader refused at `at`: what `diagnose()`
/// finds, or else that it is not XML, where the reader found it.
#[cold]
#[inline(never)]
fn malformed<T>(whole: &str, at: usize) -> Result<T> {
    Err(diagnose(whole).unwrap_or(Error::decode("Bad XML.", at)))
}

/// Reads the document in `whole`, leaving out attributes, namespaces,
/// comments, processing instructions, CDATA sections and a declaration
/// that is not that of XER if `lenient`, which are errors otherwise.
///
/// The reader of `quick-xml` takes one event at a time and builds
/// nothing, so how deep elements are is held here, and a document type
/// declaration, which can define entities, is refused. Only the five
/// entities XML has and the references of characters are taken out.
///
/// Each element has the offset of its start tag, and an error the offset
/// of what it is about, in bytes of `whole`: an element, a comment, a
/// processing instruction, a CDATA section or a document type
/// declaration, where it begins; what `diagnose()` finds of XML that is
/// not XML.
pub(crate) fn parse(whole: &str, lenient: bool) -> Result<Element<'_>> {
    use quick_xml::events::Event;

    let text = prolog(whole, lenient)?;
    // The offset of `text` in `whole`, after the byte order mark.
    let base = whole.len() - text.len();
    let mut reader = quick_xml::Reader::from_str(text);
    let mut stack: Vec<Element<'_>> = Vec::new();
    let mut root = None;
    let mut events = 0usize;

    // Text goes to the element that is open, or after its last child.
    // Whether it may be there is told by the caller.
    fn add(stack: &mut [Element<'_>], more: &str) -> bool {
        if !more.chars().all(is_xml_char) {
            return false;
        }

        match stack.last_mut() {
            Some(open) => {
                if !more.is_empty() {
                    let text = match open.children.last_mut() {
                        Some(child) => &mut child.tail,
                        None => &mut open.text,
                    };

                    text.get_or_insert_with(String::new).push_str(more);
                }

                true
            }
            // Between the elements and around the root, only space.
            None => more.trim_matches([' ', '\t', '\r', '\n']).is_empty(),
        }
    }

    loop {
        // Where the event begins.
        let at = base + reader.buffer_position() as usize;

        events += 1;

        if events > MAX_EVENTS {
            return Err(Error::decode("The XML has too many parts.", at));
        }

        let event = match reader.read_event() {
            Ok(event) => event,
            Err(_) => return malformed(whole, base + reader.error_position() as usize),
        };

        match event {
            Event::Start(ref start) | Event::Empty(ref start) => {
                // The reader takes anything up to a space as a name.
                if root.is_some() || !is_name(start.name().as_ref()) {
                    return malformed(whole, at);
                }

                // The attributes have to be well formed, even to be left out,
                // which the reader does not look at all of: the tag is looked
                // at again, as `diagnose()` does, if it has any. A tag that is
                // not well formed is that before it is too deep, as the
                // runtimes for Python and the JVM read it.
                let attributes = !start.attributes_raw().trim_ascii_start().is_empty();

                if attributes && diagnose_start_tag(whole, at).is_err() {
                    return malformed(whole, at);
                }

                if stack.len() >= MAX_DEPTH {
                    return Err(Error::decode("The XML is nested too deeply.", at));
                }

                // A namespace is declared with an attribute.
                if !lenient && attributes {
                    return Err(Error::decode("XER has no attributes.", at));
                }

                if !lenient && start.name().as_ref().contains(':') {
                    return Err(Error::decode("XER has no namespaces.", at));
                }

                // The name, after the `<`, borrowed from the document, and
                // its local part, after the first `:`.
                let name = &whole[at + 1..at + 1 + start.name().as_ref().len()];

                debug_assert_eq!(name, start.name().as_ref());
                let element = Element {
                    name: Cow::Borrowed(name.split_once(':').map_or(name, |(_, local)| local)),
                    at,
                    text: None,
                    children: Vec::new(),
                    tail: None,
                };

                if matches!(event, Event::Empty(_)) {
                    match stack.last_mut() {
                        Some(parent) => parent.children.push(element),
                        None => root = Some(element),
                    }
                } else {
                    stack.push(element);
                }
            }
            Event::End(_) => {
                // The reader has checked that the name is that of the start.
                let Some(done) = stack.pop() else {
                    return malformed(whole, at);
                };

                match stack.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => root = Some(done),
                }
            }
            Event::Text(data) => {
                // Text has no ]]>, looked for only after a ], which is rare.
                let ends_cdata = data.as_bytes().contains(&b']') && data.contains("]]>");

                if ends_cdata || !add(&mut stack, &data.xml10_content()) {
                    return malformed(whole, at);
                }
            }
            Event::CData(data) => {
                if stack.is_empty() || !data.chars().all(is_xml_char) {
                    return malformed(whole, at);
                }

                if !lenient {
                    return Err(Error::decode("XER has no CDATA sections.", at));
                }

                if !add(&mut stack, &data.xml10_content()) {
                    return malformed(whole, at);
                }
            }
            Event::GeneralRef(name) => {
                let mut buffer = [0u8; 4];
                let added =
                    reference(&name).is_some_and(|c| add(&mut stack, c.encode_utf8(&mut buffer)));

                if !added {
                    return malformed(whole, at);
                }
            }
            // It can define entities, which are made as large as they say
            // and read from where they say.
            Event::DocType(_) => {
                return Err(Error::decode(
                    "A document type declaration is not supported.",
                    at,
                ));
            }
            // A comment has no -- but the one it ends with.
            Event::Comment(data)
                if data.contains("--") || data.ends_with('-') || !data.chars().all(is_xml_char) =>
            {
                return malformed(whole, at);
            }
            // The target xml, in any case, is that of the declaration.
            Event::PI(data)
                if !is_name(data.target())
                    || data.target().eq_ignore_ascii_case("xml")
                    || !data.chars().all(is_xml_char) =>
            {
                return malformed(whole, at);
            }
            Event::Comment(_) if !lenient => {
                return Err(Error::decode("XER has no comments.", at));
            }
            Event::PI(_) if !lenient => {
                return Err(Error::decode("XER has no processing instructions.", at));
            }
            // The declaration is only at the start, where it is looked at.
            Event::Decl(_) if events == 1 => {}
            Event::Decl(_) => return malformed(whole, at),
            Event::PI(_) | Event::Comment(_) => {}
            Event::Eof => break,
        }
    }

    match root {
        Some(root) if stack.is_empty() => Ok(root),
        _ => malformed(whole, whole.len()),
    }
}

/// The XML ends before its document element does, or has none.
const ENDS: &str = "The XML ends before the document element is closed.";
const END_TAG: &str = "The XML has an end tag that does not match its start tag.";
const TAG: &str = "The XML has a tag that is not well formed.";
const REFERENCE: &str = "The XML has a reference that is not to a character.";
const CHARACTER: &str = "The XML has a character that XML does not allow.";
const OUTSIDE: &str = "The XML has something other than white-space outside the document element.";
const DECLARED_AGAIN: &str = "The XML has an XML declaration that is not at its start.";
const MARKUP: &str = "The XML has markup that is not well formed.";

/// What is wrong with `whole`, XML that a reader refused, and where: the
/// first thing in it that XML does not allow, at the `<` of the tag or the
/// markup, the `&` of the reference or the character it is, or at the end
/// of `whole` if it ends too soon. Nothing if it finds nothing wrong.
///
/// The readers of the runtimes refuse the same XML, but each tells it in
/// its own words and at its own place, so the runtimes for Rust, Python
/// and the JVM each look at it this same way to tell why. It reads only
/// as much as XER needs, without the document type declaration, which is
/// refused, and with names of any characters that are not ASCII.
pub(crate) fn diagnose(whole: &str) -> Option<Error> {
    let data = whole.as_bytes();
    let end = data.len();
    let start = if whole.starts_with('\u{feff}') { 3 } else { 0 };
    let mut at = start;
    // The names of the elements that are open.
    let mut open: Vec<&[u8]> = Vec::new();
    let mut rooted = false;
    let fail = |what: &'static str, offset: usize| Some(Error::decode(what, offset));

    loop {
        let Some(&byte) = data.get(at) else {
            return if rooted && open.is_empty() {
                None
            } else {
                fail(ENDS, end)
            };
        };
        let rest = &data[at..];

        if byte == b'&' {
            if open.is_empty() {
                return fail(OUTSIDE, at);
            }

            match diagnose_reference(data, at) {
                Ok(after) => at = after,
                Err(error) => return Some(error),
            }
        } else if byte != b'<' {
            let c = whole[at..].chars().next().unwrap_or('\0');

            if !is_xml_char(c) {
                return fail(CHARACTER, at);
            }

            if open.is_empty() && !is_space(c) {
                return fail(OUTSIDE, at);
            }

            if rest.starts_with(b"]]>") {
                return fail(MARKUP, at);
            }

            at += c.len_utf8();
        } else if rest.starts_with(b"<?") {
            let (target, after) = xml_name(data, at + 2);
            let Some(close) = find(data, at + 2, b"?>") else {
                return fail(ENDS, end);
            };

            if target.is_empty() || (after < close && !is_space(char::from(data[after]))) {
                return fail(MARKUP, at);
            }

            if target.eq_ignore_ascii_case(b"xml") && at != start {
                return fail(DECLARED_AGAIN, at);
            }

            if let Some(bad) = bad_character(whole, after, close) {
                return fail(CHARACTER, bad);
            }

            at = close + 2;
        } else if rest.starts_with(b"<!--") {
            // A comment has no -- but the one it ends with.
            let Some(dashes) = find(data, at + 4, b"--") else {
                return fail(ENDS, end);
            };

            match data.get(dashes + 2) {
                None => return fail(ENDS, end),
                Some(b'>') => {}
                Some(_) => return fail(MARKUP, at),
            }

            if let Some(bad) = bad_character(whole, at + 4, dashes) {
                return fail(CHARACTER, bad);
            }

            at = dashes + 3;
        } else if rest.starts_with(b"<![CDATA[") {
            if open.is_empty() {
                return fail(OUTSIDE, at);
            }

            let Some(close) = find(data, at + 9, b"]]>") else {
                return fail(ENDS, end);
            };

            if let Some(bad) = bad_character(whole, at + 9, close) {
                return fail(CHARACTER, bad);
            }

            at = close + 3;
        } else if rest.starts_with(b"<!DOCTYPE") {
            return fail("A document type declaration is not supported.", at);
        } else if rest.starts_with(b"<!") {
            // Of which the XML ends before it can be told.
            let cut = [&b"<!--"[..], b"<![CDATA[", b"<!DOCTYPE"]
                .iter()
                .any(|markup| markup.starts_with(rest));

            return if cut {
                fail(ENDS, end)
            } else {
                fail(MARKUP, at)
            };
        } else if rest.starts_with(b"</") {
            let (name, after) = xml_name(data, at + 2);
            let after = skip_space(data, after);

            match data.get(after) {
                None => return fail(ENDS, end),
                Some(b'>') if !name.is_empty() => {}
                Some(_) => return fail(TAG, at),
            }

            if open.last() != Some(&name) {
                return fail(END_TAG, at);
            }

            open.pop();
            at = after + 1;
        } else {
            if rooted && open.is_empty() {
                return fail(OUTSIDE, at);
            }

            match diagnose_start_tag(whole, at) {
                Ok((name, after, empty)) => {
                    if !empty {
                        open.push(name);
                    }

                    rooted = true;
                    at = after;
                }
                Err(error) => return Some(error),
            }
        }
    }
}

/// The name, whether the element is empty and the offset after the start
/// tag at `at`, or the error of the tag.
fn diagnose_start_tag(whole: &str, at: usize) -> core::result::Result<(&[u8], usize, bool), Error> {
    let data = whole.as_bytes();
    let end = data.len();
    let (name, mut after) = xml_name(data, at + 1);
    let mut attributes: Vec<&[u8]> = Vec::new();

    if name.is_empty() {
        return Err(if after >= end {
            Error::decode(ENDS, end)
        } else {
            Error::decode(TAG, at)
        });
    }

    loop {
        let spaced = skip_space(data, after);

        match data.get(spaced) {
            None => return Err(Error::decode(ENDS, end)),
            Some(b'>') => return Ok((name, spaced + 1, false)),
            Some(b'/') => {
                return match data.get(spaced + 1) {
                    None => Err(Error::decode(ENDS, end)),
                    Some(b'>') => Ok((name, spaced + 2, true)),
                    Some(_) => Err(Error::decode(TAG, at)),
                };
            }
            // An attribute is after white-space.
            Some(_) if spaced == after => return Err(Error::decode(TAG, at)),
            Some(_) => {}
        }

        let (attribute, next) = xml_name(data, spaced);

        if attribute.is_empty() || attributes.contains(&attribute) {
            return Err(Error::decode(TAG, at));
        }

        attributes.push(attribute);

        let next = skip_space(data, next);

        match data.get(next) {
            None => return Err(Error::decode(ENDS, end)),
            Some(b'=') => {}
            Some(_) => return Err(Error::decode(TAG, at)),
        }

        let next = skip_space(data, next + 1);
        let quote = match data.get(next) {
            None => return Err(Error::decode(ENDS, end)),
            Some(&quote @ (b'"' | b'\'')) => quote,
            Some(_) => return Err(Error::decode(TAG, at)),
        };
        let Some(close) = data[next + 1..]
            .iter()
            .position(|byte| *byte == quote)
            .map(|length| next + 1 + length)
        else {
            return Err(Error::decode(ENDS, end));
        };
        // The value has no <, and its references and characters are of XML.
        let mut inside = next + 1;

        while inside < close {
            match data[inside] {
                b'<' => return Err(Error::decode(TAG, at)),
                b'&' => inside = diagnose_reference(data, inside)?,
                _ => {
                    let c = whole[inside..].chars().next().unwrap_or('\0');

                    if !is_xml_char(c) {
                        return Err(Error::decode(CHARACTER, inside));
                    }

                    inside += c.len_utf8();
                }
            }
        }

        after = close + 1;
    }
}

/// The offset after the reference at `at`, or its error: one of the five
/// names XML has, or the number of a character it has, then `;`.
fn diagnose_reference(data: &[u8], at: usize) -> core::result::Result<usize, Error> {
    let end = data.len();
    let bad = Err(Error::decode(REFERENCE, at));

    if data.get(at + 1) == Some(&b'#') {
        let hex = matches!(data.get(at + 2), Some(b'x'));
        let first = at + 2 + usize::from(hex);
        let length = data[first.min(end)..]
            .iter()
            .take_while(|byte| {
                if hex {
                    byte.is_ascii_hexdigit()
                } else {
                    byte.is_ascii_digit()
                }
            })
            .count();
        let after = first + length;

        match data.get(after) {
            None => Err(Error::decode(ENDS, end)),
            Some(b';') if length > 0 => {
                let digits = core::str::from_utf8(&data[first..after]).unwrap_or("");
                let code = u32::from_str_radix(digits, if hex { 16 } else { 10 }).ok();

                match code.and_then(char::from_u32) {
                    Some(c) if is_xml_char(c) => Ok(after + 1),
                    _ => bad,
                }
            }
            Some(_) => bad,
        }
    } else {
        let (name, after) = xml_name(data, at + 1);

        match data.get(after) {
            None => Err(Error::decode(ENDS, end)),
            Some(b';') if matches!(name, b"lt" | b"gt" | b"amp" | b"quot" | b"apos") => {
                Ok(after + 1)
            }
            Some(_) => bad,
        }
    }
}

/// The name of XML at `at`, empty if there is none, and the offset after
/// it, as `is_name()` takes it.
fn xml_name(data: &[u8], at: usize) -> (&[u8], usize) {
    let starts =
        |byte: u8| byte.is_ascii_alphabetic() || matches!(byte, b'_' | b':') || byte >= 0x80;
    let rest = &data[at.min(data.len())..];

    match rest.first() {
        Some(first) if starts(*first) => {
            let length = rest
                .iter()
                .take_while(|byte| {
                    starts(**byte) || byte.is_ascii_digit() || matches!(byte, b'-' | b'.')
                })
                .count();

            (&rest[..length], at + length)
        }
        _ => (&[], at),
    }
}

fn skip_space(data: &[u8], mut at: usize) -> usize {
    while matches!(data.get(at), Some(b' ' | b'\t' | b'\r' | b'\n')) {
        at += 1;
    }

    at
}

/// Where `what` is first in `data` from `from`.
fn find(data: &[u8], from: usize, what: &[u8]) -> Option<usize> {
    data.get(from..)?
        .windows(what.len())
        .position(|window| window == what)
        .map(|at| from + at)
}

/// Where the first character of `whole[from..to]` that XML does not
/// allow is, if there is one.
fn bad_character(whole: &str, from: usize, to: usize) -> Option<usize> {
    whole
        .get(from..to)?
        .char_indices()
        .find(|(_, c)| !is_xml_char(*c))
        .map(|(at, _)| from + at)
}

fn write_text(out: &mut String, text: &str) {
    use core::fmt::Write;

    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            // Written as it is, a reader would make it a line feed.
            '\r' => out.push_str("&#13;"),
            // The control characters XML does not have (X.680 12.15.5).
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {
                out.push('<');
                out.push_str(CONTROLS[c as usize]);
                out.push_str("/>");
            }
            c if c.is_ascii() => out.push(c),
            c => {
                let _ = write!(out, "&#{};", c as u32);
            }
        }
    }
}

/// Writes `element` as `ElementTree.tostring` of Python does, in ASCII.
pub(crate) fn write(element: &Element<'_>, out: &mut String) {
    out.push('<');
    out.push_str(&element.name);

    if element.text.as_ref().is_none_or(String::is_empty) && element.children.is_empty() {
        out.push_str(" />");

        return;
    }

    out.push('>');

    if let Some(text) = &element.text {
        write_text(out, text);
    }

    for child in &element.children {
        write(child, out);
    }

    out.push_str("</");
    out.push_str(&element.name);
    out.push('>');
}

/// Writes `element` as `write()` does, with `indent` spaces for each
/// level, as the runtime for Python does: each child on a line of its
/// own, and a line feed after the root if it has children.
pub(crate) fn write_indented(element: &Element<'_>, out: &mut String, indent: usize) {
    fn write_level(element: &Element<'_>, out: &mut String, indent: usize, level: usize) {
        if element.children.is_empty() {
            write(element, out);

            return;
        }

        out.push('<');
        out.push_str(&element.name);
        out.push('>');

        if let Some(text) = element.text.as_ref().filter(|text| !text.trim().is_empty()) {
            write_text(out, text);
        }

        for child in &element.children {
            out.push('\n');
            out.extend(core::iter::repeat_n(' ', (level + 1) * indent));
            write_level(child, out, indent, level + 1);
        }

        out.push('\n');
        out.extend(core::iter::repeat_n(' ', level * indent));
        out.push_str("</");
        out.push_str(&element.name);
        out.push('>');
    }

    write_level(element, out, indent, 0);

    if !element.children.is_empty() {
        out.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_xml() {
        // A lenient reader leaves out what XER does not have.
        let parse = |text| parse(text, true);
        let root = parse(
            "\u{feff}<?xml version=\"1.0\"?>\n<!-- c --><a x='1' y=\"&lt;\">t&amp;&#65;&#x42;<![CDATA[<c>]]><b/><c>\r\nz</c>tail</a>\n",
        )
        .unwrap();

        assert_eq!(root.name, "a");
        assert_eq!(root.text.as_deref(), Some("t&AB<c>"));
        assert_eq!(root.children.len(), 2);
        assert_eq!(root.child("b").unwrap().text, None);
        assert_eq!(root.child("c").unwrap().text.as_deref(), Some("\nz"));

        // A name is one of XML.
        for text in [
            "<a(/>",
            "< />",
            "<a!/>",
            "<1a/>",
            "<a><b$></b$></a>",
            "<-a/>",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }

        assert!(parse("<a-b.c_1/>").is_ok());

        // Names are the local ones.
        let root = parse("<n:a xmlns:n='urn:x'><n:b/></n:a>").unwrap();

        assert_eq!((&*root.name, &*root.children[0].name), ("a", "b"));

        for bad in [
            "",
            "<a>",
            "<a></b>",
            "<a/><b/>",
            "<a>&nope;</a>",
            "<a>&#0;</a>",
            "<a x=1/>",
            "<!DOCTYPE a [<!ENTITY e 'x'>]><a>&e;</a>",
            "<!DOCTYPE a><a/>",
            "text<a/>",
            "<a>\u{1}</a>",
            "</a>",
            "<a/><?xml version=\"1.0\"?>",
            "<?xml version=\"1.1\"?><a/>",
            "<?xml version='1.0' encoding='ISO-8859-1'?><a/>",
            "<?xml encoding='UTF-8'?><a/>",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }

        assert!(parse(&"<a>".repeat(MAX_DEPTH + 2)).is_err());
    }

    /// BASIC-XER has no attributes, namespaces, comments or processing
    /// instructions (X.693 8.1.2, 8.3.1). Each is an error where it
    /// begins.
    #[test]
    fn what_xer_does_not_have_is_an_error() {
        for (text, what, offset) in [
            ("<a x='1'/>", "XER has no attributes.", 0),
            ("<a><b xmlns='urn:x'/></a>", "XER has no attributes.", 3),
            ("<a><n:b/></a>", "XER has no namespaces.", 3),
            ("<a><!-- c --></a>", "XER has no comments.", 3),
            ("<a/><!-- c -->", "XER has no comments.", 4),
            ("<?pi?><a/>", "XER has no processing instructions.", 0),
            ("<a>é<![CDATA[x]]></a>", "XER has no CDATA sections.", 5),
            ("\u{feff}<a/>", "XER has no byte order mark.", 0),
            (
                " <a/>",
                "XER has white-space before the document element only after the XML declaration.",
                0,
            ),
            (
                "<?xml version=\"1.0\"?><a/>",
                "The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
                0,
            ),
            (
                "<?xml version='1.0' encoding='UTF-8'?><a/>",
                "The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
                0,
            ),
            (
                "<?xml  version=\"1.0\" encoding=\"UTF-8\"?><a/>",
                "The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
                0,
            ),
            (
                "<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?><a/>",
                "The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
                0,
            ),
        ] {
            assert_eq!(
                parse(text, false),
                Err(Error::decode(what, offset)),
                "{text}"
            );
            assert!(parse(text, true).is_ok(), "{text}");
        }

        for text in [
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<a> <b/> </a>",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><a/>\n",
            "<a>&lt;![CDATA[x]]&gt;</a>",
        ] {
            assert!(parse(text, false).is_ok(), "{text}");
        }

        // Read as UTF-8, another version or encoding would be other text.
        for (text, what) in [
            (
                "<?xml version=\"1.1\"?><a/>",
                "The document is not of XML 1.0.",
            ),
            (
                "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a/>",
                "The document is not in UTF-8.",
            ),
        ] {
            assert_eq!(parse(text, false), Err(Error::decode(what, 0)), "{text}");
            assert_eq!(parse(text, true), Err(Error::decode(what, 0)), "{text}");

            // After a byte order mark, which a lenient reader takes.
            assert_eq!(
                parse(&alloc::format!("\u{feff}{text}"), true),
                Err(Error::decode(what, 3)),
                "{text}"
            );
        }

        // An element is where its start tag is, after the byte order mark.
        let root = parse("\u{feff}<a>é<b/>\n<c>x</c></a>", true).unwrap();

        assert_eq!(
            (root.at, root.children[0].at, root.children[1].at),
            (3, 8, 13)
        );
    }

    /// What is not XML is told the same whatever the reader found: the
    /// first thing XML does not allow, where it begins, or the end of the
    /// data if it ends too soon.
    #[test]
    fn what_is_not_xml_is_told_where_it_is() {
        for (text, what, offset) in [
            ("<S><p>1</p", ENDS, 10),
            ("<S><p>1</p>", ENDS, 11),
            ("", ENDS, 0),
            ("<S", ENDS, 2),
            ("<S><!-- x", ENDS, 9),
            ("<S><![CDATA[x", ENDS, 13),
            ("<S><!-", ENDS, 6),
            ("<S a='1", ENDS, 7),
            ("<S>&amp", ENDS, 7),
            ("<S><p>1</q></S>", END_TAG, 7),
            ("<S><p>é</q></S>", END_TAG, 8),
            ("</S>", END_TAG, 0),
            ("<S/><S/>", OUTSIDE, 4),
            ("<S>x</S>y", OUTSIDE, 8),
            ("<S/>\n  y", OUTSIDE, 7),
            ("x<S/>", OUTSIDE, 0),
            ("<S/>&amp;", OUTSIDE, 4),
            ("<S a=1/>", TAG, 0),
            ("<S><p a='1' a='2'/></S>", TAG, 3),
            ("<S><p a='<'/></S>", TAG, 3),
            ("<S(/>", TAG, 0),
            ("< S/>", TAG, 0),
            ("<S><p/ ></S>", TAG, 3),
            ("<S></ S>", TAG, 3),
            ("<S><pa='1'/></S>", TAG, 3),
            ("<S>&nope;</S>", REFERENCE, 3),
            ("<S>é&nope;</S>", REFERENCE, 5),
            ("<S>&#0;</S>", REFERENCE, 3),
            ("<S>&#xZZ;</S>", REFERENCE, 3),
            ("<S>a & b</S>", REFERENCE, 5),
            ("<S><p a='&x;'/></S>", REFERENCE, 9),
            ("<S>\u{1}</S>", CHARACTER, 3),
            ("<S><!-- \u{1} --></S>", CHARACTER, 8),
            ("<S>]]></S>", MARKUP, 3),
            ("<S><!x></S>", MARKUP, 3),
            ("<S><!-- a -- b --></S>", MARKUP, 3),
            ("<S><!-- a ---></S>", MARKUP, 3),
            ("<S>&#X41;</S>", REFERENCE, 3),
            ("<S a='&#0;'/>", REFERENCE, 6),
            ("<S a='\u{1}'/>", CHARACTER, 6),
            ("<S x=\"1\" x<mlns=\"u\"/>", TAG, 0),
            ("<S x=\"1\"lns=\"u\"/>", TAG, 0),
            ("<S x=\"1\" x=\"2\"/>", TAG, 0),
            ("<S><a b='1' (='2'>1</a></S>", TAG, 3),
            ("<S><?pi \u{1}?></S>", CHARACTER, 8),
            ("<S><![CDATA[\u{1}]]></S>", CHARACTER, 12),
            ("<S><?XML a?></S>", DECLARED_AGAIN, 3),
            ("<S/>\u{0}", CHARACTER, 4),
            ("<S/><?xml version=\"1.0\"?>", DECLARED_AGAIN, 4),
            (
                "<!DOCTYPE S><S/>",
                "A document type declaration is not supported.",
                0,
            ),
        ] {
            assert_eq!(
                diagnose(text),
                Some(Error::decode(what, offset)),
                "{text:?}"
            );
            assert_eq!(
                parse(text, true),
                Err(Error::decode(what, offset)),
                "{text:?}"
            );
            assert_eq!(
                parse(text, false),
                Err(Error::decode(what, offset)),
                "{text:?}"
            );
        }

        for text in [
            "<S/>",
            "\u{feff}<?xml version='1.0'?><!-- c --><?pi x?>\n<S a=\"&lt;&#65;\" b='x'>t&amp;<![CDATA[<]]><p\n/></S >\n<!---->",
            "<é:p-1._x>é</é:p-1._x>",
        ] {
            assert_eq!(diagnose(text), None, "{text:?}");
        }

        // What `diagnose()` does not tell.
        assert_eq!(
            parse(&"<a>".repeat(MAX_DEPTH + 1), true),
            Err(Error::decode(
                "The XML is nested too deeply.",
                3 * MAX_DEPTH
            ))
        );

        // A tag too deep that is not well formed is that first.
        assert_eq!(
            parse(&("<a>".repeat(MAX_DEPTH) + "<a b>"), true),
            Err(Error::decode(TAG, 3 * MAX_DEPTH))
        );
    }

    #[test]
    fn writes_xml_as_python() {
        let mut root = Element::new("a b");

        root.children.push(Element::new("empty"));
        root.children.push(Element::with_text("t", "x<&>é😀"));

        let mut out = String::new();

        write(&root, &mut out);

        assert_eq!(
            out,
            "<a_b><empty /><t>x&lt;&amp;&gt;&#233;&#128512;</t></a_b>"
        );
    }
}
