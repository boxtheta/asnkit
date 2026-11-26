// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! The text of the specifications: without comments, and where in the
//! files an offset in it is.

/// The offset a comment is not closed at, and what is wrong.
pub struct CommentError {
    pub offset: usize,
    pub message: &'static str,
}

/// A single line comment that is a pragma, `--@ key = value`: the offset
/// of its `--`, and its text after the `@`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PragmaComment {
    pub offset: usize,
    pub text: String,
}

/// Replaces comments with spaces, so that an offset is the same with and
/// without them, and gives the single line comments that are pragmas. A
/// single line comment ends where the line does, or at the next `--`,
/// and a multiple line comment, of which there may be one inside
/// another, ends at `*/`.
pub fn ignore_comments(string: &str) -> Result<(String, Vec<PragmaComment>), CommentError> {
    let bytes = string.as_bytes();
    let mut out = String::with_capacity(string.len());
    let mut pragmas = Vec::new();
    let mut in_single_line_comment = false;
    let mut depth = 0usize;
    let mut start_offset = 0usize;
    let mut non_comment_offset = 0usize;
    let mut offset = 0usize;

    let spaces = |count: usize| " ".repeat(count);

    while offset < bytes.len() {
        let rest = &bytes[offset..];
        let kind: &str = if rest.starts_with(b"/*") {
            "/*"
        } else if rest.starts_with(b"*/") {
            "*/"
        } else if rest.starts_with(b"--") {
            "--"
        } else if rest.starts_with(b"\n") {
            "\n"
        } else {
            offset += 1;
            continue;
        };

        let at = offset;
        offset += kind.len();

        if in_single_line_comment {
            if kind == "--" || kind == "\n" {
                in_single_line_comment = false;
                let end = if kind == "--" { at + 2 } else { at };

                if let Some(text) = string[start_offset + 2..at].strip_prefix('@') {
                    pragmas.push(PragmaComment {
                        offset: start_offset,
                        text: text.to_string(),
                    });
                }

                // The text of the comment is as long in characters as in
                // bytes for what matters here: every character of it
                // becomes as many spaces as it has bytes.
                out.push_str(&spaces(end - start_offset));
                non_comment_offset = end;
            }
        } else if depth > 0 {
            if kind == "/*" {
                depth += 1;
            } else if kind == "*/" {
                depth -= 1;

                if depth == 0 {
                    let end = at + 2;
                    out.push_str(&spaces(end - start_offset));
                    non_comment_offset = end;
                }
            }
        } else if kind == "--" {
            in_single_line_comment = true;
            start_offset = at;
            out.push_str(&string[non_comment_offset..start_offset]);
        } else if kind == "/*" {
            depth = 1;
            start_offset = at;
            out.push_str(&string[non_comment_offset..start_offset]);
        }
    }

    if in_single_line_comment {
        return Err(CommentError {
            offset: start_offset,
            message: "Missing newline or -- for single line comment",
        });
    }

    if depth > 0 {
        return Err(CommentError {
            offset: start_offset,
            message: "Missing */ for multi line comment",
        });
    }

    out.push_str(&string[non_comment_offset..]);

    Ok((out, pragmas))
}

/// The first number with a zero before its other digits, as `007`, which
/// a number does not have (X.680 12.8), nor the integer part of a real
/// number (12.9), with its offset and whether it is the integer part of a
/// real number, in a text without comments. Strings, bit strings and
/// hexadecimal strings and names are not numbers.
///
/// A number is read as X.680 12.9 tells a "realnumber" is written, and
/// as the parser reads one (`grammar::real_number()`): an integer part of
/// one or more digits, then a decimal point, not that of `..`, with a
/// fraction of none or more digits, then `e` or `E`, a sign or none and
/// an exponent of one or more digits. 12.9 restricts only the leading
/// digit: the fraction and the exponent may have any digits, as `0.05`,
/// `1.e+05` and `1.5e-007`.
///
/// It is done on the text, before it is parsed, as the numbers of a
/// specification are read by more than one reader, the parser, the reader
/// of values read again from their text and the reader of objects, and
/// each number is met here once, whichever reads it.
///
/// A deliberate deviation from 12.9: the leading digit of a real number
/// "shall not be zero unless it is either the only digit or is
/// immediately followed by a decimal point followed by a fractional part
/// of which at least one digit is not zero", which refuses `0.0`, `0.00`,
/// `0e0`, `0.e5` and `0.00e1`. Such ways of writing zero, of an integer
/// part `0`, are taken, as they were before the check of leading zeros:
/// a zero is no other number. An integer part of more than one digit
/// with a zero first, as `00.0` or `01.5`, is refused.
pub fn number_with_zeros(text: &str) -> Option<(usize, &str, bool)> {
    scan_numbers(text, |number| {
        // The leading digit is zero only as the only digit of the integer
        // part.
        let integer = &text[number.begin..number.integer_end];

        (integer.len() > 1 && integer.starts_with('0')).then_some((
            number.begin,
            integer,
            number.real,
        ))
    })
}

/// Why a real number is not held: it has no finite double of IEEE 754
/// (binary64), as `1e400`, or it is not zero and the double nearest it
/// is, as `1.5e-400`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RealLimit {
    Infinite,
    Zero,
}

/// The first real number written, with its offset, that a double of IEEE
/// 754 (binary64) does not hold, in which a specification has a REAL as
/// an `.asni` file has it, and as the runtimes do, and why. Every other
/// one is held as the double nearest it, ties to even.
pub fn real_beyond_double(text: &str) -> Option<(usize, &str, RealLimit)> {
    scan_numbers(text, |number| {
        let written = &text[number.begin..number.end];

        if !number.real {
            return None;
        }

        double_of(written)
            .err()
            .map(|limit| (number.begin, written, limit))
    })
}

/// The real numbers written, with their offsets and their doubles, that
/// ask for a precision their double does not have: of more than 17
/// significant digits, or a whole number written without an exponent, as
/// `9007199254740993.0`, that are not their double. Those that have no
/// double are not among them (see `real_beyond_double()`).
pub fn imprecise_reals(text: &str) -> Vec<(usize, &str, f64)> {
    let mut found = Vec::new();

    scan_numbers(text, |number| {
        let written = &text[number.begin..number.end];

        if number.real
            && let Ok(double) = double_of(written)
            && is_imprecise(written, double)
        {
            found.push((number.begin, written, double));
        }

        None::<()>
    });

    found
}

/// The double of IEEE 754 nearest a number written without a sign, ties
/// to even, or why there is none.
pub fn double_of(written: &str) -> Result<f64, RealLimit> {
    let double = written.parse::<f64>().map_err(|_| RealLimit::Infinite)?;

    if !double.is_finite() {
        return Err(RealLimit::Infinite);
    }

    if double == 0.0 && decimal(written).is_some_and(|(digits, _)| !digits.is_empty()) {
        return Err(RealLimit::Zero);
    }

    Ok(double)
}

/// Whether a number written without a sign asks for a precision its
/// double, `double`, does not have: it has more than 17 significant
/// digits, or is a whole number written without an exponent, and is not
/// exactly its double.
pub fn is_imprecise(written: &str, double: f64) -> bool {
    let Some((digits, first)) = decimal(written) else {
        return false;
    };
    let has_exponent = written.contains(['e', 'E']);
    let whole = !has_exponent && first + 1 >= digits.len() as i128;

    (digits.len() > 17 || whole) && !is_exactly(&digits, first, double)
}

/// Whether the number of significant `digits`, of which the first is of
/// the power of ten `first`, is exactly `double`, which is finite.
fn is_exactly(digits: &str, first: i128, double: f64) -> bool {
    use num_bigint::BigInt;

    let Ok(written) = digits.parse::<BigInt>() else {
        return digits.is_empty() && double == 0.0;
    };

    if double == 0.0 {
        return false;
    }

    // The number written is `written` times ten to `ten`, the double
    // `mantissa` times two to `two`.
    let ten = first + 1 - digits.len() as i128;
    let bits = double.abs().to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i128;
    let fraction = bits & ((1 << 52) - 1);
    let (mantissa, two) = match exponent {
        0 => (fraction, -1074),
        _ => (fraction | (1 << 52), exponent - 1075),
    };
    let power = |base: u32, exponent: i128| -> Option<BigInt> {
        u32::try_from(exponent)
            .ok()
            .map(|e| BigInt::from(base).pow(e))
    };
    // Both sides as integers, each times what the other is divided by.
    let (Some(ten_up), Some(ten_down), Some(two_up), Some(two_down)) = (
        power(10, ten.max(0)),
        power(10, (-ten).max(0)),
        power(2, two.max(0)),
        power(2, (-two).max(0)),
    ) else {
        return false;
    };

    written * ten_up * two_down == BigInt::from(mantissa) * two_up * ten_down
}

/// A number written in decimal, as its significant digits, without zeros
/// before or after them, and the power of ten of the first of them, or
/// `None` if the exponent is beyond what is told. Zero has no digits.
fn decimal(written: &str) -> Option<(String, i128)> {
    let (mantissa, exponent) = match written.find(['e', 'E']) {
        Some(at) => (&written[..at], written[at + 1..].parse::<i128>().ok()?),
        None => (written, 0),
    };
    let (integer, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{integer}{fraction}");
    let leading = digits.len() - digits.trim_start_matches('0').len();
    let significant = digits.trim_matches('0').to_string();

    if significant.is_empty() {
        return Some((significant, 0));
    }

    let first = i128::try_from(integer.len()).ok()? - i128::try_from(leading).ok()? - 1;

    Some((significant, exponent.checked_add(first)?))
}

/// A number written, as X.680 12.9 tells it is (see `number_with_zeros()`):
/// where it begins, where its integer part and it end, and whether it is
/// a real number, with a decimal point or an exponent.
struct Number {
    begin: usize,
    integer_end: usize,
    end: usize,
    real: bool,
}

/// What `check` gives first of the numbers of a text without comments, of
/// which strings, bit strings and hexadecimal strings and names are not.
fn scan_numbers<T>(text: &str, mut check: impl FnMut(Number) -> Option<T>) -> Option<T> {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        from + bytes[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let mut at = 0;

    while at < bytes.len() {
        match bytes[at] {
            // A string ends at the next quote, and two quotes in it are
            // a string ended and another begun.
            quote @ (b'"' | b'\'') => {
                at += 1;
                at += bytes[at..]
                    .iter()
                    .position(|b| *b == quote)
                    .map_or(bytes.len(), |end| end + 1);
            }
            b if b.is_ascii_alphabetic() => {
                at += bytes[at..]
                    .iter()
                    .take_while(|b| b.is_ascii_alphanumeric() || **b == b'-')
                    .count();
            }
            b if b.is_ascii_digit() => {
                let begin = at;
                let integer_end = digits(at);
                let mut real = false;

                at = integer_end;

                // A decimal point, and a fraction of any digits.
                if bytes.get(at) == Some(&b'.') && bytes.get(at + 1) != Some(&b'.') {
                    real = true;
                    at = digits(at + 1);
                }

                // An exponent, optionally signed, of any digits.
                if matches!(bytes.get(at), Some(b'e' | b'E')) {
                    let sign = usize::from(matches!(bytes.get(at + 1), Some(b'+' | b'-')));

                    if bytes.get(at + 1 + sign).is_some_and(u8::is_ascii_digit) {
                        real = true;
                        at = digits(at + 1 + sign);
                    }
                }

                let found = check(Number {
                    begin,
                    integer_end,
                    end: at,
                    real,
                });

                if found.is_some() {
                    return found;
                }
            }
            _ => at += 1,
        }
    }

    None
}

/// Tells where in the files an offset in the string of all of them, one
/// after the other with a line break between, is.
#[derive(Debug)]
pub struct Locator {
    string: String,
    source_offsets: Vec<usize>,
    newline_offsets: Vec<usize>,
    /// Whether each line, in the order of `newline_offsets` and the last
    /// after them, has only ASCII characters, whose columns are told
    /// without counting them, so that many places in a long line are
    /// told in time that does not grow with its length.
    ascii_lines: Vec<bool>,
}

impl Locator {
    pub fn new(string: &str, source_sizes: &[usize]) -> Locator {
        let mut source_offsets = vec![0];

        for size in &source_sizes[..source_sizes.len().saturating_sub(1)] {
            source_offsets.push(source_offsets.last().unwrap() + size);
        }

        let newline_offsets = string
            .bytes()
            .enumerate()
            .filter(|(_, byte)| *byte == b'\n')
            .map(|(offset, _)| offset)
            .collect();

        let ascii_lines = string.split('\n').map(str::is_ascii).collect();

        Locator {
            string: string.to_string(),
            source_offsets,
            newline_offsets,
            ascii_lines,
        }
    }

    /// The index of the file, the line and the column given offset is at,
    /// with the two last counted from 1, and the column in characters.
    pub fn locate_offset(&self, offset: usize) -> (usize, usize, usize) {
        let source = self.source_offsets.partition_point(|o| *o <= offset) - 1;
        let source_offset = self.source_offsets[source];
        let first_line = self.newline_offsets.partition_point(|o| *o < source_offset);
        let line = self.newline_offsets.partition_point(|o| *o < offset);

        let line_offset = if line > first_line {
            self.newline_offsets[line - 1] + 1
        } else {
            source_offset
        };

        let column = match self.ascii_lines.get(line) {
            Some(true) => offset - line_offset + 1,
            _ => self.string[line_offset..offset].chars().count() + 1,
        };

        (source, line - first_line + 1, column)
    }

    /// Where an error is, and the line it is in with the place marked.
    pub fn locate_error(&self, offset: usize) -> (usize, usize, usize, String) {
        let offset = offset.min(self.string.len());
        let (source, line, column) = self.locate_offset(offset);
        let begin = self.string[..offset]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0)
            .max(self.source_offsets[source]);
        let end = self.string[offset..]
            .find('\n')
            .map(|i| offset + i)
            .unwrap_or(self.string.len());
        let marked = format!(
            "{}>!<{}",
            &self.string[begin..offset],
            &self.string[offset..end]
        );

        (source, line, column, marked.trim().to_string())
    }
}
