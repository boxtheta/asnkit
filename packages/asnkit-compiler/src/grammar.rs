// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The ASN.1 grammar, as parsers of winnow. It follows the Python parser,
//! `asnkit_compiler/parser.py`, which is made of the productions of X.680
//! to X.683, but gives the nodes of the syntax tree directly.

use crate::ast::*;
use crate::data::{Data, Where, convert_number, convert_value_text, value_from_data};
use crate::source::Locator;
use serde_json::Number;
use std::rc::Rc;
use winnow::error::{ContextError, ErrMode, ModalResult};
use winnow::stream::{LocatingSlice, Location as _, Stateful, Stream};

/// What is known while parsing.
#[derive(Debug, Default, Clone)]
pub struct State {
    /// The offset the parse got farthest to without matching, and what
    /// was expected there.
    pub farthest: usize,
    pub expected: Vec<&'static str>,
    pub locator: Option<Rc<Locator>>,
    pub text: Option<Rc<str>>,
    /// The message of an error of a conversion, which is not a syntax
    /// error.
    pub conversion_error: Option<String>,
    /// Where the error of a conversion is, if it tells.
    pub conversion_offset: Option<usize>,
    /// What `parse_type()` made at each offset it was tried at.
    types: std::collections::HashMap<usize, Parsed>,
    /// How many types, constraints and values the parse is in.
    depth: usize,
    /// The names assigned in the module being parsed, to tell one
    /// assigned twice without looking at all those before it.
    assigned: std::collections::HashSet<String>,
    /// Whether a string may span lines (X.680 12.14), as it is read in an
    /// object, in a default of a field of a class or of a member, and in a
    /// value assignment. Elsewhere, as in a constraint, it is not yet.
    spanning_strings: bool,
    /// The place of the module being parsed.
    pub(crate) module: usize,
    /// The dummy parameters of the assignment being parsed.
    dummies: Vec<String>,
    /// Whether what is read is read again once all is parsed, where how
    /// deep it is is told.
    read_again: bool,
    /// The default encoding reference of the module being parsed, if it
    /// is not TAG (X.680 13.5).
    encoding_default: Option<String>,
}

/// How deep types, constraints and values may be in one another. The
/// parser follows them on the stack, which ran out at a few hundred in
/// a build with no optimization, and those of specifications are no more
/// than a dozen.
pub(crate) const DEPTH: usize = 64;

/// A type parsed at an offset: what it was, where it ended, and where
/// the last failure to match was then.
#[derive(Debug, Clone)]
struct Parsed {
    result: R<Type>,
    end: usize,
    last_failure: usize,
    /// The error of a conversion it failed with, as a type nested too
    /// deep, which is told again each time it is tried.
    conversion: Option<(String, Option<usize>)>,
}

impl State {
    fn slice(&self, begin: usize, end: usize) -> &str {
        &self.text.as_ref().unwrap()[begin..end]
    }

    fn line_of(&self, offset: usize) -> usize {
        self.text.as_ref().unwrap()[..offset].matches('\n').count() + 1
    }

    fn locate(&self, offset: usize) -> crate::ast::Location {
        self.locator.as_ref().unwrap().locate_offset(offset)
    }

    fn note(&mut self, offset: usize, what: &'static str) {
        LAST_FAILURE.with(|cell| cell.set(offset));

        if offset > self.farthest {
            self.farthest = offset;
            self.expected.clear();
        }

        if offset == self.farthest && !self.expected.contains(&what) {
            self.expected.push(what);
        }
    }
}

pub type Input<'a> = Stateful<LocatingSlice<&'a str>, State>;
type R<T> = ModalResult<T>;

/// Tries each of the parsers in turn, and gives what the first that
/// matches does.
fn first<T>(i: &mut Input, parsers: &[fn(&mut Input) -> R<T>]) -> R<T> {
    for parser in parsers {
        let checkpoint = i.checkpoint();

        match parser(i) {
            Err(ErrMode::Backtrack(_)) => i.reset(&checkpoint),
            other => return other,
        }
    }

    backtrack()
}

/// `parser`, in what the parse is in already, which is an error deeper
/// than `DEPTH`.
fn nested<T>(i: &mut Input, parser: impl FnOnce(&mut Input) -> R<T>) -> R<T> {
    if i.state.depth >= DEPTH {
        let offset = here(i);

        return conversion_error_at(
            i,
            format!("Types, constraints and values are nested more than {DEPTH} levels deep"),
            offset,
        );
    }

    i.state.depth += 1;
    let result = parser(i);
    i.state.depth -= 1;

    result
}

/// An error of a conversion, which ends the parse with its own message.
fn conversion_error<T>(i: &mut Input, message: String) -> R<T> {
    i.state.conversion_error = Some(message);

    cut()
}

/// An error of a conversion at `offset`, which is told with the file,
/// the line and the column.
pub(crate) fn conversion_error_at<T>(i: &mut Input, message: String, offset: usize) -> R<T> {
    i.state.conversion_offset = Some(offset);

    conversion_error(i, message)
}

fn backtrack<T>() -> R<T> {
    Err(ErrMode::Backtrack(ContextError::new()))
}

fn cut<T>() -> R<T> {
    Err(ErrMode::Cut(ContextError::new()))
}

thread_local! {
    /// Where the last failure to match was.
    static LAST_FAILURE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Where the first failure was that was made final.
    static CUT_OFFSET: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Forgets where failures were, before a parse.
pub fn reset_failures() {
    LAST_FAILURE.with(|cell| cell.set(0));
    CUT_OFFSET.with(|cell| cell.set(None));
}

/// Where a syntax error is: where the first failure that was made final
/// was, or else the farthest the parse got.
pub fn error_offset(farthest: usize) -> usize {
    CUT_OFFSET.with(|cell| cell.get()).unwrap_or(farthest)
}

/// Makes a failure to match final, as the `-` of Pyparsing does.
fn commit<T>(result: R<T>) -> R<T> {
    match result {
        Err(ErrMode::Backtrack(error)) => {
            CUT_OFFSET.with(|cell| {
                if cell.get().is_none() {
                    cell.set(Some(LAST_FAILURE.with(|last| last.get())));
                }
            });

            Err(ErrMode::Cut(error))
        }
        other => other,
    }
}

fn ws(i: &mut Input) {
    while let Some(c) = i.peek_token() {
        if matches!(c, ' ' | '\t' | '\n' | '\r') {
            i.next_token();
        } else {
            break;
        }
    }
}

/// The offset of what is next, once whitespace is skipped.
fn here(i: &mut Input) -> usize {
    ws(i);

    i.current_token_start()
}

fn fail<T>(i: &mut Input, offset: usize, what: &'static str) -> R<T> {
    i.state.note(offset, what);

    backtrack()
}

fn peek_char(i: &Input) -> Option<char> {
    i.peek_token()
}

/// Matches given text after whitespace.
fn lit(i: &mut Input, text: &'static str) -> R<()> {
    let offset = here(i);
    let checkpoint = i.checkpoint();

    for expected in text.chars() {
        match i.next_token() {
            Some(c) if c == expected => {}
            _ => {
                i.reset(&checkpoint);

                return fail(i, offset, text);
            }
        }
    }

    Ok(())
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '$'
}

/// Whether what is next goes on with the word before it: a character of
/// a word, or a hyphen and then one, as a reference such as INTEGER-Foo
/// has. Two hyphens start a comment.
fn continues_word(i: &mut Input) -> bool {
    match peek_char(i) {
        Some(c) if is_ident_char(c) => true,
        Some('-') => {
            let checkpoint = i.checkpoint();
            i.next_token();
            let next = peek_char(i).is_some_and(is_ident_char);
            i.reset(&checkpoint);

            next
        }
        _ => false,
    }
}

/// Matches given keyword after whitespace: the text as it is, and not
/// the start of a longer word.
fn kw(i: &mut Input, text: &'static str) -> R<()> {
    let offset = here(i);
    let checkpoint = i.checkpoint();
    lit(i, text)?;

    if continues_word(i) {
        i.reset(&checkpoint);

        return fail(i, offset, text);
    }

    Ok(())
}

fn take_while_chars(i: &mut Input, f: impl Fn(char) -> bool) -> String {
    let mut out = String::new();

    while let Some(c) = i.peek_token() {
        if f(c) {
            out.push(c);
            i.next_token();
        } else {
            break;
        }
    }

    out
}

/// `[a-z][a-zA-Z0-9-]*`
fn identifier(i: &mut Input) -> R<(String, usize)> {
    let offset = here(i);

    match peek_char(i) {
        Some(c) if c.is_ascii_lowercase() => {
            let name = take_while_chars(i, |c| c.is_ascii_alphanumeric() || c == '-');

            Ok((name, offset))
        }
        _ => fail(i, offset, "identifier"),
    }
}

const RESERVED: [&str; 4] = ["END", "SEQUENCE", "ENUMERATED", "WITH"];

/// What `(END|SEQUENCE|ENUMERATED|WITH)(\s|$)` matches, as that is no
/// reference.
fn is_reserved(i: &mut Input) -> bool {
    let checkpoint = i.checkpoint();
    let mut found = false;

    for word in RESERVED {
        let mut matched = true;

        for expected in word.chars() {
            match i.next_token() {
                Some(c) if c == expected => {}
                _ => {
                    matched = false;
                    break;
                }
            }
        }

        if matched {
            match i.peek_token() {
                None => found = true,
                Some(c) if matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c') => {
                    found = true;
                }
                _ => {}
            }
        }

        i.reset(&checkpoint);

        if found {
            break;
        }
    }

    found
}

/// `[A-Z][a-zA-Z0-9-]*`, but not one of the reserved words.
fn type_reference(i: &mut Input) -> R<(String, usize)> {
    let offset = here(i);

    if is_reserved(i) {
        return fail(i, offset, "typereference");
    }

    match peek_char(i) {
        Some(c) if c.is_ascii_uppercase() => {
            let name = take_while_chars(i, |c| c.is_ascii_alphanumeric() || c == '-');

            Ok((name, offset))
        }
        _ => fail(i, offset, "typereference"),
    }
}

/// `[A-Z][A-Z0-9-]*`, but not one of the reserved words.
fn object_class_reference(i: &mut Input) -> R<(String, usize)> {
    let offset = here(i);

    if is_reserved(i) {
        return fail(i, offset, "objectclassreference");
    }

    match peek_char(i) {
        Some(c) if c.is_ascii_uppercase() => {
            let name = take_while_chars(i, |c| {
                c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'
            });

            Ok((name, offset))
        }
        _ => fail(i, offset, "objectclassreference"),
    }
}

/// Digits that are not followed by a dot.
fn number(i: &mut Input) -> R<Number> {
    let offset = here(i);
    let checkpoint = i.checkpoint();
    let digits = take_while_chars(i, |c| c.is_ascii_digit());

    if digits.is_empty() || peek_char(i) == Some('.') {
        i.reset(&checkpoint);

        return fail(i, offset, "number");
    }

    // As int() of Python, which the values follow too: 007 is 7. JSON
    // has no number with zeros before it, which serde_json refuses.
    let digits = match digits.trim_start_matches('0') {
        "" => "0",
        digits => digits,
    };

    Ok(digits.parse::<Number>().unwrap())
}

/// The module name, or `Name.` of an external reference.
fn module_reference(i: &mut Input) -> R<String> {
    type_reference(i).map(|(name, _)| name)
}

// ----------------------------------------------------------------------
// Values

/// What the tokens of a value start with, which is what the conversion of
/// a value looks at.
#[derive(Debug, Clone)]
enum Tok {
    /// A plain string: a word, `TRUE`, `0b0101`.
    Word(String),
    CString(String),
    Int(String),
    Float(f64),
    /// A bit string value: `0b0101`, `0x1f`, `CONTAINING` or a list of
    /// identifiers.
    BitString(BitStringValue),
    /// A value in braces that is not a list of identifiers.
    Brace,
    /// The type of an open type value, or the alternative of a choice,
    /// then a colon.
    Other,
    /// `NULL`, which the Python parser takes for the type NULL.
    Null,
}

#[derive(Debug, Clone)]
enum BitStringValue {
    Word(String),
    Identifiers(Vec<String>),
}

/// A value, with its source text.
#[derive(Debug, Clone)]
struct ValueTokens {
    first: Tok,
    second_is_colon: bool,
    /// The components of an object identifier in braces, if it is one.
    components: Option<Vec<Vec<Data>>>,
    /// The numbers of a quadruple or a tuple of a character in braces.
    quadruple: Option<Vec<Data>>,
    text: String,
}

fn quoted_string(i: &mut Input) -> R<String> {
    let offset = here(i);

    if peek_char(i) != Some('"') {
        return fail(i, offset, "string");
    }

    let checkpoint = i.checkpoint();
    i.next_token();
    let mut out = String::new();

    loop {
        match i.next_token() {
            // Two quotes are one quote of the string (X.680 12.14.1).
            Some('"') if peek_char(i) == Some('"') => {
                i.next_token();
                out.push('"');
            }
            Some('"') => return Ok(out),
            // The spaces around a line break, and the break, are not of
            // the string (X.680 12.14).
            Some('\n') if i.state.spanning_strings => {
                out.truncate(out.trim_end_matches([' ', '\t']).len());

                while matches!(peek_char(i), Some(' ' | '\t' | '\n')) {
                    i.next_token();
                }
            }
            Some('\n') | None => {
                i.reset(&checkpoint);

                return fail(i, offset, "string");
            }
            Some(c) => out.push(c),
        }
    }
}

/// `'0101'B` or `'1F'H`, converted as `0b0101` and `0x1f`.
fn bit_or_hex_string(i: &mut Input) -> R<String> {
    let offset = here(i);

    if peek_char(i) != Some('\'') {
        return fail(i, offset, "bstring");
    }

    let checkpoint = i.checkpoint();
    i.next_token();
    let mut body = String::new();

    while let Some(c) = peek_char(i) {
        if c == '\'' {
            break;
        }

        body.push(c);
        i.next_token();
    }

    i.next_token();

    let kind = peek_char(i);
    let valid_bits = body
        .chars()
        .all(|c| c == '0' || c == '1' || c.is_whitespace());
    let valid_hex = body
        .chars()
        .all(|c| c.is_ascii_digit() || ('A'..='F').contains(&c) || c.is_whitespace());

    if kind == Some('B') && valid_bits {
        i.next_token();

        return Ok(format!(
            "0b{}",
            body.chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
        ));
    }

    if kind == Some('H') && valid_hex {
        i.next_token();

        return Ok(format!(
            "0x{}",
            body.chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_lowercase()
        ));
    }

    i.reset(&checkpoint);

    fail(i, offset, "bstring")
}

/// `[+-]?\d+\.?\d*([eE][+-]?\d+)?`
fn real_number(i: &mut Input) -> R<Tok> {
    let offset = here(i);
    let checkpoint = i.checkpoint();
    let mut text = String::new();

    if let Some(c) = peek_char(i)
        && (c == '+' || c == '-')
    {
        text.push(c);
        i.next_token();
    }

    let digits = take_while_chars(i, |c| c.is_ascii_digit());

    if digits.is_empty() {
        i.reset(&checkpoint);

        return fail(i, offset, "number");
    }

    text.push_str(&digits);

    if peek_char(i) == Some('.') {
        text.push('.');
        i.next_token();
        text.push_str(&take_while_chars(i, |c| c.is_ascii_digit()));
    }

    let exponent = i.checkpoint();

    if let Some(c) = peek_char(i)
        && (c == 'e' || c == 'E')
    {
        let mut part = String::from(c);
        i.next_token();

        if let Some(sign) = peek_char(i)
            && (sign == '+' || sign == '-')
        {
            part.push(sign);
            i.next_token();
        }

        let exponent_digits = take_while_chars(i, |c| c.is_ascii_digit());

        if exponent_digits.is_empty() {
            i.reset(&exponent);
        } else {
            part.push_str(&exponent_digits);
            text.push_str(&part);
        }
    }

    // A real number has a decimal point, an exponent or both (X.680 12.9).
    if text.contains(['.', 'e', 'E']) {
        // The double nearest it, of an exponent of any size.
        let value = crate::source::nearest_double(&text).unwrap_or(0.0);

        // More than a double holds, as 1.0e999, is infinite, which is
        // no number of JSON. PLUS-INFINITY is how ASN.1 tells it.
        if !value.is_finite() {
            i.reset(&checkpoint);

            return fail(i, offset, "number");
        }

        Ok(Tok::Float(value))
    } else if let Some(number) = text
        .strip_prefix('+')
        .map(str::to_string)
        .or(Some(text.clone()))
        .filter(|t| {
            t.trim_start_matches('-')
                .bytes()
                .all(|b| b.is_ascii_digit())
        })
    {
        Ok(Tok::Int(convert_int_text(&number)))
    } else {
        i.reset(&checkpoint);

        fail(i, offset, "number")
    }
}

fn convert_int_text(text: &str) -> String {
    match convert_number(Data::Word(text.to_string())) {
        Data::Int(number) => number,
        _ => text.to_string(),
    }
}

/// The source text from `begin` to where the parser is, as the Python
/// parser takes it.
fn text_since(i: &mut Input, begin: usize) -> String {
    let end = {
        // Where the last token ended, and not where the next starts.
        i.current_token_start()
    };

    i.state.slice(begin, end).trim().to_string()
}

/// Reads the text of balanced braces, the way `nestedExpr` does: braces
/// inside quoted strings are not counted.
fn balanced_braces(i: &mut Input) -> R<()> {
    let offset = here(i);

    if peek_char(i) != Some('{') {
        return fail(i, offset, "{");
    }

    let checkpoint = i.checkpoint();
    let mut depth = 0usize;

    loop {
        match i.next_token() {
            Some('{') => depth += 1,
            Some('}') => {
                depth -= 1;

                if depth == 0 {
                    return Ok(());
                }
            }
            Some(quote @ ('"' | '\'')) => loop {
                match i.next_token() {
                    Some(c) if c == quote => break,
                    Some(_) => {}
                    None => {
                        i.reset(&checkpoint);

                        return fail(i, offset, "}");
                    }
                }
            },
            Some(_) => {}
            None => {
                i.reset(&checkpoint);

                return fail(i, offset, "}");
            }
        }
    }
}

/// Where the text of a value in braces is nested deeper than `limit`, as
/// it is read in one another (`data::convert_value_text()`): in a brace,
/// and after each `name :` of a CHOICE before its value, which is one
/// level deeper than the name, as `a : b : 1` is three, until that value
/// ends. A value ends where a word or a quoted text is not followed by
/// `:`, and at a comma, so that `{ a : 1, b : 2 }` and `{ F1 a : 1 F2 a :
/// 2 }`, of an object of a defined syntax, are two levels however many
/// they have. Quoted text is not looked into.
pub(crate) fn too_deep(text: &str, limit: usize) -> Option<usize> {
    let mut levels: Vec<usize> = Vec::new();
    let mut nesting = 0usize;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let base = |levels: &[usize]| levels.last().map_or(0, |base| base + 1);
    // Whether what comes after `at`, but white space, is `:` of a CHOICE,
    // and not `::=`.
    let colon_after = |at: usize| {
        let mut next = chars[at..]
            .iter()
            .map(|(_, c)| *c)
            .skip_while(|c| c.is_whitespace());

        next.next() == Some(':') && next.next() != Some(':')
    };
    let word = |c: char| c.is_alphanumeric() || matches!(c, '-' | '.' | '+' | '_');
    let mut at = 0;

    while at < chars.len() {
        let (offset, c) = chars[at];

        match c {
            '"' | '\'' => {
                let end = chars[at + 1..]
                    .iter()
                    .position(|(_, other)| *other == c)
                    .map_or(chars.len(), |end| at + 1 + end);

                // A text, or a binary or hexadecimal string with its
                // letter after it, is a value that ends there.
                at = end + 1;

                while at < chars.len() && word(chars[at].1) {
                    at += 1;
                }

                if !colon_after(at) {
                    nesting = base(&levels).min(nesting);
                }

                continue;
            }
            '{' => {
                levels.push(nesting);
                nesting += 1;
            }
            ':' => nesting += 1,
            ',' => nesting = base(&levels),
            '}' => nesting = levels.pop().unwrap_or(0),
            c if word(c) => {
                while at + 1 < chars.len() && word(chars[at + 1].1) {
                    at += 1;
                }

                // A word not followed by `:` is a value that ends, or is
                // not a value of a CHOICE.
                if !colon_after(at + 1) {
                    nesting = base(&levels).min(nesting);
                }
            }
            _ => {}
        }

        if nesting > limit {
            return Some(offset);
        }

        at += 1;
    }

    None
}

/// A list of identifiers in braces, as of the bits of a bit string value.
fn identifier_list(i: &mut Input) -> R<Vec<String>> {
    lit(i, "{")?;
    let mut names = Vec::new();

    if lit(i, "}").is_ok() {
        return Ok(names);
    }

    loop {
        names.push(identifier(i)?.0);

        if lit(i, ",").is_err() {
            break;
        }
    }

    lit(i, "}")?;

    Ok(names)
}

/// `{ group, plane, row, cell }` or `{ column, row }`, a character of a
/// character string.
fn character_numbers(i: &mut Input) -> R<Vec<Data>> {
    lit(i, "{")?;
    let mut numbers = vec![Data::Int(number(i)?.to_string())];

    while lit(i, ",").is_ok() {
        numbers.push(Data::Int(number(i)?.to_string()));
    }

    lit(i, "}")?;

    if numbers.len() != 4 && numbers.len() != 2 {
        return backtrack();
    }

    Ok(numbers)
}

/// The components of an object identifier in braces: a name, a number or
/// a name with its number in parentheses.
fn oid_components(i: &mut Input) -> R<Vec<Vec<Data>>> {
    lit(i, "{")?;
    let mut groups = Vec::new();

    loop {
        let checkpoint = i.checkpoint();

        if let Ok(n) = number(i) {
            groups.push(vec![Data::Int(n.to_string())]);
        } else if let Ok((name, _)) = identifier(i) {
            let inner = i.checkpoint();

            if lit(i, "(").is_ok() {
                let value = match number(i) {
                    Ok(n) => n.to_string(),
                    Err(_) => {
                        i.reset(&checkpoint);
                        break;
                    }
                };

                commit(lit(i, ")"))?;
                groups.push(vec![Data::Word(name), Data::Int(value)]);
            } else {
                i.reset(&inner);
                groups.push(vec![Data::Word(name)]);
            }
        } else {
            i.reset(&checkpoint);
            break;
        }
    }

    lit(i, "}")?;

    if groups.is_empty() {
        return backtrack();
    }

    Ok(groups)
}

/// `value_tokens()`, of a value in which a string may span lines (X.680
/// 12.14): of a value assignment, a `DEFAULT` or a setting.
fn spanning_value_tokens(i: &mut Input) -> R<ValueTokens> {
    let spanning = std::mem::replace(&mut i.state.spanning_strings, true);
    let tokens = value_tokens(i);

    i.state.spanning_strings = spanning;

    tokens
}

fn value_tokens(i: &mut Input) -> R<ValueTokens> {
    let begin = here(i);
    let tokens = nested(i, value_tokens_inner)?;
    let text = text_since(i, begin);

    Ok(ValueTokens { text, ..tokens })
}

fn value_tokens_inner(i: &mut Input) -> R<ValueTokens> {
    let simple = |first: Tok| ValueTokens {
        first,
        second_is_colon: false,
        components: None,
        quadruple: None,
        text: String::new(),
    };
    let offset = here(i);

    // An open type value: a type, a colon and a value.
    if peek_char(i).is_some_and(|c| c.is_ascii_uppercase()) {
        let checkpoint = i.checkpoint();

        if parse_type(i).is_ok() && lit(i, ":").is_ok() {
            value_tokens(i)?;

            return Ok(ValueTokens {
                second_is_colon: true,
                ..simple(Tok::Other)
            });
        }

        i.reset(&checkpoint);
    }

    match peek_char(i) {
        Some('\'') => {
            let word = bit_or_hex_string(i)?;

            Ok(simple(Tok::BitString(BitStringValue::Word(word))))
        }
        Some('"') => Ok(simple(Tok::CString(quoted_string(i)?))),
        Some('{') => {
            let checkpoint = i.checkpoint();

            if let Ok(names) = identifier_list(i) {
                return Ok(simple(Tok::BitString(BitStringValue::Identifiers(names))));
            }

            i.reset(&checkpoint);

            if let Ok(numbers) = character_numbers(i) {
                return Ok(ValueTokens {
                    quadruple: Some(numbers),
                    ..simple(Tok::Brace)
                });
            }

            i.reset(&checkpoint);

            if let Ok(groups) = oid_components(i) {
                return Ok(ValueTokens {
                    components: Some(groups),
                    ..simple(Tok::Brace)
                });
            }

            i.reset(&checkpoint);
            balanced_braces(i)?;

            // What is in it is read in one another, as deep as it goes.
            let text = text_since(i, offset);

            if !i.state.read_again
                && let Some(at) = too_deep(&text, DEPTH.saturating_sub(i.state.depth))
            {
                let at = offset + at;

                return conversion_error_at(
                    i,
                    format!(
                        "Types, constraints and values are nested more than {DEPTH} levels deep"
                    ),
                    at,
                );
            }

            Ok(simple(Tok::Brace))
        }
        Some(c) if c.is_ascii_digit() || c == '-' || c == '+' => Ok(simple(real_number(i)?)),
        Some(c) if c.is_ascii_lowercase() => {
            let (name, _) = identifier(i)?;
            let checkpoint = i.checkpoint();

            if lit(i, ":").is_ok() {
                value_tokens(i)?;

                return Ok(ValueTokens {
                    second_is_colon: true,
                    ..simple(Tok::Other)
                });
            }

            i.reset(&checkpoint);

            Ok(simple(Tok::Word(name)))
        }
        _ => {
            if kw(i, "NULL").is_ok() {
                return Ok(simple(Tok::Null));
            }

            for word in [
                "TRUE",
                "FALSE",
                "PLUS-INFINITY",
                "MINUS-INFINITY",
                "NOT-A-NUMBER",
            ] {
                if kw(i, word).is_ok() {
                    return Ok(simple(Tok::Word(word.to_string())));
                }
            }

            if kw(i, "CONTAINING").is_ok() {
                commit(value_tokens(i))?;

                return Ok(simple(Tok::BitString(BitStringValue::Word(
                    "CONTAINING".to_string(),
                ))));
            }

            fail(i, offset, "value")
        }
    }
}

/// `convert_value()` of the Python parser.
fn convert_value(tokens: &ValueTokens, type_name: Option<&str>) -> Data {
    let is_value_text = |tokens: &ValueTokens| {
        !matches!(tokens.first, Tok::BitString(_))
            && (tokens.text.starts_with('{') || tokens.second_is_colon)
    };

    if type_name != Some("OBJECT IDENTIFIER") && is_value_text(tokens) {
        return convert_value_text(&tokens.text);
    }

    if type_name == Some("OBJECT IDENTIFIER") {
        if let Some(groups) = &tokens.components {
            return Data::List(
                groups
                    .iter()
                    .map(|group| {
                        if group.len() == 2 {
                            let Data::Word(name) = &group[0] else {
                                return Data::None;
                            };

                            Data::Pair(name.clone(), Box::new(group[1].clone()))
                        } else {
                            convert_number(group[0].clone())
                        }
                    })
                    .collect(),
            );
        }
    }

    match (type_name, &tokens.first) {
        // TRUE is what it is, which the Python parser made a string of.
        (Some("INTEGER"), Tok::Word(word)) if word == "TRUE" || word == "FALSE" => {
            Data::Bool(word == "TRUE")
        }
        (Some("INTEGER"), first) => convert_number(tok_data(first)),
        (Some("BOOLEAN"), Tok::Word(word)) if word == "TRUE" || word == "FALSE" => {
            Data::Bool(word == "TRUE")
        }
        (Some("BOOLEAN"), first) => convert_number(tok_data(first)),
        (_, Tok::BitString(value)) => match value {
            BitStringValue::Word(word) => Data::Word(word.clone()),
            BitStringValue::Identifiers(names) => {
                Data::List(names.iter().cloned().map(Data::Word).collect())
            }
        },
        (_, Tok::CString(text)) => Data::CString(text.clone()),
        (_, Tok::Word(word)) if word == "TRUE" || word == "FALSE" => Data::Bool(word == "TRUE"),
        (_, Tok::Brace) => Data::None,
        (_, Tok::Word(word)) => convert_number(Data::Word(word.clone())),
        (_, Tok::Int(number)) => Data::Int(number.clone()),
        (_, Tok::Float(value)) => Data::Float(*value),
        _ => Data::None,
    }
}

fn tok_data(tok: &Tok) -> Data {
    match tok {
        Tok::Word(word) => Data::Word(word.clone()),
        Tok::CString(text) => Data::CString(text.clone()),
        Tok::Int(number) => Data::Int(number.clone()),
        Tok::Float(value) => Data::Float(*value),
        Tok::BitString(BitStringValue::Word(word)) => Data::Word(word.clone()),
        _ => Data::None,
    }
}

// ----------------------------------------------------------------------
// Types

/// The keywords of the built-in types that have no syntax of their own.
fn builtin_name(i: &mut Input) -> R<&'static str> {
    const NAMES: [&str; 21] = [
        "BMPString",
        "GeneralString",
        "GraphicString",
        "IA5String",
        "ISO646String",
        "NumericString",
        "PrintableString",
        "TeletexString",
        "UTCTime",
        "GeneralizedTime",
        "T61String",
        "UniversalString",
        "UTF8String",
        "VideotexString",
        "VisibleString",
        "CHARACTER STRING",
        "BOOLEAN",
        "NULL",
        "REAL",
        "OCTET STRING",
        "OBJECT IDENTIFIER",
    ];

    for name in NAMES {
        let checkpoint = i.checkpoint();

        if kw(i, name).is_ok() {
            return Ok(name);
        }

        i.reset(&checkpoint);
    }

    backtrack()
}

/// The names of built-in types, which are written as references.
const BUILTIN_TYPE_NAMES: [&str; 30] = [
    "ANY",
    "BMPString",
    "BOOLEAN",
    "CHARACTER STRING",
    "DATE",
    "DATE-TIME",
    "DURATION",
    "EMBEDDED PDV",
    "EXTERNAL",
    "GeneralString",
    "GeneralizedTime",
    "GraphicString",
    "IA5String",
    "ISO646String",
    "NULL",
    "NumericString",
    "OBJECT IDENTIFIER",
    "OCTET STRING",
    "ObjectDescriptor",
    "OpenType",
    "PrintableString",
    "REAL",
    "T61String",
    "TIME-OF-DAY",
    "TeletexString",
    "UTCTime",
    "UTF8String",
    "UniversalString",
    "VideotexString",
    "VisibleString",
];

/// `[A-Z][A-Z0-9-]*`, but not one of the reserved words: an encoding
/// reference (X.680 12.25), as a type reference with no lower-case
/// letter.
fn encoding_reference(i: &mut Input) -> R<(String, usize)> {
    let offset = here(i);

    if is_reserved(i) {
        return fail(i, offset, "encodingreference");
    }

    match peek_char(i) {
        Some(c) if c.is_ascii_uppercase() => {
            let name = take_while_chars(i, |c| {
                c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'
            });

            Ok((name, offset))
        }
        _ => fail(i, offset, "encodingreference"),
    }
}

/// The `encodingreference ":"` that may start what is in the brackets of
/// a prefix (X.680 31.2.1, 31.3.1), and where it is, if there is one.
fn prefix_encoding_reference(i: &mut Input) -> Option<(String, usize)> {
    quietly(i, |i| {
        let reference = encoding_reference(i)?;

        if continues_word(i) {
            return backtrack();
        }

        lit(i, ":")?;

        if peek_char(i) == Some(':') {
            return backtrack();
        }

        Ok(reference)
    })
}

/// What `parser` gives if it matches. If it does not, the parse is where
/// it was, and what `parser` did not match is left out of what a syntax
/// error tells was expected: it looks for what is not supported, to tell
/// so, which a syntax error would not name as expected.
fn quietly<T>(i: &mut Input, parser: impl FnOnce(&mut Input) -> R<T>) -> Option<T> {
    let checkpoint = i.checkpoint();
    let farthest = i.state.farthest;
    let expected = i.state.expected.clone();
    let last_failure = LAST_FAILURE.with(|cell| cell.get());

    match parser(i) {
        Ok(value) => Some(value),
        Err(_) => {
            i.reset(&checkpoint);
            i.state.farthest = farthest;
            i.state.expected = expected;
            LAST_FAILURE.with(|cell| cell.set(last_failure));

            None
        }
    }
}

/// The tag and the JER encoding instructions of the prefixes of a type,
/// as written before it.
#[derive(Default)]
struct Prefixes {
    tag: Option<Tag>,
    instructions: Vec<crate::ast::JerInstruction>,
    /// Where the first instruction is.
    offset: Option<usize>,
}

impl Prefixes {
    /// Gives `type_` the tag and the instructions.
    fn apply(self, type_: &mut Type) {
        if let Some(tag) = self.tag {
            type_.common.tag = Some(tag);
        }

        if !self.instructions.is_empty() {
            let encoding = type_.common.encoding_mut();
            let mut prefixes = self.instructions;

            prefixes.append(&mut encoding.prefixes);
            encoding.prefixes = prefixes;
        }
    }

    /// An error if there are instructions, where a type may not have them.
    fn refuse_instructions(&self, i: &mut Input, place: &str) -> R<()> {
        match self.offset {
            Some(offset) => conversion_error_at(
                i,
                format!("JER encoding instructions in prefixes of {place} are not supported"),
                offset,
            ),
            None => Ok(()),
        }
    }
}

/// The prefixes of a type: a tag, `[1]` or `[TAG: 1]` (X.680 31.2.2), and
/// encoding prefixes of JER encoding instructions, `[JER: UNWRAPPED]`, or
/// `[UNWRAPPED]` in a module of which the default encoding reference is
/// JER (X.680 31.3, X.697 10). An encoding prefix of another encoding
/// reference, as XER, is not supported.
fn prefixes(i: &mut Input) -> R<Prefixes> {
    let mut prefixes = Prefixes::default();

    loop {
        let checkpoint = i.checkpoint();

        if lit(i, "[").is_err() {
            i.reset(&checkpoint);

            return Ok(prefixes);
        }

        let (reference, written) = match prefix_encoding_reference(i) {
            Some((reference, offset)) => (Some((reference, offset)), true),
            None => (
                i.state
                    .encoding_default
                    .clone()
                    .map(|reference| (reference, here(i))),
                false,
            ),
        };

        match reference {
            Some((reference, _)) if reference == "JER" => {
                let offset = here(i);
                let instruction = match jer_instruction(i) {
                    Ok(instruction) => instruction,
                    Err(ErrMode::Backtrack(_)) if written => {
                        return commit(fail(i, offset, "JER encoding instruction"));
                    }
                    Err(ErrMode::Backtrack(_)) => {
                        return conversion_error_at(
                            i,
                            "A tag in a module whose default encoding reference is JER is \
                             written with its encoding reference, as '[TAG: 1]' (X.680 31.2.2)"
                                .to_string(),
                            offset,
                        );
                    }
                    Err(error) => return Err(error),
                };

                commit(lit(i, "]"))?;
                prefixes.offset.get_or_insert(offset);
                prefixes.instructions.push(instruction);

                continue;
            }
            Some((reference, offset)) if reference != "TAG" => {
                return conversion_error_at(
                    i,
                    format!(
                        "The encoding prefix '[{reference}: ...]' gives an encoding instruction \
                         of {reference}, and encoding instructions of {reference} are not \
                         supported (X.680 31.3)"
                    ),
                    offset,
                );
            }
            _ => {}
        }

        // A type has one tag at most: what follows a second one is not a
        // type.
        if prefixes.tag.is_some() {
            i.reset(&checkpoint);

            return Ok(prefixes);
        }

        let mut class = None;

        for name in ["UNIVERSAL", "APPLICATION", "PRIVATE"] {
            if kw(i, name).is_ok() {
                class = Some(name.to_string());
                break;
            }
        }

        let number = commit(class_number(i))?;
        commit(lit(i, "]"))?;

        let mode = if kw(i, "IMPLICIT").is_ok() {
            Some("IMPLICIT".to_string())
        } else if kw(i, "EXPLICIT").is_ok() {
            Some("EXPLICIT".to_string())
        } else {
            None
        };

        prefixes.tag = Some(Tag {
            number,
            tag_class: class,
            mode,
        });
    }
}

/// A keyword of the JER encoding instructions (X.697 8), which is not
/// reserved elsewhere.
fn jer_keyword(i: &mut Input, keyword: &'static str) -> R<()> {
    let checkpoint = i.checkpoint();
    let offset = here(i);
    let word = take_while_chars(i, |c| c.is_ascii_alphanumeric() || c == '-');

    if word == keyword {
        return Ok(());
    }

    i.reset(&checkpoint);

    fail(i, offset, keyword)
}

/// `NewNameOrKeyword` of NAME and `NewTextOrKeyword` of TEXT: a string,
/// or a keyword of how the case of the identifier is changed (X.697
/// 16.1.1, 18.1.1). The string may only be written in quotes.
fn new_name(i: &mut Input) -> R<crate::ast::NewName> {
    for keyword in [
        "CAPITALIZED",
        "UNCAPITALIZED",
        "UPPERCAMELCASED",
        "UPPERCASED",
        "LOWERCAMELCASED",
        "LOWERCASED",
    ] {
        if jer_keyword(i, keyword).is_ok() {
            return Ok(crate::ast::NewName::Keyword(keyword.to_string()));
        }
    }

    let offset = here(i);

    match quoted_string(i) {
        Ok(text) => Ok(crate::ast::NewName::Text(text)),
        Err(ErrMode::Backtrack(_)) if !matches!(peek_char(i), Some(']' | ',') | None) => {
            conversion_error_at(
                i,
                "The new name or text of a JER encoding instruction is supported as a string \
                 in quotes, as \"name\", only"
                    .to_string(),
                offset,
            )
        }
        Err(error) => Err(error),
    }
}

/// A JER encoding instruction (X.697 9.1).
fn jer_instruction(i: &mut Input) -> R<crate::ast::JerInstruction> {
    use crate::ast::{JerCategory, JerInstruction, TextChange};

    let offset = here(i);
    let negated = jer_keyword(i, "NOT").is_ok();
    let mut category = None;

    for (keyword, which) in [
        ("ARRAY", JerCategory::Array),
        ("BASE64", JerCategory::Base64),
        ("NAME", JerCategory::Name),
        ("OBJECT", JerCategory::Object),
        ("TEXT", JerCategory::Text),
        ("UNWRAPPED", JerCategory::Unwrapped),
    ] {
        if jer_keyword(i, keyword).is_ok() {
            category = Some(which);
            break;
        }
    }

    let Some(category) = category else {
        return match negated {
            true => commit(fail(i, offset, "JER encoding instruction")),
            false => fail(i, offset, "JER encoding instruction"),
        };
    };
    let mut instruction = JerInstruction {
        category,
        negated,
        name: None,
        changes: Vec::new(),
        location: offset_location(i, offset),
    };

    // A negating instruction is its keyword only (X.697 13.2 NOTE 2, 16.1.2,
    // 18.1.2).
    if negated {
        return Ok(instruction);
    }

    match category {
        JerCategory::Name => {
            commit(jer_keyword(i, "AS"))?;
            instruction.name = Some(commit(new_name(i))?);
        }
        JerCategory::Text => loop {
            let identifier = match jer_keyword(i, "ALL") {
                Ok(()) => None,
                Err(_) => Some(commit(identifier(i))?.0),
            };

            commit(jer_keyword(i, "AS"))?;
            instruction.changes.push(TextChange {
                identifier,
                to: commit(new_name(i))?,
            });

            if lit(i, ",").is_err() {
                break;
            }
        },
        _ => {}
    }

    Ok(instruction)
}

fn class_number(i: &mut Input) -> R<Value> {
    if let Ok(number) = number(i) {
        return Ok(Value::Number(number));
    }

    let (name, _) = identifier(i)?;

    Ok(Value::Identifier(name))
}

fn base_type(i: &mut Input) -> R<Type> {
    first(
        i,
        &[
            choice_type,
            integer_type,
            enumerated_type,
            sequence_of_type,
            sequence_type,
            set_of_type,
            set_type,
            bit_string_type,
            object_class_field_type,
            keyword_type,
            any_defined_by_type,
            referenced_type,
        ],
    )
}

fn keyword_type(i: &mut Input) -> R<Type> {
    let name = builtin_name(i)?;

    if name == "OBJECT IDENTIFIER" {
        // OBJECT IDENTIFIER ( word | word ), of which nothing is kept.
        let checkpoint = i.checkpoint();

        if lit(i, "(").is_ok() {
            let mut matched = word(i).is_ok();

            while matched && lit(i, "|").is_ok() {
                matched = word(i).is_ok();
            }

            if !(matched && lit(i, ")").is_ok()) {
                i.reset(&checkpoint);
            }
        } else {
            i.reset(&checkpoint);
        }
    }

    Ok(Type::new(Body::Builtin(name.to_string())))
}

/// `Word(printables, excludeChars=',(){}[].:=;"|')`
fn word(i: &mut Input) -> R<String> {
    let offset = here(i);
    let text = take_while_chars(i, |c| c.is_ascii_graphic() && !",(){}[].:=;\"|".contains(c));

    if text.is_empty() {
        return fail(i, offset, "word");
    }

    Ok(text)
}

fn any_defined_by_type(i: &mut Input) -> R<Type> {
    kw(i, "ANY DEFINED BY")?;
    let value = commit(word(i))?;

    Ok(Type::new(Body::AnyDefinedBy(value, Vec::new())))
}

/// `CLASS.&field`
fn object_class_field_type(i: &mut Input) -> R<Type> {
    let checkpoint = i.checkpoint();
    let offset = here(i);
    let class = take_while_chars(i, |c| {
        c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'
    });

    if !class.chars().next().is_some_and(|c| c.is_ascii_uppercase()) || peek_char(i) != Some('.') {
        i.reset(&checkpoint);

        return fail(i, offset, "objectclassfieldtype");
    }

    i.next_token();

    if peek_char(i) != Some('&') {
        i.reset(&checkpoint);

        return fail(i, offset, "&");
    }

    i.next_token();
    let field = take_while_chars(i, |c| c.is_ascii_alphanumeric() || c == '-');

    if field.is_empty() {
        i.reset(&checkpoint);

        return fail(i, offset, "fieldname");
    }

    Ok(Type::new(Body::Referenced(format!("{class}.&{field}"))))
}

fn referenced_type(i: &mut Input) -> R<Type> {
    let (name, _) = type_reference(i)?;
    let mut type_ = if BUILTIN_TYPE_NAMES.contains(&name.as_str()) {
        Type::new(Body::Builtin(name))
    } else {
        Type::new(Body::Referenced(name))
    };

    // Actual parameters of a parameterized type.
    let checkpoint = i.checkpoint();

    if peek_char_ws(i) == Some('{') {
        match actual_parameters(i) {
            Ok(parameters) => {
                if !parameters.is_empty() {
                    type_.common.actual_parameters = Some(parameters);
                }
            }
            Err(ErrMode::Backtrack(_)) => i.reset(&checkpoint),
            Err(error) => return Err(error),
        }
    }

    Ok(type_)
}

/// `{ actual, ... }` after the name of a parameterized type.
fn actual_parameters(i: &mut Input) -> R<Vec<Value>> {
    lit(i, "{")?;
    let mut parameters = Vec::new();

    loop {
        parameters.push(actual_parameter(i)?);

        if lit(i, ",").is_err() {
            break;
        }
    }

    lit(i, "}")?;

    Ok(parameters)
}

fn actual_parameter(i: &mut Input) -> R<Value> {
    let checkpoint = i.checkpoint();

    // A tagged type (X.683 9.1: "ActualParameter ::= Type | Value | ...";
    // X.680 31.1), as no value starts with a bracket, with one tag, as a
    // type is anywhere.
    if peek_char_ws(i) == Some('[') {
        let prefixes = commit(prefixes(i))?;

        prefixes.refuse_instructions(i, "an actual parameter")?;

        let mut type_ = commit(parse_type(i))?;

        type_.common.tag = prefixes.tag;

        return Ok(Value::Type(Box::new(type_)));
    }

    if peek_char_ws(i).is_some_and(|c| c.is_ascii_uppercase()) {
        match parse_type(i) {
            Ok(type_) => return Ok(Value::Type(Box::new(type_))),
            Err(ErrMode::Backtrack(_)) => i.reset(&checkpoint),
            Err(error) => return Err(error),
        }
    }

    if peek_char_ws(i) == Some('{') {
        let checkpoint = i.checkpoint();

        // A list of identifiers is taken for the value it is, which
        // names the objects of an object set if its parameter is one.
        if let Ok(names) = identifier_list(i) {
            return Ok(Value::List(
                names.into_iter().map(Value::Identifier).collect(),
            ));
        }

        i.reset(&checkpoint);

        if let Ok(members) = object_set_members(i) {
            return Ok(Value::ObjectSet(members));
        }

        i.reset(&checkpoint);

        return match object(i)? {
            RawData::Fields(fields) => Ok(Value::Object(fields)),
            RawData::DefinedSyntax(text) => Ok(Value::UnresolvedObject(text)),
            RawData::Data(_) => Ok(Value::UnsupportedValue),
        };
    }

    let tokens = value_tokens(i)?;
    // A value of a CHOICE, as `a : 1`, is read as a default is, by what is
    // written; and so is any other value, by its first word.
    let data = match tokens.second_is_colon {
        true => convert_value(&tokens, None),
        false => tok_data(&tokens.first),
    };

    Ok(value_from_data(&data, Where::Value, None, false))
}

fn named_number(i: &mut Input) -> R<NamedNumber> {
    let (name, at) = identifier(i)?;
    lit(i, "(")?;
    let checkpoint = i.checkpoint();
    let offset = here(i);
    let negative = lit(i, "-").is_ok();
    let number = match number(i) {
        Ok(number) => {
            if negative && number.to_string() == "0" {
                return minus_zero(i, &name, offset);
            }

            let text = match negative {
                true => format!("-{number}"),
                false => number.to_string(),
            };

            Value::Number(text.parse::<Number>().unwrap())
        }
        Err(_) => {
            i.reset(&checkpoint);
            let (name, _) = identifier(i)?;

            Value::Identifier(name)
        }
    };
    lit(i, ")")?;

    Ok(NamedNumber {
        name,
        number,
        location: Placed(offset_location(i, at)),
    })
}

/// Fails at a number of a named number or of an item that is zero
/// written with a minus, as `-0`, which a `SignedNumber` is not (X.680
/// 19.2, which an ENUMERATED takes in 20.2).
fn minus_zero<T>(i: &mut Input, name: &str, offset: usize) -> R<T> {
    conversion_error_at(
        i,
        format!("The number of '{name}' is zero written with a minus, which a number is not"),
        offset,
    )
}

fn integer_type(i: &mut Input) -> R<Type> {
    kw(i, "INTEGER")?;
    let mut named_numbers = None;
    let checkpoint = i.checkpoint();

    if lit(i, "{").is_ok() {
        let mut items = vec![named_number(i)?];

        while lit(i, ",").is_ok() {
            items.push(named_number(i)?);
        }

        lit(i, "}")?;
        named_numbers = Some(items);
    } else {
        i.reset(&checkpoint);
    }

    Ok(Type::new(Body::Integer(named_numbers)))
}

fn bit_string_type(i: &mut Input) -> R<Type> {
    kw(i, "BIT STRING")?;
    let mut named_bits = None;
    let checkpoint = i.checkpoint();

    if lit(i, "{").is_ok() {
        let mut items = Vec::new();

        loop {
            let (name, at) = identifier(i)?;
            lit(i, "(")?;
            let bit = class_number(i)?;
            lit(i, ")")?;
            items.push(NamedNumber {
                name,
                number: bit,
                location: Placed(offset_location(i, at)),
            });

            if lit(i, ",").is_err() {
                break;
            }
        }

        lit(i, "}")?;
        named_bits = Some(items);
    } else {
        i.reset(&checkpoint);
    }

    Ok(Type::new(Body::BitString(named_bits)))
}

/// The number of an item of an enumeration with its number given: a
/// number, which may be negative, or a value by reference.
fn enumeration_number(i: &mut Input, name: &str) -> R<Data> {
    let offset = here(i);
    let negative = lit(i, "-").is_ok();

    if let Ok(n) = number(i) {
        if negative && n.to_string() == "0" {
            return minus_zero(i, name, offset);
        }

        let digits = if negative {
            format!("-{n}")
        } else {
            n.to_string()
        };

        return Ok(convert_number(Data::Word(digits)));
    }

    if negative {
        let offset = here(i);

        return fail(i, offset, "number");
    }

    let (name, _) = identifier(i)?;

    Ok(Data::Word(name))
}

fn enumerated_type(i: &mut Input) -> R<Type> {
    let begin = here(i);
    kw(i, "ENUMERATED")?;
    commit(lit(i, "{"))?;

    // The items before the extension marker, and those after it.
    let mut root: Vec<(String, Option<Data>)> = Vec::new();
    let mut additional: Vec<(String, Option<Data>)> = Vec::new();
    // Where the name of each is, the root first.
    let mut places: (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut has_extension = false;

    loop {
        if !has_extension && lit(i, "...").is_ok() {
            has_extension = true;

            if lit(i, ",").is_err() {
                break;
            }

            continue;
        }

        let (name, at) = commit(identifier(i))?;
        let checkpoint = i.checkpoint();
        let mut explicit = None;

        if lit(i, "(").is_ok() {
            explicit = Some(commit(enumeration_number(i, &name))?);
            commit(lit(i, ")"))?;
        } else {
            i.reset(&checkpoint);
        }

        if has_extension {
            additional.push((name, explicit));
            places.1.push(at);
        } else {
            root.push((name, explicit));
            places.0.push(at);
        }

        if lit(i, ",").is_err() {
            break;
        }
    }

    commit(lit(i, "}"))?;

    let line = i.state.line_of(begin);
    let written = |items: &[(String, Option<Data>)]| -> Vec<Written> {
        items
            .iter()
            .map(|(_, explicit)| match explicit {
                None => Written::Identifier,
                Some(Data::Int(digits)) => Written::Number(digits.parse().unwrap()),
                Some(Data::Word(name)) => Written::Reference(name.clone()),
                Some(other) => Written::Reference(format!("{other:?}")),
            })
            .collect()
    };
    let (root_written, additional_written) = (written(&root), written(&additional));
    let references: Vec<&String> = root_written
        .iter()
        .chain(&additional_written)
        .filter_map(|item| match item {
            Written::Reference(name) => Some(name),
            _ => None,
        })
        .collect();

    // The same value named twice is the same number twice.
    for (at, name) in references.iter().enumerate() {
        if references[..at].contains(name) {
            return conversion_error(
                i,
                format!("Duplicated ENUMERATED number {name} at line {line}."),
            );
        }
    }

    // A number by reference is not known yet: the items are numbered
    // without it, and again once all is parsed (`objects::finish()`).
    let given = |items: &[Written]| -> Vec<Given> { items.iter().map(Written::given).collect() };
    let numbers = match enumeration_numbers(&given(&root_written), &given(&additional_written)) {
        Ok(numbers) => numbers,
        Err(Misnumbered::Twice(number)) => {
            return conversion_error(
                i,
                format!("Duplicated ENUMERATED number {number} at line {line}."),
            );
        }
        Err(Misnumbered::NotAscending(number, before)) => {
            return conversion_error(
                i,
                format!(
                    "ENUMERATED number {number} at line {line} is not greater than {before}, \
                         which is before it after the extension marker."
                ),
            );
        }
    };

    let mut values: Vec<EnumItem> = Vec::new();
    let items = root
        .iter()
        .zip(&root_written)
        .chain(additional.iter().zip(&additional_written));

    let places: Vec<usize> = places.0.into_iter().chain(places.1).collect();

    for (index, ((name, _), item)) in items.enumerate() {
        if index == root.len() && has_extension {
            values.push(EnumItem::ExtensionMarker);
        }

        values.push(EnumItem::Number(NamedNumber {
            name: name.clone(),
            number: match (item, &numbers[index]) {
                (Written::Reference(reference), _) => Value::Identifier(reference.clone()),
                (_, Some(number)) => Value::Number(number.to_string().parse().unwrap()),
                (_, None) => unreachable!(),
            },
            location: Placed(offset_location(i, places[index])),
        }));
    }

    if has_extension && additional.is_empty() {
        values.push(EnumItem::ExtensionMarker);
    }

    // A dummy parameter is a number only once it is given one.
    let dummies = references.iter().any(|name| i.state.dummies.contains(name));
    let mut type_ = Type::new(Body::Enumerated(values));

    if !references.is_empty() && !dummies {
        type_.numbering = Numbering(Some(std::sync::Arc::new(crate::ast::Note::Enumeration(
            std::sync::Arc::new(Enumeration {
                module: i.state.module,
                root: root_written,
                additional: additional_written,
                numbers,
            }),
        ))));
    }

    Ok(type_)
}

/// How the number of an item of an enumeration is written.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Written {
    /// None: an identifier alone.
    Identifier,
    Number(num_bigint::BigInt),
    /// A value by reference.
    Reference(String),
}

impl Written {
    fn given(&self) -> Given {
        match self {
            Written::Identifier => Given::Identifier,
            Written::Number(number) => Given::Number(number.clone()),
            Written::Reference(_) => Given::Unknown,
        }
    }
}

/// An enumeration with an item numbered by reference, as the parser read
/// it, to be numbered again once the values it names are known. The type
/// it is read as holds it (`Type::numbering`).
#[derive(Debug, Clone)]
pub(crate) struct Enumeration {
    /// The module it is written in, by its place.
    pub(crate) module: usize,
    pub(crate) root: Vec<Written>,
    pub(crate) additional: Vec<Written>,
    /// The numbers the parser gave its items, without those by
    /// reference, which are `None`.
    pub(crate) numbers: Vec<Option<num_bigint::BigInt>>,
}

/// The number of an item of an enumeration, as far as it is known.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Given {
    /// None is written: it is given one.
    Identifier,
    Number(num_bigint::BigInt),
    /// By reference to a value that is not known.
    Unknown,
}

/// Why the items of an enumeration can not be numbered.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Misnumbered {
    /// Two items have this number (X.680 20.2, 20.5).
    Twice(num_bigint::BigInt),
    /// An item after the extension marker has a number that is not
    /// greater than that of one before it there (X.680 20.4).
    NotAscending(num_bigint::BigInt, num_bigint::BigInt),
}

/// The numbers of the items of an enumeration, those of the root, then
/// those after the extension marker (X.680 20): an item of the root that
/// has none takes, in order, the smallest number from 0 that no item of
/// the root is written with (20.3); one after the marker the smallest
/// that no item of the root has and that is greater than those of the
/// items before it after the marker (20.6). Each number is that of one
/// item (20.2, 20.5), and after the marker each is greater than those
/// before it there (20.4). An item of which the number is not known has
/// none, and is not counted.
pub(crate) fn enumeration_numbers(
    root: &[Given],
    additional: &[Given],
) -> Result<Vec<Option<num_bigint::BigInt>>, Misnumbered> {
    use num_bigint::BigInt;
    use std::collections::HashSet;

    let mut written: HashSet<BigInt> = HashSet::new();

    for item in root {
        if let Given::Number(number) = item
            && !written.insert(number.clone())
        {
            return Err(Misnumbered::Twice(number.clone()));
        }
    }

    let mut numbers = Vec::with_capacity(root.len() + additional.len());
    let mut next = BigInt::ZERO;

    for item in root {
        numbers.push(match item {
            Given::Identifier => {
                while written.contains(&next) {
                    next += 1;
                }

                let number = next.clone();

                next += 1;

                Some(number)
            }
            Given::Number(number) => Some(number.clone()),
            Given::Unknown => None,
        });
    }

    let of_root: HashSet<BigInt> = numbers.iter().flatten().cloned().collect();
    let mut last: Option<BigInt> = None;

    for item in additional {
        let number = match item {
            Given::Identifier => {
                let mut number = last.as_ref().map_or(BigInt::ZERO, |last| last + 1);

                while of_root.contains(&number) {
                    number += 1;
                }

                number
            }
            Given::Number(number) => {
                if of_root.contains(number) {
                    return Err(Misnumbered::Twice(number.clone()));
                }

                if let Some(last) = &last
                    && number <= last
                {
                    return Err(match number == last {
                        true => Misnumbered::Twice(number.clone()),
                        false => Misnumbered::NotAscending(number.clone(), last.clone()),
                    });
                }

                number.clone()
            }
            Given::Unknown => {
                numbers.push(None);
                continue;
            }
        };

        last = Some(number.clone());
        numbers.push(Some(number));
    }

    Ok(numbers)
}

/// Tries a parser, and gives `None` and does not move if it does not
/// match, as `Optional` does.
fn optional<T>(i: &mut Input, parser: impl FnOnce(&mut Input) -> R<T>) -> R<Option<T>> {
    let checkpoint = i.checkpoint();

    match parser(i) {
        Ok(value) => Ok(Some(value)),
        Err(ErrMode::Backtrack(_)) => {
            i.reset(&checkpoint);

            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// `item, item, ...`: a comma that is not followed by an item is not
/// part of the list.
fn delimited<T>(i: &mut Input, item: fn(&mut Input) -> R<T>) -> R<Vec<T>> {
    let mut items = vec![item(i)?];

    loop {
        let checkpoint = i.checkpoint();

        if lit(i, ",").is_err() {
            break;
        }

        match item(i) {
            Ok(value) => items.push(value),
            Err(ErrMode::Backtrack(_)) => {
                i.reset(&checkpoint);
                break;
            }
            Err(error) => return Err(error),
        }
    }

    Ok(items)
}

/// A member of a sequence or a set, or `COMPONENTS OF type`.
fn component_type(i: &mut Input) -> R<MemberItem> {
    if kw(i, "COMPONENTS OF").is_ok() {
        let offset = here(i);
        let type_ = commit(parse_type(i))?;

        return match type_.body {
            Body::Referenced(_) | Body::Builtin(_) => Ok(MemberItem::ComponentsOf(Box::new(type_))),
            // A syntax tree has `COMPONENTS OF` of a type by its name only,
            // and this one was an extension marker, in silence.
            _ => conversion_error_at(
                i,
                format!(
                    "COMPONENTS OF a type written in place, as COMPONENTS OF {0} {{ ... }}, is \
                     a form asnkit does not read, a limit of asnkit: write the type in an \
                     assignment of its own, as T ::= {0} {{ ... }}, and COMPONENTS OF T",
                    type_.type_name()
                ),
                offset,
            ),
        };
    }

    Ok(MemberItem::Member(member(i)?))
}

/// `[[ 2: member, member ]]`
fn extension_addition_group(i: &mut Input, item: fn(&mut Input) -> R<MemberItem>) -> R<MemberItem> {
    lit(i, "[[")?;

    // The version number.
    let checkpoint = i.checkpoint();

    if !(number(i).is_ok() && lit(i, ":").is_ok()) {
        i.reset(&checkpoint);
    }

    let members = delimited(i, item)?;
    lit(i, "]]")?;

    Ok(MemberItem::Group(members))
}

fn extension_addition(i: &mut Input) -> R<MemberItem> {
    let checkpoint = i.checkpoint();

    match component_type(i) {
        Err(ErrMode::Backtrack(_)) => i.reset(&checkpoint),
        other => return other,
    }

    extension_addition_group(i, component_type)
}

/// The `...` of an extension.
fn extension_marker(i: &mut Input) -> R<MemberItem> {
    lit(i, "...")?;

    Ok(MemberItem::ExtensionMarker)
}

/// `, ...`
fn comma_extension_marker(i: &mut Input) -> R<MemberItem> {
    lit(i, ",")?;

    extension_marker(i)
}

/// What follows the extension marker of a sequence or a set: the additions,
/// and then either the end of the extension and the members after it or an
/// optional marker.
fn extension_part(i: &mut Input, items: &mut Vec<MemberItem>) -> R<()> {
    items.push(extension_marker(i)?);

    if let Some(additions) = optional(i, |i| {
        lit(i, ",")?;

        delimited(i, extension_addition)
    })? {
        items.extend(additions);
    }

    // `, ... , members` or an optional `, ...`.
    let checkpoint = i.checkpoint();
    let after = optional(i, |i| {
        let marker = comma_extension_marker(i)?;
        lit(i, ",")?;
        let members = delimited(i, component_type)?;

        Ok((marker, members))
    })?;

    match after {
        Some((marker, members)) => {
            items.push(marker);
            items.extend(members);
        }
        None => {
            i.reset(&checkpoint);

            if let Some(marker) = optional(i, comma_extension_marker)? {
                items.push(marker);
            }
        }
    }

    Ok(())
}

/// The contents of the braces of a sequence or a set.
fn component_type_lists(i: &mut Input) -> R<Vec<MemberItem>> {
    let mut items = Vec::new();

    if let Some(root) = optional(i, |i| delimited(i, component_type))? {
        items.extend(root);

        if let Some(extension) = optional(i, |i| {
            lit(i, ",")?;
            let mut extension = Vec::new();
            extension_part(i, &mut extension)?;

            Ok(extension)
        })? {
            items.extend(extension);
        }

        return Ok(items);
    }

    extension_part(i, &mut items)?;

    Ok(items)
}

/// The contents of the braces of a choice.
fn alternative_type_lists(i: &mut Input) -> R<Vec<MemberItem>> {
    let mut items: Vec<MemberItem> = delimited(i, alternative)?;

    if let Some(extension) = optional(i, |i| {
        lit(i, ",")?;
        let mut extension = vec![extension_marker(i)?];

        if let Some(additions) = optional(i, |i| {
            lit(i, ",")?;

            delimited(i, extension_alternative)
        })? {
            extension.extend(additions);
        }

        if let Some(marker) = optional(i, comma_extension_marker)? {
            extension.push(marker);
        }

        Ok(extension)
    })? {
        items.extend(extension);
    }

    Ok(items)
}

fn alternative(i: &mut Input) -> R<MemberItem> {
    Ok(MemberItem::Member(member(i)?))
}

fn extension_alternative(i: &mut Input) -> R<MemberItem> {
    if lit(i, "[[").is_ok() {
        let checkpoint = i.checkpoint();

        if !(number(i).is_ok() && lit(i, ":").is_ok()) {
            i.reset(&checkpoint);
        }

        let members = commit(delimited(i, alternative))?;
        commit(lit(i, "]]"))?;

        return Ok(MemberItem::Group(members));
    }

    alternative(i)
}

fn member(i: &mut Input) -> R<Member> {
    let (name, offset) = identifier(i)?;
    let prefixes = commit(prefixes(i))?;
    let mut type_ = commit(parse_type(i))?;

    prefixes.apply(&mut type_);

    let mut optional = false;
    let mut default = None;
    let mut raw_default = None;
    let mut written = None;

    if kw(i, "OPTIONAL").is_ok() {
        optional = true;
    } else if kw(i, "DEFAULT").is_ok() {
        let tokens = spanning_value_tokens(i)?;
        let type_name = type_.type_name();
        let data = convert_value(&tokens, Some(&type_name));
        default = Some(value_from_data(
            &data,
            Where::Value,
            Some(&type_name),
            false,
        ));
        raw_default = Some((data, type_name));
        written = Some(tokens.text.clone());
    }

    Ok(Member {
        name,
        type_,
        optional,
        default,
        raw_default,
        location: offset_location(i, offset),
        pragmas: Vec::new(),
        source: Source {
            written,
            ..Source::default()
        },
    })
}

fn offset_location(i: &Input, offset: usize) -> Option<crate::ast::Location> {
    i.state.locator.as_ref().map(|_| i.state.locate(offset))
}

/// `{ members }` of a sequence or a set.
fn braced_members(i: &mut Input) -> R<Vec<MemberItem>> {
    commit(lit(i, "{"))?;

    let members = optional(i, |i| {
        let checkpoint = i.checkpoint();

        match component_type_lists(i) {
            Err(ErrMode::Backtrack(_)) => {
                i.reset(&checkpoint);
                let mut items = Vec::new();
                items.push(extension_marker(i)?);

                if let Some(marker) = optional(i, comma_extension_marker)? {
                    items.push(marker);
                }

                Ok(items)
            }
            other => other,
        }
    })?
    .unwrap_or_default();

    commit(lit(i, "}"))?;

    Ok(members)
}

fn sequence_type(i: &mut Input) -> R<Type> {
    kw(i, "SEQUENCE")?;

    Ok(Type::new(Body::Sequence(braced_members(i)?)))
}

fn set_type(i: &mut Input) -> R<Type> {
    kw(i, "SET")?;

    // SET with no braces was a reference to a type named SET, which is
    // nowhere, and the runtimes refused the file.
    Ok(Type::new(Body::Set(braced_members(i)?)))
}

fn choice_type(i: &mut Input) -> R<Type> {
    kw(i, "CHOICE")?;
    commit(lit(i, "{"))?;
    let members = commit(alternative_type_lists(i))?;
    commit(lit(i, "}"))?;

    Ok(Type::new(Body::Choice(members)))
}

type OfType = (Vec<RawConstraint>, Option<String>, Type);

fn of_type(i: &mut Input, keyword: &'static str) -> R<OfType> {
    kw(i, keyword)?;
    let mut constraints = Vec::new();

    // SIZE (1..2) or (SIZE (1..2))
    if kw(i, "SIZE").is_ok() {
        let size = commit(constraint(i))?;

        constraints.push(RawConstraint::Specs {
            root: RawSet::Element(RawElement::Size(Box::new(size))),
            extensible: false,
            additions: None,
        });
    } else {
        let checkpoint = i.checkpoint();

        match constraint(i) {
            Ok(constraint) => constraints.push(constraint),
            Err(ErrMode::Backtrack(_)) => i.reset(&checkpoint),
            Err(error) => return Err(error),
        }
    }

    kw(i, "OF")?;
    let element_name = {
        let checkpoint = i.checkpoint();

        match identifier(i) {
            Ok((name, _)) => Some(name),
            Err(_) => {
                i.reset(&checkpoint);
                None
            }
        }
    };
    let prefixes = commit(prefixes(i))?;
    let mut element = commit(parse_type(i))?;

    prefixes.apply(&mut element);

    Ok((constraints, element_name, element))
}

fn sequence_of_type(i: &mut Input) -> R<Type> {
    let (constraints, name, element) = of_type(i, "SEQUENCE")?;
    let mut type_ = Type::new(Body::SequenceOf(Box::new(element), name));
    apply_of_constraints(&mut type_, items_of(&constraints));
    type_.common.constraints = tree_of(&constraints);

    Ok(type_)
}

/// The size of a `SEQUENCE OF` or a `SET OF` is that of its first
/// constraint, and an extension marker after it.
fn apply_of_constraints(type_: &mut Type, items: Vec<Item>) {
    if let Some(Item::Size(values)) = items.first() {
        let mut size = values.clone();

        if matches!(items.get(1), Some(Item::Ellipsis)) {
            size.push(Value::ExtensionMarker);
        }

        type_.common.size = Some(size);
    }
}

fn set_of_type(i: &mut Input) -> R<Type> {
    let (constraints, name, element) = of_type(i, "SET")?;
    let mut type_ = Type::new(Body::SetOf(Box::new(element), name));
    apply_of_constraints(&mut type_, items_of(&constraints));
    type_.common.constraints = tree_of(&constraints);

    Ok(type_)
}

// ----------------------------------------------------------------------
// Constraints

/// A bound of a range and how far the range goes, as the tokens of a
/// range tell it.
#[derive(Debug, Clone)]
pub struct RangeItem {
    lower: Data,
    upper: Data,
    lower_excluded: bool,
    upper_excluded: bool,
}

/// What a constraint is made of, once the parentheses are gone and the
/// unions and the intersections are flattened, as the Python parser does.
#[derive(Debug, Clone)]
pub enum Item {
    Ellipsis,
    Size(Vec<Value>),
    From(Vec<Value>),
    WithComponents(Vec<Value>),
    WithComponent(ElementConstraint),
    Single(Data),
    Range(RangeItem),
    Type(Type),
    Containing(Type),
    /// Constraints in parentheses within a constraint, of which a
    /// component has the constraints, and a type has nothing.
    Nested(Vec<Item>),
    /// `({Set})` or `({Set}{@id})`, of the field of an object class.
    Table(TableConstraint),
    /// Anything in braces, which takes all the values of a constraint
    /// with it.
    Junk,
    Ignored,
}

fn bound_value(data: &Data, excluded: bool, where_: Where) -> Value {
    let value = value_from_data(data, where_, None, false);

    if excluded {
        Value::Excluded(Box::new(value))
    } else {
        value
    }
}

fn range_value(range: &RangeItem, where_: Where) -> Value {
    Value::Range(
        Box::new(bound_value(&range.lower, range.lower_excluded, where_)),
        Box::new(bound_value(&range.upper, range.upper_excluded, where_)),
    )
}

/// A constraint as it is parsed. The items the compiler takes are made of
/// it, as the Python parser made them, and so is the tree of the
/// constraint in a syntax tree, as it is written.
#[derive(Debug, Clone)]
pub enum RawConstraint {
    Specs {
        root: RawSet,
        extensible: bool,
        additions: Option<RawSet>,
    },
    Table(TableConstraint),
    /// A table constraint of a set of objects that is not given by name.
    Unsupported,
    UserDefined,
    Contents {
        type_: Option<Type>,
        encoded_by: bool,
    },
}

#[derive(Debug, Clone)]
pub enum RawSet {
    Union(Vec<RawSet>),
    Intersection(Vec<RawSet>),
    Except(Box<RawSet>, Box<RawSet>),
    All(Box<RawSet>),
    /// A set in parentheses.
    Nested(Box<RawSet>),
    Element(RawElement),
    /// An object in braces, as an element of a set of objects.
    Object,
}

#[derive(Debug, Clone)]
pub enum RawElement {
    Ellipsis,
    Size(Box<RawConstraint>),
    From(Box<RawConstraint>),
    WithComponents {
        partial: bool,
        components: Vec<RawComponent>,
    },
    WithComponent(Box<RawConstraint>),
    Single(Data),
    /// A value in braces, or of a CHOICE, with the name of its
    /// alternative if it is one, which is not read further.
    Braced(Option<String>),
    /// `NULL`, which the Python parser took for the type.
    Null,
    Range(RangeItem),
    Type {
        type_: Type,
        includes: bool,
    },
    Pattern(Data),
}

#[derive(Debug, Clone)]
pub struct RawComponent {
    name: String,
    constraints: Vec<RawConstraint>,
    presence: Option<String>,
}

/// The items of the constraints of a type, one after the other.
fn items_of(constraints: &[RawConstraint]) -> Vec<Item> {
    constraints.iter().flat_map(RawConstraint::items).collect()
}

/// The tree of the constraints of a type, if it has any.
fn tree_of(constraints: &[RawConstraint]) -> Option<Vec<Constraint>> {
    if constraints.is_empty() {
        None
    } else {
        Some(constraints.iter().map(RawConstraint::to_ast).collect())
    }
}

/// The values of a size, as the Python parser made them of its items.
fn size_values(items: &[Item]) -> Vec<Value> {
    items
        .iter()
        .map(|item| match item {
            Item::Ellipsis => Value::ExtensionMarker,
            Item::Range(range) => range_value(range, Where::Constraint),
            Item::Single(data) => value_from_data(
                &convert_number(data.clone()),
                Where::Constraint,
                None,
                false,
            ),
            _ => Value::UnsupportedValue,
        })
        .collect()
}

/// The values of a permitted alphabet, as the Python parser made them of
/// its items.
fn alphabet_values(items: Vec<Item>) -> Vec<Value> {
    let mut values = Vec::new();

    for item in items {
        match item {
            Item::Single(Data::CString(text)) | Item::Single(Data::Word(text)) => {
                for c in text.chars() {
                    values.push(Value::Range(
                        Box::new(Value::Str(c.to_string())),
                        Box::new(Value::Str(c.to_string())),
                    ));
                }
            }
            Item::Range(range) => values.push(range_value(&range, Where::PermittedAlphabet)),
            // An extensible permitted alphabet is not PER-visible (X.691
            // 10.3.11), so the marker is kept.
            Item::Ellipsis => values.push(Value::ExtensionMarker),
            _ => {}
        }
    }

    values
}

impl RawConstraint {
    fn items(&self) -> Vec<Item> {
        match self {
            RawConstraint::Specs {
                root,
                extensible,
                additions,
            } => {
                let mut items = root.items();

                if *extensible {
                    items.push(Item::Ellipsis);

                    if let Some(additions) = additions {
                        items.extend(additions.items());
                    }
                }

                items
            }
            RawConstraint::Table(table) => vec![Item::Table(table.clone())],
            RawConstraint::Unsupported | RawConstraint::UserDefined => vec![Item::Junk],
            RawConstraint::Contents {
                type_: Some(type_), ..
            } => vec![Item::Containing(type_.clone())],
            RawConstraint::Contents { type_: None, .. } => vec![Item::Ignored],
        }
    }

    fn to_ast(&self) -> Constraint {
        match self {
            RawConstraint::Specs {
                root,
                extensible,
                additions,
            } => Constraint::ElementSetSpecs {
                root: root.to_ast(),
                extensible: *extensible,
                additions: additions.as_ref().map(RawSet::to_ast),
            },
            RawConstraint::Table(table) => Constraint::Table(table.clone()),
            RawConstraint::Unsupported => Constraint::Unsupported,
            RawConstraint::UserDefined => Constraint::UserDefined,
            RawConstraint::Contents { type_, encoded_by } => Constraint::Contents {
                type_: type_.clone().map(Box::new),
                encoded_by: encoded_by.then_some(Value::UnsupportedValue),
            },
        }
    }
}

impl RawSet {
    fn items(&self) -> Vec<Item> {
        match self {
            RawSet::Union(sets) | RawSet::Intersection(sets) => {
                sets.iter().flat_map(RawSet::items).collect()
            }
            // What is left out is not looked at.
            RawSet::Except(set, _) => set.items(),
            RawSet::All(_) => vec![Item::Ignored],
            RawSet::Nested(set) => vec![Item::Nested(set.items())],
            RawSet::Element(element) => vec![element.item()],
            RawSet::Object => vec![Item::Junk],
        }
    }

    fn to_ast(&self) -> ElementSet {
        match self {
            RawSet::Union(sets) => ElementSet::Union(sets.iter().map(RawSet::to_ast).collect()),
            RawSet::Intersection(sets) => {
                ElementSet::Intersection(sets.iter().map(RawSet::to_ast).collect())
            }
            RawSet::Except(set, exclusions) => {
                ElementSet::Except(Box::new(set.to_ast()), Box::new(exclusions.to_ast()))
            }
            RawSet::All(exclusions) => ElementSet::All(Box::new(exclusions.to_ast())),
            RawSet::Nested(set) => set.to_ast(),
            RawSet::Element(element) => ElementSet::Element(element.to_ast()),
            RawSet::Object => ElementSet::Element(Element::Value(Value::UnsupportedValue)),
        }
    }
}

impl RawElement {
    fn item(&self) -> Item {
        match self {
            RawElement::Ellipsis => Item::Ellipsis,
            RawElement::Size(constraint) => Item::Size(size_values(&constraint.items())),
            RawElement::From(constraint) => Item::From(alphabet_values(constraint.items())),
            RawElement::WithComponents {
                partial,
                components,
            } => {
                let mut values = Vec::new();

                if *partial {
                    values.push(Value::ExtensionMarker);
                }

                for component in components {
                    values.push(Value::Component(Box::new(ComponentConstraint {
                        name: component.name.clone(),
                        presence: component.presence.clone(),
                        constraint: inner_constraint(items_of(&component.constraints)),
                    })));
                }

                Item::WithComponents(values)
            }
            RawElement::WithComponent(constraint) => {
                Item::WithComponent(inner_constraint(constraint.items()))
            }
            RawElement::Single(data) => Item::Single(data.clone()),
            RawElement::Braced(_) => Item::Junk,
            RawElement::Null => Item::Type(Type::new(Body::Builtin("NULL".to_string()))),
            RawElement::Range(range) => Item::Range(range.clone()),
            RawElement::Type { type_, .. } => Item::Type(type_.clone()),
            RawElement::Pattern(_) => Item::Ignored,
        }
    }

    /// The element as it is written. A word is a reference to a value, also
    /// in a permitted alphabet.
    fn to_ast(&self) -> Element {
        match self {
            RawElement::Ellipsis => Element::Value(Value::ExtensionMarker),
            RawElement::Size(constraint) => Element::Size(Box::new(constraint.to_ast())),
            RawElement::From(constraint) => {
                Element::PermittedAlphabet(Box::new(constraint.to_ast()))
            }
            RawElement::WithComponents {
                partial,
                components,
            } => Element::InnerTypes {
                partial: *partial,
                components: components
                    .iter()
                    .map(|component| NamedConstraint {
                        name: component.name.clone(),
                        constraints: tree_of(&component.constraints),
                        presence: component.presence.clone(),
                    })
                    .collect(),
            },
            RawElement::WithComponent(constraint) => {
                Element::InnerType(Box::new(constraint.to_ast()))
            }
            RawElement::Single(data) => {
                Element::Value(value_from_data(data, Where::Constraint, None, false))
            }
            RawElement::Braced(None) => Element::Value(Value::UnsupportedValue),
            // Of a CHOICE, the alternative, which tells, of the
            // identification of a CHARACTER STRING, whether PER and OER
            // write it (X.691 31.1).
            RawElement::Braced(Some(name)) => Element::Value(Value::NamedValue(
                name.clone(),
                Box::new(Value::UnsupportedValue),
            )),
            RawElement::Null => Element::Value(Value::Null),
            RawElement::Range(range) => Element::Value(range_value(range, Where::Constraint)),
            RawElement::Type { type_, includes } => Element::ContainedSubtype {
                type_: Box::new(type_.clone()),
                includes: *includes,
            },
            RawElement::Pattern(data) => {
                Element::Pattern(value_from_data(data, Where::Constraint, None, false))
            }
        }
    }
}

/// The name of the alternative of a value of a CHOICE as it is written,
/// `name : value` (X.680 29.11), or `None` if it is a value of an open
/// type, of which a type is before the colon.
fn alternative_of(text: &str) -> Option<String> {
    let (name, _) = text.split_once(':')?;
    let name = name.trim();

    (name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
    .then(|| name.to_string())
}

/// A constraint in parentheses.
fn constraint(i: &mut Input) -> R<RawConstraint> {
    lit(i, "(")?;
    let constraint = commit(constraint_spec(i))?;
    commit(lit(i, ")"))?;

    Ok(constraint)
}

fn constraint_spec(i: &mut Input) -> R<RawConstraint> {
    let checkpoint = i.checkpoint();

    if let Some(constraint) = general_constraint(i)? {
        return Ok(constraint);
    }

    i.reset(&checkpoint);

    element_set_specs(i)
}

/// A user defined constraint, a table constraint or a contents
/// constraint (X.682 9, 10, 11).
fn general_constraint(i: &mut Input) -> R<Option<RawConstraint>> {
    if kw(i, "CONSTRAINED BY").is_ok() {
        commit(balanced_braces(i))?;

        return Ok(Some(RawConstraint::UserDefined));
    }

    if kw(i, "CONTAINING").is_ok() {
        let type_ = commit(parse_type(i))?;
        let mut encoded_by = false;

        if kw(i, "ENCODED BY").is_ok() || kw(i, "ENCODED_BY").is_ok() {
            commit(value_tokens(i))?;
            encoded_by = true;
        }

        return Ok(Some(RawConstraint::Contents {
            type_: Some(type_),
            encoded_by,
        }));
    }

    if kw(i, "ENCODED BY").is_ok() || kw(i, "ENCODED_BY").is_ok() {
        commit(value_tokens(i))?;

        return Ok(Some(RawConstraint::Contents {
            type_: None,
            encoded_by: true,
        }));
    }

    if peek_char_ws(i) == Some('{') {
        let checkpoint = i.checkpoint();

        if let Some(table) = table_constraint(i)? {
            return Ok(Some(RawConstraint::Table(table)));
        }

        i.reset(&checkpoint);

        if object_set_members(i).is_ok() {
            // A component relation constraint has a second pair of
            // braces.
            let inner = i.checkpoint();

            if lit(i, "{").is_ok() {
                i.reset(&inner);
                commit(balanced_braces(i))?;
            } else {
                i.reset(&inner);
            }

            return Ok(Some(RawConstraint::Unsupported));
        }

        i.reset(&checkpoint);
    }

    Ok(None)
}

/// `{Set}` or `{Set}{@id, @id}`.
fn table_constraint(i: &mut Input) -> R<Option<TableConstraint>> {
    let checkpoint = i.checkpoint();

    if lit(i, "{").is_err() {
        return Ok(None);
    }

    let Ok((object_set, _)) = type_reference(i) else {
        i.reset(&checkpoint);

        return Ok(None);
    };

    if lit(i, "}").is_err() {
        i.reset(&checkpoint);

        return Ok(None);
    }

    let inner = i.checkpoint();

    if lit(i, "{").is_err() {
        i.reset(&inner);

        return Ok(Some(TableConstraint {
            object_set,
            component_ids: None,
        }));
    }

    let mut ids = Vec::new();

    loop {
        commit(lit(i, "@"))?;
        let mut id = String::new();

        while peek_char(i) == Some('.') {
            id.push('.');
            i.next_token();
        }

        id.push_str(&commit(identifier(i))?.0);
        ids.push(id);

        if lit(i, ",").is_err() {
            break;
        }
    }

    commit(lit(i, "}"))?;

    Ok(Some(TableConstraint {
        object_set,
        component_ids: Some(ids),
    }))
}

fn peek_char_ws(i: &mut Input) -> Option<char> {
    ws(i);

    peek_char(i)
}

fn element_set_specs(i: &mut Input) -> R<RawConstraint> {
    let root = element_set_spec(i)?;
    let mut extensible = false;
    let mut additions = None;

    if lit(i, ",").is_ok() {
        commit(lit(i, "..."))?;
        extensible = true;

        if lit(i, ",").is_ok() {
            additions = Some(commit(element_set_spec(i))?);
        }
    }

    Ok(RawConstraint::Specs {
        root,
        extensible,
        additions,
    })
}

/// `ALL EXCEPT` a set, or unions of intersections of elements, of which an
/// intersection binds closer than a union and an exclusion closer than
/// both (X.680 50.1).
fn element_set_spec(i: &mut Input) -> R<RawSet> {
    if kw(i, "ALL").is_ok() {
        commit(kw(i, "EXCEPT"))?;
        let exclusions = commit(elements(i))?;

        return Ok(RawSet::All(Box::new(exclusions)));
    }

    unions(i)
}

/// Sets with a mark between them, of which a mark that is not followed by
/// a set is not part of them.
fn marked_sets(
    i: &mut Input,
    marks: &[&'static str],
    keyword: &'static str,
    set: fn(&mut Input) -> R<RawSet>,
) -> R<Vec<RawSet>> {
    let mut sets = vec![set(i)?];

    loop {
        let checkpoint = i.checkpoint();

        if marks.iter().any(|mark| lit(i, mark).is_ok()) || kw(i, keyword).is_ok() {
            match set(i) {
                Ok(more) => sets.push(more),
                Err(ErrMode::Backtrack(_)) => {
                    i.reset(&checkpoint);
                    break;
                }
                Err(error) => return Err(error),
            }
        } else {
            i.reset(&checkpoint);
            break;
        }
    }

    Ok(sets)
}

fn unions(i: &mut Input) -> R<RawSet> {
    let mut sets = marked_sets(i, &["|"], "UNION", intersections)?;

    Ok(if sets.len() == 1 {
        sets.pop().unwrap()
    } else {
        RawSet::Union(sets)
    })
}

fn intersections(i: &mut Input) -> R<RawSet> {
    let mut sets = marked_sets(i, &["^"], "INTERSECTION", intersection_elements)?;

    Ok(if sets.len() == 1 {
        sets.pop().unwrap()
    } else {
        RawSet::Intersection(sets)
    })
}

fn intersection_elements(i: &mut Input) -> R<RawSet> {
    let set = elements(i)?;
    let checkpoint = i.checkpoint();

    if kw(i, "EXCEPT").is_ok() {
        match elements(i) {
            Ok(exclusions) => return Ok(RawSet::Except(Box::new(set), Box::new(exclusions))),
            Err(ErrMode::Backtrack(_)) => i.reset(&checkpoint),
            Err(error) => return Err(error),
        }
    } else {
        i.reset(&checkpoint);
    }

    Ok(set)
}

fn elements(i: &mut Input) -> R<RawSet> {
    let checkpoint = i.checkpoint();

    if lit(i, "(").is_ok() {
        let set = commit(nested(i, element_set_spec))?;
        commit(lit(i, ")"))?;

        return Ok(RawSet::Nested(Box::new(set)));
    }

    i.reset(&checkpoint);

    let before = i.checkpoint();

    match subtype_element(i) {
        Ok(element) => return Ok(RawSet::Element(element)),
        Err(ErrMode::Backtrack(_)) => i.reset(&before),
        Err(error) => return Err(error),
    }

    // An object, as an element of an object set.
    if peek_char_ws(i) == Some('{') {
        balanced_braces(i)?;

        return Ok(RawSet::Object);
    }

    let offset = here(i);

    fail(i, offset, "constraint")
}

/// A constraint in parentheses within a constraint, as that of a size or
/// of an inner constraint.
fn nested_constraint(i: &mut Input) -> R<RawConstraint> {
    constraint(i)
}

fn subtype_element(i: &mut Input) -> R<RawElement> {
    if lit(i, "...").is_ok() {
        return Ok(RawElement::Ellipsis);
    }

    if kw(i, "SIZE").is_ok() {
        return Ok(RawElement::Size(Box::new(commit(nested_constraint(i))?)));
    }

    if kw(i, "FROM").is_ok() {
        return Ok(RawElement::From(Box::new(commit(nested_constraint(i))?)));
    }

    if let Some(range) = value_range(i)? {
        return Ok(RawElement::Range(range));
    }

    if kw(i, "WITH COMPONENTS").is_ok() {
        let (partial, components) = commit(components_specification(i))?;

        return Ok(RawElement::WithComponents {
            partial,
            components,
        });
    }

    if kw(i, "WITH COMPONENT").is_ok() {
        return Ok(RawElement::WithComponent(Box::new(commit(
            nested_constraint(i),
        )?)));
    }

    let checkpoint = i.checkpoint();

    if let Ok(tokens) = value_tokens(i) {
        // A value of a CHOICE, or of an open type, is a single value too
        // (X.680 51.2), which is not read further, as one in braces.
        if tokens.second_is_colon {
            return Ok(RawElement::Braced(alternative_of(&tokens.text)));
        }

        return Ok(match tokens.first {
            Tok::Brace => RawElement::Braced(None),
            Tok::Null => RawElement::Null,
            _ => RawElement::Single(convert_number(tok_data(&tokens.first))),
        });
    }

    i.reset(&checkpoint);

    if kw(i, "PATTERN").is_ok() {
        let tokens = commit(value_tokens(i))?;

        return Ok(RawElement::Pattern(tok_data(&tokens.first)));
    }

    let includes = kw(i, "INCLUDES").is_ok();
    let type_ = parse_type(i)?;

    Ok(RawElement::Type { type_, includes })
}

/// `lower..upper`, with the ends that are not part of the range marked
/// by `<`.
fn value_range(i: &mut Input) -> R<Option<RangeItem>> {
    let checkpoint = i.checkpoint();

    // Digits and a dot, and then the separator: 1...2
    let digits = {
        let offset = here(i);
        let text = take_while_chars(i, |c| c.is_ascii_digit() || c == '-');

        if text.is_empty() {
            None
        } else {
            Some((text, offset))
        }
    };

    let mut lower: Option<(Data, bool)> = None;

    if let Some((text, _)) = &digits {
        let after_digits = i.checkpoint();

        if peek_char(i) == Some('.') && text.bytes().all(|b| b.is_ascii_digit()) {
            i.next_token();

            if lit(i, "..").is_ok() {
                lower = Some((
                    Data::Float(crate::source::nearest_double(text).unwrap_or(0.0)),
                    false,
                ));
            }
        }

        if lower.is_none() {
            i.reset(&after_digits);

            if lit(i, "..").is_ok()
                && convert_number(Data::Word(text.clone())) != Data::Word(text.clone())
            {
                lower = Some((convert_number(Data::Word(text.clone())), false));
            }
        }
    }

    if lower.is_none() {
        i.reset(&checkpoint);

        let bound = lower_endpoint(i);

        match bound {
            Ok(bound) => {
                if lit(i, "..").is_ok() {
                    lower = Some(bound);
                }
            }
            Err(ErrMode::Backtrack(_)) => {}
            Err(error) => return Err(error),
        }
    }

    let Some((lower, lower_excluded)) = lower else {
        i.reset(&checkpoint);

        return Ok(None);
    };

    // The separator is there, so the upper end has to be.
    let upper_excluded = lit(i, "<").is_ok();
    let upper = commit(upper_end_value(i))?;

    Ok(Some(RangeItem {
        lower,
        upper,
        lower_excluded,
        upper_excluded,
    }))
}

fn lower_endpoint(i: &mut Input) -> R<(Data, bool)> {
    let data = if kw(i, "MIN").is_ok() {
        Data::Word("MIN".to_string())
    } else {
        let tokens = value_tokens(i)?;

        if tokens.second_is_colon {
            return backtrack();
        }

        endpoint(&tokens)
    };

    let excluded = lit(i, "<").is_ok();

    Ok((data, excluded))
}

fn upper_end_value(i: &mut Input) -> R<Data> {
    if kw(i, "MAX").is_ok() {
        return Ok(Data::Word("MAX".to_string()));
    }

    let checkpoint = i.checkpoint();

    match value_tokens(i) {
        Ok(tokens) if !tokens.second_is_colon => Ok(endpoint(&tokens)),
        _ => {
            i.reset(&checkpoint);

            backtrack()
        }
    }
}

/// `convert_value_range_endpoint()` of the Python parser.
fn endpoint(tokens: &ValueTokens) -> Data {
    if let Some(numbers) = &tokens.quadruple {
        return Data::List(numbers.clone());
    }

    match &tokens.first {
        Tok::Word(text)
            if text.ends_with('.')
                && text
                    .trim_start_matches('-')
                    .trim_end_matches('.')
                    .bytes()
                    .all(|b| b.is_ascii_digit()) =>
        {
            Data::Float(crate::source::nearest_double(text.trim_end_matches('.')).unwrap_or(0.0))
        }
        first => tok_data(first),
    }
}

/// `{ name constraint presence, ... }`
/// The components of `WITH COMPONENTS`, and if it is partial, which it
/// is when it starts with `...`.
fn components_specification(i: &mut Input) -> R<(bool, Vec<RawComponent>)> {
    lit(i, "{")?;
    let mut components = Vec::new();
    let partial = lit(i, "...").is_ok();

    if partial {
        commit(lit(i, ","))?;
    }

    loop {
        let (name, _) = commit(identifier(i))?;
        let mut constraints = Vec::new();

        loop {
            let checkpoint = i.checkpoint();

            match constraint(i) {
                Ok(constraint) => constraints.push(constraint),
                Err(ErrMode::Backtrack(_)) => {
                    i.reset(&checkpoint);
                    break;
                }
                Err(error) => return Err(error),
            }
        }

        let mut presence = None;

        for word in ["PRESENT", "ABSENT", "OPTIONAL"] {
            if kw(i, word).is_ok() {
                presence = Some(word.to_string());
                break;
            }
        }

        components.push(RawComponent {
            name,
            constraints,
            presence,
        });

        if lit(i, ",").is_err() {
            break;
        }
    }

    commit(lit(i, "}"))?;

    Ok((partial, components))
}

/// `convert_inner_constraint()` of the Python parser: the constraints of
/// a component or of the elements of a `SEQUENCE OF`, just as those of
/// a type.
fn inner_constraint(items: Vec<Item>) -> ElementConstraint {
    let mut constrained = ElementConstraint::default();
    let mut restricted_to: Vec<Value> = Vec::new();

    fn flatten(items: Vec<Item>, out: &mut Vec<Item>) {
        for item in items {
            match item {
                Item::Nested(nested) => flatten(nested, out),
                other => out.push(other),
            }
        }
    }

    let mut flat = Vec::new();
    flatten(items, &mut flat);

    for item in flat {
        match item {
            Item::Ellipsis => restricted_to.push(Value::ExtensionMarker),
            Item::Size(values) => constrained.size = Some(values),
            Item::From(values) => constrained.permitted_alphabet = Some(values),
            Item::WithComponents(values) => constrained.with_components = Some(values),
            Item::WithComponent(element) => {
                constrained.with_component = Some(vec![Value::Element(Box::new(element))])
            }
            Item::Containing(type_) => constrained.containing = Some(Box::new(type_)),
            Item::Single(data) => {
                restricted_to.push(value_from_data(&data, Where::Constraint, None, false))
            }
            Item::Range(range) => restricted_to.push(range_value(&range, Where::Constraint)),
            Item::Type(type_) => restricted_to.push(Value::Type(Box::new(type_))),
            Item::Junk | Item::Ignored | Item::Table(_) | Item::Nested(_) => {}
        }
    }

    if !restricted_to.is_empty() {
        constrained.restricted_to = Some(restricted_to);
    }

    constrained
}

/// A type, with the constraints it is followed by.
///
/// A type is tried as a value of an open type and as the bounds of a
/// range before it is taken for one, at each element of a constraint,
/// which parsed `A(B(C(...` again three times at each level, and took
/// as long as three to the power of the depth. What it made at an offset
/// is kept, as it is the same each time.
pub fn parse_type(i: &mut Input) -> R<Type> {
    let start = i.current_token_start();

    if let Some(parsed) = i.state.types.get(&start).cloned() {
        LAST_FAILURE.with(|cell| cell.set(parsed.last_failure));
        i.next_slice(parsed.end - start);

        if let Some((message, offset)) = parsed.conversion {
            i.state.conversion_error = Some(message);
            i.state.conversion_offset = offset;
        }

        return parsed.result;
    }

    let checkpoint = i.checkpoint();
    let result = nested(i, parse_type_uncached);

    // A failure is where it started, as the parsers that try it go back.
    if result.is_err() {
        i.reset(&checkpoint);
    }

    let parsed = Parsed {
        result: result.clone(),
        end: i.current_token_start(),
        last_failure: LAST_FAILURE.with(|cell| cell.get()),
        conversion: match (&result, &i.state.conversion_error) {
            (Err(ErrMode::Cut(_)), Some(message)) => {
                Some((message.clone(), i.state.conversion_offset))
            }
            _ => None,
        },
    };

    i.state.types.insert(start, parsed);

    result
}

fn parse_type_uncached(i: &mut Input) -> R<Type> {
    let mut type_ = base_type(i)?;
    let mut constraints = Vec::new();

    loop {
        let checkpoint = i.checkpoint();

        match constraint(i) {
            Ok(constraint) => constraints.push(constraint),
            Err(ErrMode::Backtrack(_)) => {
                i.reset(&checkpoint);
                break;
            }
            Err(error) => return Err(error),
        }
    }

    apply_constraints(&mut type_, items_of(&constraints));

    if !constraints.is_empty() {
        type_.common.constraints = tree_of(&constraints);
    }

    Ok(type_)
}

/// Puts the constraints of a type where they belong, just as
/// `convert_type()` of the Python parser does.
fn apply_constraints(type_: &mut Type, items: Vec<Item>) {
    let mut restricted_to: Vec<Value> = Vec::new();
    let mut has_junk = false;
    // Only a field of an object class has a table.
    let table_wanted = type_.type_name().contains('&');

    for item in items {
        match item {
            Item::Ellipsis => {
                if !restricted_to.is_empty() {
                    restricted_to.push(Value::ExtensionMarker);
                }

                if let Some(size) = &mut type_.common.size {
                    size.push(Value::ExtensionMarker);
                }
            }
            Item::Size(values) => type_.common.size = Some(values),
            Item::From(values) => type_.common.permitted_alphabet = Some(values),
            Item::WithComponents(values) => type_.common.with_components = Some(values),
            Item::WithComponent(element) => {
                type_.common.with_component = Some(vec![Value::Element(Box::new(element))])
            }
            Item::Single(data) => {
                restricted_to.push(value_from_data(&data, Where::Constraint, None, false))
            }
            Item::Range(range) => restricted_to.push(range_value(&range, Where::Constraint)),
            Item::Type(contained) => restricted_to.push(Value::Type(Box::new(contained))),
            Item::Junk => has_junk = true,
            Item::Table(table) => {
                has_junk = true;

                if table_wanted && type_.common.table.is_none() {
                    type_.common.table = Some(table);
                }
            }
            Item::Containing(_) | Item::Ignored | Item::Nested(_) => {}
        }
    }

    if has_junk {
        restricted_to.clear();
    }

    if !restricted_to.is_empty() {
        type_.common.restricted_to = Some(restricted_to);
    }
}

// ----------------------------------------------------------------------
// Modules

/// `{ governor : name, name }` after the name of a parameterized
/// assignment.
fn parameter_list(i: &mut Input) -> R<Option<Vec<Parameter>>> {
    let checkpoint = i.checkpoint();

    if lit(i, "{").is_err() {
        i.reset(&checkpoint);

        return Ok(None);
    }

    let mut parameters = Vec::new();

    loop {
        let mut governor = None;
        let inner = i.checkpoint();

        match parse_type(i) {
            Ok(type_) if lit(i, ":").is_ok() => governor = Some(type_),
            Ok(_) | Err(ErrMode::Backtrack(_)) => i.reset(&inner),
            Err(error) => return Err(error),
        }

        let (name, _) = commit(reference(i))?;
        parameters.push(Parameter { name, governor });

        if lit(i, ",").is_err() {
            break;
        }
    }

    commit(lit(i, "}"))?;

    Ok(Some(parameters))
}

/// Rejects a name that is assigned already in the module: a reference
/// name is assigned once in a module (X.680 13.1).
/// Fails if `name` is assigned in `module` already, as a type, a class,
/// an object set, a value or an object; or else counts it as assigned,
/// as it is about to be.
fn assign_once(i: &mut Input, module: &Module, name: &str, offset: usize) -> R<()> {
    if !i.state.assigned.insert(name.to_string()) {
        return conversion_error_at(
            i,
            format!("'{}' is assigned twice in module '{}'", name, module.name),
            offset,
        );
    }

    Ok(())
}

// ----------------------------------------------------------------------
// Information objects

/// `&name` or `&Name`, as the name of a field.
fn field_reference(i: &mut Input) -> R<(String, usize)> {
    let offset = here(i);

    if peek_char(i) != Some('&') {
        return fail(i, offset, "&");
    }

    let checkpoint = i.checkpoint();
    i.next_token();

    match peek_char(i) {
        Some(c) if c.is_ascii_alphabetic() => {
            let name = take_while_chars(i, |c| c.is_ascii_alphanumeric() || c == '-');

            Ok((format!("&{name}"), offset))
        }
        _ => {
            i.reset(&checkpoint);

            fail(i, offset, "fieldname")
        }
    }
}

/// Whether what is next ends the specification of a field of a class
/// whose name is all there is of it, as `&Type` is.
fn ends_field_name(i: &mut Input) -> bool {
    let checkpoint = i.checkpoint();
    let ends = matches!(peek_char_ws(i), Some(',' | '}'))
        || kw(i, "OPTIONAL").is_ok()
        || kw(i, "DEFAULT").is_ok();

    i.reset(&checkpoint);

    ends
}

/// The name of a type that is a name alone, as is that of a class.
pub(crate) fn bare_reference(type_: &Type) -> Option<String> {
    match &type_.body {
        Body::Referenced(name) if !name.contains('.') && type_.common == Common::default() => {
            Some(name.clone())
        }
        _ => None,
    }
}

/// A field of a class (X.681 9): a type field `&Type`, a value field
/// `&value Type`, an object field `&object CLASS` or an object-set field
/// `&Objects CLASS`. Whether the name after a field is that of a class
/// or of a type is told once all modules are parsed, in objects.rs, and
/// so is the default of an object field or an object-set field.
fn class_field(i: &mut Input, class: &str) -> R<ObjectClassField> {
    let (name, offset) = field_reference(i)?;
    let is_upper = name[1..].starts_with(|c: char| c.is_ascii_uppercase());
    let mut field = ObjectClassField {
        name,
        type_: Type::new(Body::Builtin("OpenType".to_string())),
        location: offset_location(i, offset),
        pragmas: Vec::new(),
        class_name: None,
        optional: false,
        unique: false,
        default: None,
        source: Source {
            offset: Some(offset),
            ..Source::default()
        },
    };

    // `&value &Type` and `&Values &Type`.
    if peek_char_ws(i) == Some('&') {
        let (other, _) = commit(field_reference(i))?;

        return conversion_error_at(
            i,
            format!(
                "Field '{}' of class '{class}' has the type of field '{other}', which is not supported",
                field.name
            ),
            offset,
        );
    }

    let is_type_field = is_upper && ends_field_name(i);

    // Anything but `&Type` has something after its name.
    if !is_type_field && is_upper && kw(i, "UNIQUE").is_ok() {
        return conversion_error_at(
            i,
            format!(
                "Field '{}' of class '{class}' is a type field, which cannot be UNIQUE",
                field.name
            ),
            offset,
        );
    } else if !is_type_field {
        field.type_ = commit(parse_type(i))?;

        // `&Values Type`, which only a class after it would make an
        // object-set field. That a name is one is told later.
        if is_upper && bare_reference(&field.type_).is_none() {
            return value_set_field(i, &field, class);
        }

        if !is_upper && kw(i, "UNIQUE").is_ok() {
            field.unique = true;
        }
    }

    if kw(i, "OPTIONAL").is_ok() {
        field.optional = true;
    } else if kw(i, "DEFAULT").is_ok() {
        let default_offset = here(i);
        field.source.default_offset = Some(default_offset);

        field.default = Some(if is_type_field {
            Value::Type(Box::new(commit(type_setting(i))?))
        } else if is_upper {
            // The objects of a class not known yet, which are read
            // again with it.
            let checkpoint = i.checkpoint();

            match object_set_members(i) {
                Ok(members) => Value::ObjectSet(members),
                Err(ErrMode::Backtrack(_)) => {
                    i.reset(&checkpoint);
                    commit(balanced_braces(i))?;

                    Value::UnsupportedValue
                }
                Err(error) => return Err(error),
            }
        } else {
            // A value, or an object of a class not known yet, which is
            // read again with it, and its depth told then.
            let read_again = std::mem::replace(&mut i.state.read_again, true);
            let tokens = value_tokens(i);

            i.state.read_again = read_again;

            setting_value(&commit(tokens)?)
        });
    }

    Ok(field)
}

/// The error of a value-set field, `&Values Type`, which is not
/// supported.
pub(crate) fn value_set_field<T>(i: &mut Input, field: &ObjectClassField, class: &str) -> R<T> {
    conversion_error_at(
        i,
        format!(
            "Field '{}' of class '{class}' is a value-set field, which is not supported",
            field.name
        ),
        field.source.offset.unwrap_or_default(),
    )
}

/// A value as it looks, without a type: a setting or a default of a
/// field of a class not known yet, which is read again with the type of
/// the field once it is (`typed_value()`).
fn setting_value(tokens: &ValueTokens) -> Value {
    value_from_data(
        &convert_number(tok_data(&tokens.first)),
        Where::Value,
        None,
        false,
    )
}

/// The type of a type setting: a type, or `Module.Type`, a type of
/// another module (X.680 14.6), which is the type with the name of its
/// module in `module_name`, with a tag before it if it has one, as
/// `[1] INTEGER`, as anywhere a type is.
fn type_setting(i: &mut Input) -> R<Type> {
    let prefixes = prefixes(i)?;

    prefixes.refuse_instructions(i, "the type of a field of an object")?;

    let mut type_ = untagged_type_setting(i)?;

    prefixes.apply(&mut type_);

    Ok(type_)
}

/// `type_setting()` without its tag.
fn untagged_type_setting(i: &mut Input) -> R<Type> {
    let checkpoint = i.checkpoint();

    if let Ok((module, _)) = type_reference(i) {
        if peek_char(i) == Some('.') {
            i.next_token();

            if peek_char(i).is_some_and(|c| c.is_ascii_uppercase()) {
                match parse_type(i) {
                    Ok(mut type_) if matches!(type_.body, Body::Referenced(ref name) if !name.contains('.')) =>
                    {
                        type_.common.module_name = Some(module);

                        return Ok(type_);
                    }
                    Ok(_) | Err(ErrMode::Backtrack(_)) => {}
                    Err(error) => return Err(error),
                }
            }
        }
    }

    i.reset(&checkpoint);

    parse_type(i)
}

/// The words, commas and field names of `WITH SYNTAX { ... }`, with the
/// optional groups in brackets as groups.
fn syntax_list(i: &mut Input) -> R<Vec<SyntaxToken>> {
    commit(lit(i, "{"))?;
    let mut groups: Vec<Vec<SyntaxToken>> = vec![Vec::new()];
    let mut count = 0;

    loop {
        if lit(i, "[").is_ok() {
            groups.push(Vec::new());
        } else if lit(i, "]").is_ok() {
            if groups.len() == 1 {
                let offset = here(i);

                return commit(fail(i, offset, "]"));
            }

            let group = groups.pop().unwrap();
            groups
                .last_mut()
                .unwrap()
                .push(SyntaxToken::Optional(group));
        } else if lit(i, ",").is_ok() {
            groups
                .last_mut()
                .unwrap()
                .push(SyntaxToken::Word(",".to_string()));
        } else if let Ok(word) = word(i) {
            groups.last_mut().unwrap().push(SyntaxToken::Word(word));
        } else {
            break;
        }

        count += 1;
    }

    if count == 0 || groups.len() != 1 {
        let offset = here(i);

        return commit(fail(i, offset, "syntax"));
    }

    commit(lit(i, "}"))?;

    Ok(groups.pop().unwrap())
}

fn class_definition(i: &mut Input, name: String, offset: usize) -> R<ObjectClassAssignment> {
    kw(i, "CLASS")?;
    commit(lit(i, "{"))?;
    let mut fields = Vec::new();

    loop {
        fields.push(commit(class_field(i, &name))?);

        if lit(i, ",").is_err() {
            break;
        }
    }

    commit(lit(i, "}"))?;
    let mut syntax = None;

    if kw(i, "WITH SYNTAX").is_ok() {
        syntax = Some(syntax_list(i)?);
    }

    Ok(ObjectClassAssignment {
        name,
        fields,
        syntax,
        location: offset_location(i, offset),
        pragmas: Vec::new(),
        parameters: None,
        source: Source::default(),
    })
}

/// What an object is, as found: the fields of its class, or its text.
fn object(i: &mut Input) -> R<RawData> {
    let begin = here(i);

    if peek_char(i) != Some('{') {
        return fail(i, begin, "{");
    }

    let checkpoint = i.checkpoint();

    // The fields of the class, `{ &id 1, &Type INTEGER }`.
    if let Ok(fields) = default_syntax(i) {
        return Ok(RawData::Fields(fields));
    }

    i.reset(&checkpoint);
    balanced_braces(i)?;
    let text = text_since(i, begin);
    let inner = text[1..text.len() - 1].trim().to_string();

    // Only words, commas, settings and what is in parentheses are an
    // object given with the syntax of its class.
    if !is_defined_syntax(&inner) {
        i.reset(&checkpoint);

        return fail(i, begin, "object");
    }

    Ok(RawData::DefinedSyntax(inner))
}

/// Whether the text of an object is made of the tokens of the syntax of a
/// class: words, commas, strings, things in braces and in parentheses.
/// A word may be `Module.Type`.
fn is_defined_syntax(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;

    let skip_balanced = |at: &mut usize, open: char, close: char| -> bool {
        let mut depth = 0;

        while *at < chars.len() {
            let c = chars[*at];
            *at += 1;

            if c == open {
                depth += 1;
            } else if c == close {
                depth -= 1;

                if depth == 0 {
                    return true;
                }
            } else if c == '"' || c == '\'' {
                while *at < chars.len() && chars[*at] != c {
                    *at += 1;
                }

                *at += 1;
            }
        }

        false
    };

    while at < chars.len() {
        let c = chars[at];

        if c.is_whitespace() || c == ',' {
            at += 1;
        } else if c == '"' || c == '\'' {
            at += 1;

            while at < chars.len() && chars[at] != c {
                at += 1;
            }

            if at >= chars.len() {
                return false;
            }

            at += 1;

            // The B or H of a bit string or a hexadecimal string.
            if c == '\'' && at < chars.len() && (chars[at] == 'B' || chars[at] == 'H') {
                at += 1;
            }
        } else if c == '{' {
            if !skip_balanced(&mut at, '{', '}') {
                return false;
            }
        } else if c == '(' {
            if !skip_balanced(&mut at, '(', ')') {
                return false;
            }
        } else if c == '[' {
            // A tag of a type, as `[1] INTEGER`.
            if !skip_balanced(&mut at, '[', ']') {
                return false;
            }
        } else if c.is_ascii_graphic() && !",(){}[].:=;\"|".contains(c) {
            loop {
                while at < chars.len()
                    && chars[at].is_ascii_graphic()
                    && !",(){}[].:=;\"|".contains(chars[at])
                {
                    at += 1;
                }

                // `Module.Type` and `CLASS.&field` are one word.
                if at + 1 < chars.len()
                    && chars[at] == '.'
                    && (chars[at + 1].is_ascii_uppercase() || chars[at + 1] == '&')
                {
                    at += 1;
                } else {
                    break;
                }
            }
        } else {
            return false;
        }
    }

    true
}

fn default_syntax(i: &mut Input) -> R<Vec<ObjectField>> {
    lit(i, "{")?;
    let mut fields = Vec::new();

    loop {
        let (name, _) = field_reference(i)?;
        let setting = if peek_char_ws(i).is_some_and(|c| c.is_ascii_uppercase()) {
            let checkpoint = i.checkpoint();

            match parse_type(i) {
                Ok(type_) => Value::Type(Box::new(type_)),
                Err(ErrMode::Backtrack(_)) => {
                    i.reset(&checkpoint);

                    return backtrack();
                }
                Err(error) => return Err(error),
            }
        } else {
            let tokens = value_tokens(i)?;

            if matches!(tokens.first, Tok::Brace) {
                return backtrack();
            }

            setting_value(&tokens)
        };

        fields.push(ObjectField { name, setting });

        if lit(i, ",").is_err() {
            break;
        }
    }

    lit(i, "}")?;

    Ok(fields)
}

fn raw_to_value(raw: RawData) -> Value {
    match raw {
        RawData::Fields(fields) => Value::Object(fields),
        RawData::DefinedSyntax(text) => Value::UnresolvedObject(text),
        RawData::Data(_) => Value::UnsupportedValue,
    }
}

/// One element of an object set: an object, or the name of an object or
/// of an object set.
fn object_set_element(i: &mut Input) -> R<Value> {
    if peek_char_ws(i) == Some('{') {
        return Ok(raw_to_value(object(i)?));
    }

    if peek_char_ws(i).is_some_and(|c| c.is_ascii_alphabetic()) {
        let name = if peek_char(i).is_some_and(|c| c.is_ascii_uppercase()) {
            type_reference(i)?.0
        } else {
            identifier(i)?.0
        };

        // A name given actual parameters, as `Set{o}`, and objects of
        // objects, as `o.&Errors` (X.681 15), which are not supported.
        if peek_char(i) == Some('{') {
            commit(actual_parameters(i))?;

            return Ok(Value::UnsupportedValue);
        }

        if i.starts_with(".&") {
            i.next_token();
            commit(field_reference(i))?;

            while i.starts_with(".&") {
                i.next_token();
                commit(field_reference(i))?;
            }

            return Ok(Value::UnsupportedValue);
        }

        return Ok(Value::Str(name));
    }

    let offset = here(i);

    fail(i, offset, "object")
}

/// Elements separated by `|` or `UNION`.
fn object_set_elements(
    i: &mut Input,
    element: &mut impl FnMut(&mut Input) -> R<Value>,
) -> R<Vec<Value>> {
    let mut members = vec![object_set_intersection(i, element)?];

    loop {
        let checkpoint = i.checkpoint();

        if lit(i, "|").is_ok() || kw(i, "UNION").is_ok() {
            match object_set_intersection(i, element) {
                Ok(member) => members.push(member),
                Err(ErrMode::Backtrack(_)) => {
                    i.reset(&checkpoint);
                    break;
                }
                Err(error) => return Err(error),
            }
        } else {
            i.reset(&checkpoint);
            break;
        }
    }

    Ok(members)
}

/// An element of an object set, or elements with `^`, `INTERSECTION`
/// or `EXCEPT` between them, or `ALL EXCEPT` an element (X.680 50.1),
/// which are not supported: they are read, and are an
/// `UnsupportedValue`.
fn object_set_intersection(
    i: &mut Input,
    element: &mut impl FnMut(&mut Input) -> R<Value>,
) -> R<Value> {
    let checkpoint = i.checkpoint();

    if kw(i, "ALL").is_ok() {
        if kw(i, "EXCEPT").is_ok() {
            element(i)?;

            return Ok(Value::UnsupportedValue);
        }

        i.reset(&checkpoint);
    }

    let mut member = element(i)?;

    loop {
        let checkpoint = i.checkpoint();

        if lit(i, "^").is_ok() || kw(i, "INTERSECTION").is_ok() || kw(i, "EXCEPT").is_ok() {
            match element(i) {
                Ok(_) => member = Value::UnsupportedValue,
                Err(ErrMode::Backtrack(_)) => {
                    i.reset(&checkpoint);
                    break;
                }
                Err(error) => return Err(error),
            }
        } else {
            i.reset(&checkpoint);
            break;
        }
    }

    Ok(member)
}

/// `{ member | member, ... }` of an object set.
fn object_set_members(i: &mut Input) -> R<Vec<Value>> {
    object_set_members_with(i, &mut object_set_element)
}

/// `{ member | member, ... }` of an object set, whose members `element`
/// reads.
fn object_set_members_with(
    i: &mut Input,
    element: &mut impl FnMut(&mut Input) -> R<Value>,
) -> R<Vec<Value>> {
    lit(i, "{")?;
    let mut members: Vec<Value> = Vec::new();

    if lit(i, "...").is_ok() {
        members.push(Value::ExtensionMarker);
    } else {
        members.extend(object_set_elements(i, element)?);

        let checkpoint = i.checkpoint();

        if lit(i, ",").is_ok() && lit(i, "...").is_ok() {
            members.push(Value::ExtensionMarker);
        } else {
            i.reset(&checkpoint);
            lit(i, "}")?;

            return Ok(members);
        }
    }

    let checkpoint = i.checkpoint();

    if lit(i, ",").is_ok() {
        match object_set_elements(i, element) {
            Ok(more) => members.extend(more),
            Err(ErrMode::Backtrack(_)) => i.reset(&checkpoint),
            Err(error) => return Err(error),
        }
    }

    lit(i, "}")?;

    Ok(members)
}

fn object_set(i: &mut Input) -> R<Vec<Value>> {
    commit(object_set_members(i))
}

/// The names of dummy parameters, which a value by reference may be.
fn dummies_of(parameters: &Option<Vec<Parameter>>) -> Vec<String> {
    parameters
        .iter()
        .flatten()
        .map(|parameter| parameter.name.clone())
        .collect()
}

fn assignment(i: &mut Input, module: &mut Module) -> R<()> {
    ws(i);
    let checkpoint = i.checkpoint();

    if peek_char(i).is_some_and(|c| c.is_ascii_uppercase()) {
        let (name, offset) = type_reference(i)?;
        let parameters = parameter_list(i)?;

        i.state.dummies = dummies_of(&parameters);

        if lit(i, "::=").is_err() {
            // An object set: Name CLASS ::= { ... }, or of a class given
            // actual parameters, Name CLASS{...} ::= { ... }.
            if let Ok((class_name, _)) = object_class_reference(i) {
                let before = i.checkpoint();
                let actual_parameters = match actual_parameters(i) {
                    Ok(actual) => Some(actual),
                    Err(ErrMode::Backtrack(_)) => {
                        i.reset(&before);
                        None
                    }
                    Err(error) => return Err(error),
                };

                if lit(i, "::=").is_ok() {
                    let members_offset = here(i);
                    let members = commit(object_set(i))?;
                    let assignment = ObjectSetAssignment {
                        name: name.clone(),
                        class_name,
                        members,
                        location: offset_location(i, offset),
                        pragmas: Vec::new(),
                        parameters,
                        actual_parameters,
                        source: Source {
                            offset: Some(members_offset),
                            ..Source::default()
                        },
                    };

                    assign_once(i, module, &name, offset)?;
                    module.object_sets.push(assignment);

                    return Ok(());
                }
            }

            i.reset(&checkpoint);
            type_reference(i)?;
            let _ = parameter_list(i)?;
            let offset = here(i);

            return commit(fail(i, offset, "::="));
        }

        let after_assign = i.checkpoint();

        if kw(i, "CLASS").is_ok() {
            i.reset(&after_assign);
            let mut class = class_definition(i, name.clone(), offset)?;
            class.parameters = parameters;
            assign_once(i, module, &name, offset)?;
            module.object_classes.push(class);

            return Ok(());
        }

        let prefixes = commit(prefixes(i))?;
        let mut type_ = commit(parse_type(i))?;

        prefixes.apply(&mut type_);
        type_.common.parameters = parameters;

        let assignment = TypeAssignment {
            name: name.clone(),
            type_,
            location: offset_location(i, offset),
            pragmas: Vec::new(),
        };

        assign_once(i, module, &name, offset)?;
        module.types.push(assignment);

        return Ok(());
    }

    let (name, offset) = value_reference(i)?;
    let parameters = parameter_list(i)?;

    i.state.dummies = dummies_of(&parameters);

    // An object: name CLASS ::= { ... }
    let after_name = i.checkpoint();

    if let Ok((class_name, _)) = object_class_reference(i) {
        if lit(i, "::=").is_ok() && peek_char_ws(i) == Some('{') {
            let object_offset = here(i);

            if let Ok(object) = object(i) {
                let assignment = RawValue {
                    name: name.clone(),
                    value: object,
                    location: offset_location(i, offset),
                    pragmas: Vec::new(),
                    actual_parameters: None,
                    // A value in braces of a type, which is read again as
                    // one once all is parsed, if no class has the name.
                    source: Source {
                        offset: Some(object_offset),
                        type_: Some(Box::new(Type::new(Body::Referenced(class_name.clone())))),
                        parameterized: parameters.is_some(),
                        ..Source::default()
                    },
                    type_name: class_name,
                    parameters,
                };

                assign_once(i, module, &name, offset)?;
                module.raw_values.push(assignment);

                return Ok(());
            }
        }
    }

    i.reset(&after_name);
    let type_ = commit(parse_type(i))?;
    commit(lit(i, "::="))?;
    let value_offset = here(i);
    let braced = peek_char(i) == Some('{');
    let tokens = commit(spanning_value_tokens(i))?;
    let type_name = type_.type_name();
    let data = convert_value(&tokens, Some(&type_name));
    let actual_parameters = type_.common.actual_parameters.clone();
    let assignment = RawValue {
        name: name.clone(),
        type_name,
        value: RawData::Data(data),
        location: offset_location(i, offset),
        pragmas: Vec::new(),
        source: Source {
            offset: braced.then_some(value_offset),
            parameterized: parameters.is_some(),
            written: Some(tokens.text.clone()),
            type_: Some(Box::new(type_)),
            ..Source::default()
        },
        parameters,
        actual_parameters,
    };

    assign_once(i, module, &name, offset)?;
    module.raw_values.push(assignment);

    Ok(())
}

/// `[a-z][a-zA-Z0-9-]*`
fn value_reference(i: &mut Input) -> R<(String, usize)> {
    identifier(i)
}

/// A reference to a type, a value, an object class, an object or an
/// object set, as in a list of symbols.
fn reference(i: &mut Input) -> R<(String, usize)> {
    first(i, &[type_reference, value_reference])
}

/// `Name` or `Name{}`, of which the braces are symbols too.
fn symbol(i: &mut Input) -> R<Vec<String>> {
    let (name, _) = reference(i)?;
    let mut symbols = vec![name];
    let checkpoint = i.checkpoint();

    if lit(i, "{").is_ok() && lit(i, "}").is_ok() {
        symbols.push("{".to_string());
        symbols.push("}".to_string());
    } else {
        i.reset(&checkpoint);
    }

    Ok(symbols)
}

fn symbol_list(i: &mut Input) -> R<Vec<String>> {
    let mut symbols = symbol(i)?;

    loop {
        let checkpoint = i.checkpoint();

        if lit(i, ",").is_err() {
            break;
        }

        match symbol(i) {
            Ok(symbol) => symbols.extend(symbol),
            Err(ErrMode::Backtrack(_)) => {
                i.reset(&checkpoint);
                break;
            }
            Err(error) => return Err(error),
        }
    }

    Ok(symbols)
}

/// The components of an object identifier, in braces.
fn object_identifier_components(i: &mut Input) -> R<()> {
    lit(i, "{")?;
    let mut components = 0;

    loop {
        let checkpoint = i.checkpoint();

        if number(i).is_ok() {
        } else if let Ok(_) = identifier(i) {
            let inner = i.checkpoint();

            if lit(i, "(").is_ok() {
                if number(i).is_err() && identifier(i).is_err() {
                    let offset = here(i);

                    return commit(fail(i, offset, "number"));
                }

                commit(lit(i, ")"))?;
            } else {
                i.reset(&inner);
            }
        } else if let Ok(_) = type_reference(i) {
            // Module.value
            commit(lit(i, "."))?;
            commit(identifier(i))?;
        } else {
            i.reset(&checkpoint);
            break;
        }

        components += 1;
    }

    lit(i, "}")?;

    if components == 0 {
        return backtrack();
    }

    Ok(())
}

/// What follows the name of a module in an import or its definition: an
/// object identifier, or a value reference that is not the start of the
/// next list of symbols.
fn assigned_identifier(i: &mut Input) {
    let checkpoint = i.checkpoint();

    if object_identifier_components(i).is_ok() {
        return;
    }

    i.reset(&checkpoint);

    if identifier(i).is_ok() {
        let after = i.checkpoint();

        if lit(i, ",").is_ok() || kw(i, "FROM").is_ok() {
            i.reset(&checkpoint);
        } else {
            i.reset(&after);
        }

        return;
    }

    i.reset(&checkpoint);
}

fn imports(i: &mut Input, module: &mut Module) -> R<()> {
    if kw(i, "EXPORTS").is_ok() {
        if kw(i, "ALL").is_err() {
            commit(symbol_list(i))?;

            while let Ok(_) = {
                let checkpoint = i.checkpoint();
                let result = symbol_list(i);

                if result.is_err() {
                    i.reset(&checkpoint);
                }

                result
            } {}
        }

        commit(lit(i, ";"))?;
    }

    if kw(i, "IMPORTS").is_err() {
        return Ok(());
    }

    loop {
        let checkpoint = i.checkpoint();
        let symbols = match symbol_list(i) {
            Ok(symbols) => symbols,
            Err(ErrMode::Backtrack(_)) => {
                i.reset(&checkpoint);
                break;
            }
            Err(error) => return Err(error),
        };

        if kw(i, "FROM").is_err() {
            i.reset(&checkpoint);
            break;
        }

        let from = commit(module_reference(i))?;
        assigned_identifier(i);

        if kw(i, "WITH SUCCESSORS").is_err() {
            let _ = kw(i, "WITH DESCENDANTS");
        }

        match module
            .imports
            .iter_mut()
            .find(|import| import.module == from)
        {
            Some(import) => {
                // list(set(...)) of Python: each symbol once.
                for symbol in symbols {
                    if !import.symbols.contains(&symbol) {
                        import.symbols.push(symbol);
                    }
                }

                import.symbols.sort();
            }
            None => {
                let mut symbols = symbols;
                symbols.sort();
                module.imports.push(Import {
                    module: from,
                    symbols,
                });
            }
        }
    }

    commit(lit(i, ";"))?;

    Ok(())
}

pub fn parse_modules(i: &mut Input) -> R<Vec<Module>> {
    let mut modules = Vec::new();

    loop {
        let start = here(i);

        if peek_char(i).is_none() {
            break;
        }

        let (name, offset) = commit(module_reference_at(i))?;

        i.state.module = modules.len();

        if modules.iter().any(|module: &Module| module.name == name) {
            return conversion_error_at(i, format!("Module '{name}' is defined twice"), offset);
        }

        if lit(i, "{").is_ok() {
            // The definitive identifier of the module.
            let mut components = 0;

            loop {
                let checkpoint = i.checkpoint();

                if number(i).is_ok() {
                } else if identifier(i).is_ok() {
                    let inner = i.checkpoint();

                    if lit(i, "(").is_ok() {
                        commit(number(i))?;
                        commit(lit(i, ")"))?;
                    } else {
                        i.reset(&inner);
                    }
                } else {
                    i.reset(&checkpoint);
                    break;
                }

                components += 1;
            }

            if components == 0 {
                let offset = here(i);

                return commit(fail(i, offset, "identifier"));
            }

            commit(lit(i, "}"))?;
        }

        commit(kw(i, "DEFINITIONS"))?;
        i.state.assigned.clear();
        let mut module = Module {
            name,
            location: offset_location(i, start),
            ..Module::default()
        };

        // The default encoding reference (X.680 13.5), which is TAG if it
        // is not given, or JER. Any other is of encoding instructions that
        // are not supported.
        i.state.encoding_default = None;

        if let Some((reference, offset)) = quietly(i, |i| {
            let reference = encoding_reference(i)?;
            kw(i, "INSTRUCTIONS")?;

            Ok(reference)
        }) {
            match reference.as_str() {
                "TAG" => {}
                "JER" => {
                    i.state.encoding_default = Some(reference.clone());
                    module.encoding_default = Some(reference);
                }
                _ => {
                    return conversion_error_at(
                        i,
                        format!(
                            "Module '{}' has the default encoding reference '{reference} \
                             INSTRUCTIONS', of encoding instructions of {reference}, and \
                             encoding instructions of {reference} are not supported (X.680 \
                             13.5)",
                            module.name
                        ),
                        offset,
                    );
                }
            }
        }

        if kw(i, "AUTOMATIC").is_ok() {
            module.tags = Some("AUTOMATIC".to_string());
            commit(kw(i, "TAGS"))?;
        } else if kw(i, "EXPLICIT").is_ok() {
            module.tags = Some("EXPLICIT".to_string());
            commit(kw(i, "TAGS"))?;
        } else if kw(i, "IMPLICIT").is_ok() {
            module.tags = Some("IMPLICIT".to_string());
            commit(kw(i, "TAGS"))?;
        }

        if kw(i, "EXTENSIBILITY IMPLIED").is_ok() {
            module.extensibility_implied = true;
        }

        commit(lit(i, "::="))?;
        commit(kw(i, "BEGIN"))?;
        imports(i, &mut module)?;

        loop {
            // The encoding control sections, which are last (X.680 54.1).
            if encoding_control_sections(i, &mut module)? {
                break;
            }

            let checkpoint = i.checkpoint();

            match assignment(i, &mut module) {
                Ok(()) => {}
                Err(ErrMode::Backtrack(_)) => {
                    i.reset(&checkpoint);
                    break;
                }
                Err(error) => return Err(error),
            }
        }

        commit(kw(i, "END"))?;
        modules.push(module);
    }

    Ok(modules)
}

/// The encoding control sections, `ENCODING-CONTROL JER ...`, before
/// `END` (X.680 54.1), if there are any. `ENCODING-CONTROL` is a reserved
/// word (X.680 12.38), which is followed by an encoding reference, each
/// one other than TAG and of one section only (X.680 54.3, 54.4). That of
/// JER has the targeted JER encoding instructions of the module (X.697
/// 11); those of the others are not supported.
fn encoding_control_sections(i: &mut Input, module: &mut Module) -> R<bool> {
    let mut found = false;

    while let Some(offset) = quietly(i, |i| {
        let offset = here(i);
        kw(i, "ENCODING-CONTROL")?;

        Ok(offset)
    }) {
        let (reference, _) = commit(encoding_reference(i))?;

        match reference.as_str() {
            "TAG" => {
                return conversion_error_at(
                    i,
                    "The encoding reference of an encoding control section shall not be TAG \
                     (X.680 54.3)"
                        .to_string(),
                    offset,
                );
            }
            "JER" if found_jer(module) => {
                return conversion_error_at(
                    i,
                    "Module has two encoding control sections of JER, and a module has one of \
                     an encoding reference at most (X.680 54.4)"
                        .to_string(),
                    offset,
                );
            }
            "JER" => {
                let start = here(i);

                // The section is not empty (X.697 11.1).
                if peek_char(i) != Some('[') {
                    return commit(fail(i, start, "["));
                }

                while peek_char_ws(i) == Some('[') {
                    module.encoding_control.push(targeted_instruction(i)?);
                }
            }
            _ => {
                return conversion_error_at(
                    i,
                    format!(
                        "The encoding control section 'ENCODING-CONTROL {reference}' assigns \
                         encoding instructions of {reference}, and encoding instructions of \
                         {reference} are not supported (X.680 54)"
                    ),
                    offset,
                );
            }
        }

        found = true;
    }

    Ok(found)
}

fn found_jer(module: &Module) -> bool {
    !module.encoding_control.is_empty()
}

/// A targeted JER encoding instruction, `[instruction] targets` (X.697
/// 11.1, 12).
fn targeted_instruction(i: &mut Input) -> R<crate::ast::TargetedInstruction> {
    use crate::ast::JerTarget;

    commit(lit(i, "["))?;

    let instruction = commit(jer_instruction(i))?;

    commit(lit(i, "]"))?;

    let mut targets = Vec::new();

    loop {
        let offset = here(i);
        let target = if kw(i, "ALL").is_ok() {
            match quietly(i, |i| kw(i, "IMPORTS")) {
                Some(()) => {
                    commit(kw(i, "FROM"))?;
                    JerTarget::ImportsFrom(commit(module_reference_at(i))?.0)
                }
                None => JerTarget::All,
            }
        } else if kw(i, "CHOICE").is_ok() {
            JerTarget::Builtin("CHOICE".to_string())
        } else if kw(i, "ENUMERATED").is_ok() {
            JerTarget::Builtin("ENUMERATED".to_string())
        } else if kw(i, "OCTET").is_ok() {
            commit(kw(i, "STRING"))?;
            JerTarget::Builtin("OCTET STRING".to_string())
        } else if quietly(i, |i| {
            kw(i, "SET")?;
            kw(i, "OF")
        })
        .is_some()
        {
            JerTarget::Builtin("SET OF".to_string())
        } else if kw(i, "SEQUENCE").is_ok() {
            if quietly(i, |i| kw(i, "OF")).is_some() {
                return conversion_error_at(
                    i,
                    "SEQUENCE OF is not a target of a JER encoding instruction, which is one of \
                     ALL, CHOICE, ENUMERATED, OCTET STRING, SEQUENCE, SET OF and ALL IMPORTS \
                     FROM a module (X.697 12)"
                        .to_string(),
                    offset,
                );
            }

            JerTarget::Builtin("SEQUENCE".to_string())
        } else {
            return commit(fail(i, offset, "target of a JER encoding instruction"));
        };

        targets.push(target);

        if lit(i, ",").is_err() {
            break;
        }
    }

    Ok(crate::ast::TargetedInstruction {
        instruction,
        targets,
    })
}

fn module_reference_at(i: &mut Input) -> R<(String, usize)> {
    type_reference(i)
}

pub fn make_input<'a>(text: &'a str, locator: Rc<Locator>) -> Input<'a> {
    Stateful {
        input: LocatingSlice::new(text),
        state: State {
            locator: Some(locator),
            text: Some(Rc::from(text)),
            ..State::default()
        },
    }
}

/// Parses all of a specification, which is one or more modules.
pub fn parse_all(i: &mut Input) -> R<SyntaxTree> {
    let modules = parse_modules(i)?;

    if modules.is_empty() {
        let offset = here(i);

        return fail(i, offset, "modulereference");
    }

    Ok(SyntaxTree {
        modules: crate::objects::finish(i, modules)?,
    })
}

// ----------------------------------------------------------------------
// Objects read with their class

/// The classes that objects are read with, by name as seen from a
/// module, with the module each is in.
pub(crate) trait Classes {
    fn class(&self, module: usize, name: &str) -> Option<(usize, &ObjectClassAssignment)>;

    /// The name of the built-in type that the type `type_name` is, as
    /// seen from `module`, past references, if it is found.
    fn builtin_type_name(&self, module: usize, type_name: &str) -> Option<String>;

    /// Where what readers tell of the classes is kept.
    fn reads(&self) -> &ClassReads;
}

/// What reads objects once their classes are known, by the kind of each
/// field and not by the case of its name.
pub(crate) struct Reader<'a> {
    classes: &'a dyn Classes,
    /// The objects in place read at an offset, with a class as seen from
    /// a module, and where each ended. One is read once, however often a
    /// syntax with optional groups tries it.
    read: std::collections::HashMap<(usize, usize, String), (Value, usize)>,
    /// Whether the object being read is read again, as it did not match
    /// the syntax of its class: a setting that is not of the kind of its
    /// field is kept as it is, and one that can not be read is skipped,
    /// up to what may come after it, and is an `UnsupportedValue`.
    lenient: bool,
    /// The words of the syntax of the class of the object being read,
    /// which may come after a setting.
    stops: std::rc::Rc<std::collections::HashSet<String>>,

    /// Whether a setting was not read for an error that is not one of
    /// syntax, as one nested too deep, which is not skipped.
    pub(crate) unreadable: bool,
    /// How many more places after a setting that is skipped may be tried
    /// as its end, in the object being read (`STOPS_TRIED`).
    tries: usize,
    /// Whether an object did not match only as `tries` were spent.
    pub(crate) out_of_tries: bool,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(classes: &'a dyn Classes) -> Reader<'a> {
        Reader {
            classes,
            read: std::collections::HashMap::new(),
            lenient: false,
            stops: Default::default(),
            unreadable: false,
            tries: STOPS_TRIED,
            out_of_tries: false,
        }
    }
}

/// What readers tell of a class once.
#[derive(Clone)]
pub(crate) struct ClassRead {
    /// The place of each field, by its name.
    fields: std::rc::Rc<std::collections::HashMap<String, usize>>,
    /// The words of its syntax.
    stops: std::rc::Rc<std::collections::HashSet<String>>,
}

/// What readers tell of each class objects are read with, once, by the
/// place of the class in memory, which does not change while the classes
/// are read with.
#[derive(Default)]
pub(crate) struct ClassReads(std::cell::RefCell<std::collections::HashMap<usize, ClassRead>>);

impl Reader<'_> {
    /// What is told of `class` once.
    fn class_read(&mut self, class: &ObjectClassAssignment) -> ClassRead {
        let key = class as *const ObjectClassAssignment as usize;

        self.classes
            .reads()
            .0
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                let mut fields = std::collections::HashMap::new();
                let mut stops = std::collections::HashSet::new();

                for (at, field) in class.fields.iter().enumerate() {
                    fields.entry(field.name.clone()).or_insert(at);
                }

                syntax_words(class.syntax.as_deref().unwrap_or_default(), &mut stops);

                ClassRead {
                    fields: std::rc::Rc::new(fields),
                    stops: std::rc::Rc::new(stops),
                }
            })
            .clone()
    }
}

/// The words of a syntax, which are not settings.
fn syntax_words(tokens: &[SyntaxToken], words: &mut std::collections::HashSet<String>) {
    for token in tokens {
        match token {
            SyntaxToken::Word(word) if !word.starts_with('&') => {
                words.insert(word.clone());
            }
            SyntaxToken::Word(_) => {}
            SyntaxToken::Optional(group) => syntax_words(group, words),
        }
    }
}

/// Reads with `read` from `offset` in the text that was parsed, with
/// what the parse knows, and gives what it read, or `None` if it does not
/// match. A failure is not an error of the parse.
pub(crate) fn read_at<T>(
    i: &mut Input,
    offset: usize,
    read: impl FnOnce(&mut Input) -> R<T>,
) -> Option<T> {
    let text = i.state.text.clone()?;
    let mut input: Input = Stateful {
        input: LocatingSlice::new(&text),
        state: std::mem::take(&mut i.state),
    };
    input.next_slice(offset);

    let result = read(&mut input);
    i.state = input.state;
    i.state.conversion_error = None;
    i.state.conversion_offset = None;

    result.ok()
}

/// Reads with `read` all of `text`, which is not where it was parsed:
/// an object given as an actual parameter, as found then, written in
/// `module`.
pub(crate) fn read_text<T>(
    text: &str,
    module: usize,
    read: impl FnOnce(&mut Input) -> R<T>,
) -> Option<T> {
    let mut input: Input = Stateful {
        input: LocatingSlice::new(text),
        state: State {
            text: Some(Rc::from(text)),
            module,
            ..State::default()
        },
    };
    let result = read(&mut input).ok()?;

    // Nothing but whitespace is left.
    ws(&mut input);

    if peek_char(&input).is_some() {
        return None;
    }

    Some(result)
}

/// An object of `class`, which is in `module`, in braces: with the
/// fields of the class, `{ &code 1 }`, or with its syntax, `{ CODE 1 }`.
pub(crate) fn read_object<'a>(
    i: &mut Input,
    r: &mut Reader<'a>,
    module: usize,
    class: &'a ObjectClassAssignment,
) -> R<Vec<ObjectField>> {
    let checkpoint = i.checkpoint();
    let read = r.class_read(class);
    let outer = (
        r.lenient,
        std::mem::replace(&mut r.stops, read.stops),
        r.tries,
        std::mem::replace(&mut i.state.spanning_strings, true),
    );

    r.lenient = false;

    let mut result = read_object_once(i, r, module, class);

    // Again, to tell an object that does not follow the syntax from one
    // with settings that are not read or not of their kind.
    if result.is_err() {
        forget_failure(i, &checkpoint);
        r.lenient = true;
        r.tries = STOPS_TRIED;
        result = read_object_once(i, r, module, class);
    }

    (r.lenient, r.stops, r.tries, i.state.spanning_strings) = outer;

    result
}

/// `read_object()`, once, as `r` reads.
fn read_object_once<'a>(
    i: &mut Input,
    r: &mut Reader<'a>,
    module: usize,
    class: &'a ObjectClassAssignment,
) -> R<Vec<ObjectField>> {
    lit(i, "{")?;
    let mut fields = Vec::new();
    let next = peek_char_ws(i);

    if next == Some('&') || (next == Some('}') && class.syntax.is_none()) {
        // The fields of the class (X.681 11.5).
        while next == Some('&') {
            let (name, _) = field_reference(i)?;

            // A field the class does not have is read as when the class
            // was not known.
            let Some(&at) = r.class_read(class).fields.get(&name) else {
                return backtrack();
            };
            let field = &class.fields[at];

            let setting = match setting_of(i, r, module, field)? {
                Read::Setting(setting) => setting,
                // The first place that may end it: a comma or the end, as
                // the settings of the fields of a class are not read
                // after a word.
                Read::Skipped(ends) => {
                    let start = here(i);

                    i.next_slice(ends[0] - start);

                    Value::UnsupportedValue
                }
            };
            fields.push(ObjectField { name, setting });

            if lit(i, ",").is_err() {
                break;
            }
        }

        lit(i, "}")?;

        return Ok(fields);
    }

    let Some(syntax) = &class.syntax else {
        return backtrack();
    };

    syntax_match(i, r, module, class, syntax, &mut fields, true)?;
    lit(i, "}")?;

    // The fields are a dictionary, so a name that is given again takes
    // the place of its first, which keeps its place.
    let mut unique: Vec<ObjectField> = Vec::with_capacity(fields.len());
    let mut places: std::collections::HashMap<String, usize> = std::collections::HashMap::new();

    for field in fields {
        match places.get(&field.name) {
            Some(&at) => unique[at] = field,
            None => {
                places.insert(field.name.clone(), unique.len());
                unique.push(field);
            }
        }
    }

    Ok(unique)
}

/// `{ member | member, ... }` of a set of objects of the class
/// `class_name`, as seen from `module`.
pub(crate) fn read_object_set(
    i: &mut Input,
    r: &mut Reader,
    module: usize,
    class_name: &str,
) -> R<Vec<Value>> {
    object_set_members_with(i, &mut |i: &mut Input| {
        object_set_member(i, r, module, class_name)
    })
}

/// A member of a set of objects: an object in place, or the name of an
/// object or of an object set, which stays a name.
fn object_set_member(i: &mut Input, r: &mut Reader, module: usize, class_name: &str) -> R<Value> {
    if peek_char_ws(i) == Some('{') {
        return object_in_place(i, r, module, class_name);
    }

    object_set_element(i)
}

/// The setting of `field`, a field of a class in `module`, by its kind:
/// a value with the type of the field, as in a value assignment.
pub(crate) fn read_setting(
    i: &mut Input,
    r: &mut Reader,
    module: usize,
    field: &ObjectClassField,
) -> R<Value> {
    let class_name = field.class_name.as_deref().unwrap_or_default();

    match field.kind() {
        FieldKind::Type => Ok(Value::Type(Box::new(type_setting(i)?))),
        FieldKind::Value => {
            let tokens = spanning_value_tokens(i)?;

            Ok(typed_value(r, module, &tokens, &field.type_))
        }
        FieldKind::Object => {
            if peek_char_ws(i) == Some('{') {
                object_in_place(i, r, module, class_name)
            } else {
                Ok(Value::Identifier(identifier(i)?.0))
            }
        }
        FieldKind::ObjectSet => {
            let members = nested(i, |i| read_object_set(i, r, module, class_name))?;

            Ok(Value::ObjectSet(members))
        }
    }
}

/// A setting of an object being read.
enum Read {
    Setting(Value),
    /// A setting in a form the reader knows it does not read, which is
    /// skipped, and the places it may end at, the first first: before
    /// each word of the syntax that may come after it, a comma, or the
    /// end of the object, at most `STOPS_TRIED`.
    Skipped(Vec<usize>),
}

/// How many places after a setting that is skipped are tried as its end,
/// in an object, when the first does not lead to a match. A syntax of a
/// class has few words, and a setting that has one of them in it fewer.
pub(crate) const STOPS_TRIED: usize = 16;

/// The setting of `field` in an object being read: by the kind of the
/// field or, if the object is read again as it did not match (see
/// `Reader::lenient`), as it is: one of another kind is kept as it is,
/// and one in a form the reader knows it does not read is skipped. What
/// is neither does not match.
fn setting_of(i: &mut Input, r: &mut Reader, module: usize, field: &ObjectClassField) -> R<Read> {
    if !r.lenient {
        return read_setting(i, r, module, field).map(Read::Setting);
    }

    let checkpoint = i.checkpoint();

    // What the reader would read the start of as something else, as
    // `INSTANCE` of `INSTANCE OF` as the name of a type.
    if begins_unread_form(i, false) {
        return skip(i, r, &checkpoint);
    }

    match read_setting(i, r, module, field) {
        Ok(read) if at_stop(i, r) => return Ok(Read::Setting(read)),
        // Too deep to read: the object is not read, as it was not.
        Err(error) if i.state.conversion_error.is_some() => {
            r.unreadable = true;

            return Err(error);
        }
        _ => {}
    }

    forget_failure(i, &checkpoint);

    // A setting of another kind: a value for a type, a type or a name
    // for a value, an object or a set.
    let other = match field.kind() {
        FieldKind::Type => value_tokens(i).map(|tokens| setting_value(&tokens)),
        _ if peek_char_ws(i).is_some_and(|c| c.is_ascii_uppercase()) => {
            type_setting(i).map(|type_| Value::Type(Box::new(type_)))
        }
        _ => value_tokens(i).map(|tokens| setting_value(&tokens)),
    };

    if let Ok(read) = other
        && at_stop(i, r)
    {
        return Ok(Read::Setting(read));
    }

    forget_failure(i, &checkpoint);

    if !begins_unread_form(i, true) {
        return backtrack();
    }

    skip(i, r, &checkpoint)
}

/// A setting in a form the reader does not read, skipped, from
/// `checkpoint`, where it begins.
fn skip<'t>(
    i: &mut Input<'t>,
    r: &Reader,
    checkpoint: &<Input<'t> as Stream>::Checkpoint,
) -> R<Read> {
    let ends = setting_ends(i, r);

    i.reset(checkpoint);

    match ends.is_empty() {
        true => {
            let offset = here(i);

            fail(i, offset, "setting")
        }
        false => Ok(Read::Skipped(ends)),
    }
}

/// Whether what comes next begins a form of ASN.1 that the reader knows
/// it does not read, and skips: information from objects, as
/// `e1.&code` or `e2.&Param` (X.681 15), `INSTANCE OF`, `EMBEDDED PDV`,
/// a selection type, as `a < Choice`, and, if `parameters`, an object, a
/// set or a value given actual parameters, as `po{plain}`, which is not
/// read once it is known not to be a type, which is.
fn begins_unread_form(i: &mut Input, parameters: bool) -> bool {
    let checkpoint = i.checkpoint();
    let word = |i: &mut Input| {
        ws(i);
        take_while_chars(i, |c| c.is_ascii_alphanumeric() || c == '-')
    };
    let first = word(i);
    let unread = match first.as_str() {
        "" => false,
        "INSTANCE" => word(i) == "OF",
        "EMBEDDED" => word(i) == "PDV",
        _ => {
            // `name.&field`, or `Module.name.&field`.
            let mut found = false;

            while peek_char(i) == Some('.') {
                i.next_token();

                if peek_char(i) == Some('&') {
                    found = true;
                    break;
                }

                if word(i).is_empty() {
                    break;
                }
            }

            // A selection type, `a < Choice`, or a reference given actual
            // parameters, `po{plain}`.
            found
                || (first.starts_with(|c: char| c.is_ascii_lowercase())
                    && peek_char_ws(i) == Some('<'))
                || (parameters && peek_char_ws(i) == Some('{'))
        }
    };

    i.reset(&checkpoint);

    unread
}

/// The places a setting that is skipped may end at (`Read::Skipped`):
/// before each word of the syntax, comma or end of the object that comes
/// after it, outside brackets, braces and quotes, the first first.
fn setting_ends(i: &mut Input, r: &Reader) -> Vec<usize> {
    let start = here(i);
    let mut ends = Vec::new();
    let mut depth = 0usize;

    loop {
        ws(i);

        let Some(c) = peek_char(i) else {
            break;
        };

        if depth == 0 && here(i) > start && at_stop(i, r) {
            ends.push(here(i));

            if c == '}' || c == ',' || ends.len() == STOPS_TRIED {
                break;
            }
        }

        match c {
            '{' | '(' | '[' => {
                depth += 1;
                i.next_token();
            }
            '}' | ')' | ']' => {
                if depth == 0 {
                    break;
                }

                depth -= 1;
                i.next_token();
            }
            '"' | '\'' => {
                i.next_token();

                while let Some(next) = i.next_token() {
                    if next == c {
                        break;
                    }
                }
            }
            c if c.is_ascii_alphanumeric() || c == '-' || c == '&' => {
                take_while_chars(i, |c| c.is_ascii_alphanumeric() || c == '-' || c == '&');
            }
            _ => {
                i.next_token();
            }
        }
    }

    ends
}

/// Whether what comes next may come after a setting: the end of the
/// object, a comma, or a word of the syntax of its class.
fn at_stop(i: &mut Input, r: &Reader) -> bool {
    match peek_char_ws(i) {
        None | Some('}' | ',') => true,
        Some(c) if c.is_ascii_alphanumeric() => {
            let checkpoint = i.checkpoint();
            let word = take_while_chars(i, |c| c.is_ascii_alphanumeric() || c == '-');

            i.reset(&checkpoint);

            r.stops.contains(&word)
        }
        Some(_) => false,
    }
}

/// A value of `type_`, a type written in `module`, as a value of it is
/// in a value assignment or a `DEFAULT` of a member: converted with the
/// name of the type, and an object identifier with the built-in type it
/// is.
fn typed_value(r: &Reader, module: usize, tokens: &ValueTokens, type_: &Type) -> Value {
    let type_name = type_.type_name();
    let data = convert_value(tokens, Some(&type_name));
    let builtin = r.classes.builtin_type_name(module, &type_name);
    let data = crate::objects::object_identifier_value(data, builtin.as_deref());

    value_from_data(&data, Where::Value, Some(&type_name), false)
}

/// An object of the class `class_name`, as seen from `module`, written
/// where it is used. One that can not be read with its class is what it
/// is when the class is not known: what its text looks like, or its
/// text.
fn object_in_place(i: &mut Input, r: &mut Reader, module: usize, class_name: &str) -> R<Value> {
    let offset = here(i);
    let key = (offset, module, class_name.to_string());

    if let Some((value, end)) = r.read.get(&key).cloned() {
        i.next_slice(end - offset);

        return Ok(value);
    }

    let checkpoint = i.checkpoint();
    let mut value = None;

    if let Some((found, class)) = r.classes.class(module, class_name) {
        match nested(i, |i| read_object(i, r, found, class)) {
            Ok(fields) => value = Some(Value::Object(fields)),
            Err(_) => forget_failure(i, &checkpoint),
        }
    }

    let value = match value {
        Some(value) => value,
        None => match object(i) {
            Ok(raw) => raw_to_value(raw),
            Err(_) => {
                forget_failure(i, &checkpoint);
                balanced_braces(i)?;
                let text = text_since(i, offset);

                Value::UnresolvedObject(text[1..text.len() - 1].trim().to_string())
            }
        },
    };

    r.read.insert(key, (value.clone(), i.current_token_start()));

    Ok(value)
}

/// The text in braces that comes next, without them, as that of an
/// object left unread.
pub(crate) fn braced_text(i: &mut Input) -> R<String> {
    ws(i);

    let offset = here(i);

    balanced_braces(i)?;

    let text = text_since(i, offset);

    Ok(text[1..text.len() - 1].trim().to_string())
}

/// Goes back to `checkpoint` from a failure that is not an error, as
/// that of an object that is too deep to read.
fn forget_failure<'t>(i: &mut Input<'t>, checkpoint: &<Input<'t> as Stream>::Checkpoint) {
    i.reset(checkpoint);
    i.state.conversion_error = None;
    i.state.conversion_offset = None;
}

/// Matches an object against the tokens of the syntax of its class, of
/// all of it if `top`, or of an optional group of it.
fn syntax_match<'a>(
    i: &mut Input,
    r: &mut Reader<'a>,
    module: usize,
    class: &'a ObjectClassAssignment,
    tokens: &[SyntaxToken],
    fields: &mut Vec<ObjectField>,
    top: bool,
) -> R<()> {
    for (at_token, token) in tokens.iter().enumerate() {
        match token {
            SyntaxToken::Optional(group) => {
                let checkpoint = i.checkpoint();
                let mut inner = Vec::new();

                match syntax_match(i, r, module, class, group, &mut inner, false) {
                    Ok(()) => fields.extend(inner),
                    Err(ErrMode::Backtrack(_)) => i.reset(&checkpoint),
                    Err(error) => return Err(error),
                }
            }
            SyntaxToken::Word(word) if word == "," => lit(i, ",")?,
            SyntaxToken::Word(word) if !word.starts_with('&') => syntax_keyword(i, word)?,
            SyntaxToken::Word(word) => {
                let at = r.class_read(class).fields.get(word).copied();
                let setting = match at.map(|at| &class.fields[at]) {
                    Some(field) => match setting_of(i, r, module, field)? {
                        Read::Setting(setting) => setting,
                        Read::Skipped(ends) => {
                            let rest = &tokens[at_token + 1..];

                            return skipped(i, r, module, class, (word, ends), rest, fields, top);
                        }
                    },
                    // A field the class does not have is read by the case
                    // of its name, as when the class was not known.
                    None if word[1..].starts_with(|c: char| c.is_ascii_uppercase()) => {
                        Value::Type(Box::new(parse_type(i)?))
                    }
                    None => setting_value(&value_tokens(i)?),
                };

                fields.push(ObjectField {
                    name: word.clone(),
                    setting,
                });
            }
        }
    }

    Ok(())
}

/// A setting of `word` that is skipped, and the rest of the syntax after
/// it: each place it may end at is tried in turn, until the rest
/// matches, as many as `Reader::tries` permits.
#[allow(clippy::too_many_arguments)]
fn skipped<'a>(
    i: &mut Input,
    r: &mut Reader<'a>,
    module: usize,
    class: &'a ObjectClassAssignment,
    (word, ends): (&str, Vec<usize>),
    rest: &[SyntaxToken],
    fields: &mut Vec<ObjectField>,
    top: bool,
) -> R<()> {
    let checkpoint = i.checkpoint();
    let start = here(i);

    for &end in &ends {
        if r.tries == 0 {
            r.out_of_tries = true;

            break;
        }

        r.tries -= 1;
        i.reset(&checkpoint);
        i.next_slice(end - start);

        let mut after = Vec::new();

        match syntax_match(i, r, module, class, rest, &mut after, top) {
            Ok(()) if !top || peek_char_ws(i) == Some('}') => {
                fields.push(ObjectField {
                    name: word.to_string(),
                    setting: Value::UnsupportedValue,
                });
                fields.extend(after);

                return Ok(());
            }
            Ok(()) | Err(ErrMode::Backtrack(_)) => {}
            Err(error) => return Err(error),
        }
    }

    // There may have been more places than were tried.
    if ends.len() == STOPS_TRIED {
        r.out_of_tries = true;
    }

    i.reset(&checkpoint);

    backtrack()
}

/// A word of the syntax: the text as it is, not followed by a character
/// of a word, in which a hyphen is one.
fn syntax_keyword(i: &mut Input, text: &str) -> R<()> {
    let offset = here(i);
    let checkpoint = i.checkpoint();

    for expected in text.chars() {
        match i.next_token() {
            Some(c) if c == expected => {}
            _ => {
                i.reset(&checkpoint);

                return fail(i, offset, "keyword");
            }
        }
    }

    if peek_char(i).is_some_and(|c| c.is_ascii_alphanumeric() || c == '-') {
        i.reset(&checkpoint);

        return fail(i, offset, "keyword");
    }

    Ok(())
}
