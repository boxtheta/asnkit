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

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::{Error, Result};

/// How deep elements may be nested.
pub(crate) const MAX_DEPTH: usize = 128;

/// How many events a document may have.
const MAX_EVENTS: usize = 4_000_000;

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Element {
    pub name: String,
    /// The text before the first child.
    pub text: Option<String>,
    pub children: Vec<Element>,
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

impl Element {
    pub fn new(name: &str) -> Element {
        Element {
            name: name.replace(' ', "_"),
            text: None,
            children: Vec::new(),
            tail: None,
        }
    }

    pub fn with_text(name: &str, text: &str) -> Element {
        let mut element = Element::new(name);

        if !text.is_empty() {
            element.text = Some(String::from(text));
        }

        element
    }

    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|child| child.name == name)
    }
}

fn bad<T>() -> Result<T> {
    Err(Error::decode("Bad XML.", 0))
}

fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
}

/// The character a reference is: one of the five names XML has, or a
/// number. Nothing else is, as a document type declaration is refused.
fn reference(name: &str) -> Result<char> {
    let c = match name {
        "lt" => Some('<'),
        "gt" => Some('>'),
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => name
            .strip_prefix('#')
            .and_then(|number| match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => number.parse().ok(),
            })
            .and_then(char::from_u32),
    };

    match c {
        Some(c) if is_xml_char(c) => Ok(c),
        _ => bad(),
    }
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
pub(crate) fn prolog(text: &str, lenient: bool) -> Result<&str> {
    let text = match text.strip_prefix('\u{feff}') {
        Some(_) if !lenient => return Err(Error::decode("XER has no byte order mark.", 0)),
        Some(rest) => rest,
        None => text,
    };
    let declared = text
        .strip_prefix("<?xml")
        .is_some_and(|rest| rest.starts_with(is_space) || rest.starts_with("?>"));

    if declared {
        let declaration = &text[..text.find("?>").map_or(text.len(), |end| end + 2)];

        if pseudo_attribute(declaration, "version") != Some("1.0") {
            return Err(Error::decode("The document is not of XML 1.0.", 0));
        }

        if pseudo_attribute(declaration, "encoding")
            .is_some_and(|encoding| !encoding.eq_ignore_ascii_case("UTF-8"))
        {
            return Err(Error::decode("The document is not in UTF-8.", 0));
        }

        if !lenient && !text.starts_with(DECLARATION) {
            return Err(Error::decode(
                "The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
                0,
            ));
        }
    } else if !lenient && text.starts_with(is_space) {
        return Err(Error::decode(
            "XER has white-space before the document element only after the XML declaration.",
            0,
        ));
    }

    Ok(text)
}

/// Reads the document in `text`, leaving out attributes, namespaces,
/// comments, processing instructions, CDATA sections and a declaration
/// that is not that of XER if `lenient`, which are errors otherwise.
///
/// The reader of `quick-xml` takes one event at a time and builds
/// nothing, so how deep elements are is held here, and a document type
/// declaration, which can define entities, is refused. Only the five
/// entities XML has and the references of characters are taken out.
pub(crate) fn parse(text: &str, lenient: bool) -> Result<Element> {
    use quick_xml::events::Event;

    let text = prolog(text, lenient)?;
    let mut reader = quick_xml::Reader::from_str(text);
    let mut stack: Vec<Element> = Vec::new();
    let mut root = None;
    let mut events = 0usize;

    // Text goes to the element that is open, or after its last child.
    fn add(stack: &mut [Element], more: &str) -> Result<()> {
        if !more.chars().all(is_xml_char) {
            return bad();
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

                Ok(())
            }
            // Between the elements and around the root, only space.
            None if more.trim_matches([' ', '\t', '\r', '\n']).is_empty() => Ok(()),
            None => bad(),
        }
    }

    loop {
        events += 1;

        if events > MAX_EVENTS {
            return bad();
        }

        let event = reader.read_event().or_else(|_| bad())?;

        match event {
            Event::Start(ref start) | Event::Empty(ref start) => {
                if root.is_some() || stack.len() >= MAX_DEPTH {
                    return bad();
                }

                // The reader takes anything up to a space as a name.
                if !is_name(start.name().as_ref()) {
                    return bad();
                }

                // The attributes have to be well formed, even to be left out.
                for attribute in start.attributes() {
                    attribute.or_else(|_| bad())?;
                }

                // A namespace is declared with an attribute.
                if !lenient && start.attributes().next().is_some() {
                    return Err(Error::decode("XER has no attributes.", 0));
                }

                if !lenient && start.name().as_ref().contains(':') {
                    return Err(Error::decode("XER has no namespaces.", 0));
                }

                let element = Element {
                    name: start.local_name().as_ref().to_string(),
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
                    return bad();
                };

                match stack.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => root = Some(done),
                }
            }
            Event::Text(data) => add(&mut stack, &data.xml10_content())?,
            Event::CData(data) => {
                if stack.is_empty() {
                    return bad();
                }

                if !lenient {
                    return Err(Error::decode("XER has no CDATA sections.", 0));
                }

                add(&mut stack, &data.xml10_content())?;
            }
            Event::GeneralRef(name) => {
                let mut buffer = [0u8; 4];

                add(&mut stack, reference(&name)?.encode_utf8(&mut buffer))?;
            }
            // It can define entities, which are made as large as they say
            // and read from where they say.
            Event::DocType(_) => {
                return Err(Error::decode(
                    "A document type declaration is not supported.",
                    0,
                ));
            }
            Event::Comment(_) if !lenient => {
                return Err(Error::decode("XER has no comments.", 0));
            }
            Event::PI(_) if !lenient => {
                return Err(Error::decode("XER has no processing instructions.", 0));
            }
            // The declaration is only at the start, where it is looked at.
            Event::Decl(_) if events == 1 => {}
            Event::Decl(_) => return bad(),
            Event::PI(_) | Event::Comment(_) => {}
            Event::Eof => break,
        }
    }

    match root {
        Some(root) if stack.is_empty() => Ok(root),
        _ => bad(),
    }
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
pub(crate) fn write(element: &Element, out: &mut String) {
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
pub(crate) fn write_indented(element: &Element, out: &mut String, indent: usize) {
    fn write_level(element: &Element, out: &mut String, indent: usize, level: usize) {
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

        assert_eq!(
            (root.name.as_str(), root.children[0].name.as_str()),
            ("a", "b")
        );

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
    /// instructions (X.693 8.1.2, 8.3.1).
    #[test]
    fn what_xer_does_not_have_is_an_error() {
        for (text, what) in [
            ("<a x='1'/>", "XER has no attributes."),
            ("<a xmlns='urn:x'/>", "XER has no attributes."),
            ("<n:a/>", "XER has no namespaces."),
            ("<a><!-- c --></a>", "XER has no comments."),
            ("<a/><!-- c -->", "XER has no comments."),
            ("<?pi?><a/>", "XER has no processing instructions."),
            ("<a><![CDATA[x]]></a>", "XER has no CDATA sections."),
            ("\u{feff}<a/>", "XER has no byte order mark."),
            (
                " <a/>",
                "XER has white-space before the document element only after the XML declaration.",
            ),
            (
                "<?xml version=\"1.0\"?><a/>",
                "The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
            ),
            (
                "<?xml version='1.0' encoding='UTF-8'?><a/>",
                "The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
            ),
            (
                "<?xml  version=\"1.0\" encoding=\"UTF-8\"?><a/>",
                "The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
            ),
            (
                "<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?><a/>",
                "The XML declaration of XER is <?xml version=\"1.0\" encoding=\"UTF-8\"?>.",
            ),
        ] {
            assert_eq!(parse(text, false), Err(Error::decode(what, 0)), "{text}");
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
        }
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
