//! JSON primitives that produce the same bytes as Python's `json` module with `ensure_ascii=True`.
use crate::{Error, Number};

/// Two lowercase hex digits for each byte value.
const HEX_PAIRS: [[u8; 2]; 256] = {
    let digits = b"0123456789abcdef";
    let mut table = [[0; 2]; 256];
    let mut byte = 0;
    while byte < 256 {
        table[byte] = [digits[byte >> 4], digits[byte & 0xf]];
        byte += 1;
    }
    table
};

const ONES: u64 = 0x0101_0101_0101_0101;
const HIGH: u64 = 0x8080_8080_8080_8080;

/// High bit of each byte of `word` that `ensure_ascii` escapes: control characters, `"`, `\\`, DEL and non-ASCII.
/// Exact: every comparison runs on 7-bit values, so no carry crosses into the next byte.
#[inline]
fn escape_mask(word: u64) -> u64 {
    let low = word & !HIGH;
    let control = !(low + 0x60 * ONES) & HIGH;
    let quote = !((low ^ (u64::from(b'"') * ONES)) + 0x7f * ONES) & HIGH;
    let backslash = !((low ^ (u64::from(b'\\') * ONES)) + 0x7f * ONES) & HIGH;
    let delete = (low + ONES) & HIGH;
    (word & HIGH) | control | quote | backslash | delete
}

/// How each byte is written: `(first, second, width)` for itself (width 1) or a two-byte escape (width 2), and
/// width 0 for the `\\uXXXX` escapes (other control characters, DEL and non-ASCII).
#[expect(clippy::cast_possible_truncation, reason = "`byte` is below 256")]
const SHORT: [(u8, u8, u8); 256] = {
    let mut table = [(0, 0, 0); 256];
    let mut byte = 0;
    while byte < 256 {
        table[byte] = match byte as u8 {
            b'"' => (b'\\', b'"', 2),
            b'\\' => (b'\\', b'\\', 2),
            b'\n' => (b'\\', b'n', 2),
            b'\r' => (b'\\', b'r', 2),
            b'\t' => (b'\\', b't', 2),
            0x08 => (b'\\', b'b', 2),
            0x0c => (b'\\', b'f', 2),
            0x00..=0x1f | 0x7f..=0xff => (0, 0, 0),
            plain => (plain, 0, 1),
        };
        byte += 1;
    }
    table
};

/// Escapes collect in a stack buffer that flushes in bulk, which saves a `memcpy` call per run between escapes.
/// A 16-byte chunk writes at most 96 bytes (`\\u00XX` for every byte), so flushing above `FLUSH` leaves room.
const BUFFER: usize = 512;
const FLUSH: usize = BUFFER - 128;
/// Buffer for strings shorter than one chunk: the quotes plus at most six bytes for each of 15 bytes.
const SHORT_BUFFER: usize = 96;

fn push_unit<const N: usize>(tmp: &mut [u8; N], pos: usize, unit: u16) -> usize {
    let [high, low] = unit.to_be_bytes().map(|byte| HEX_PAIRS[usize::from(byte)]);
    tmp[pos..pos + 6].copy_from_slice(&[b'\\', b'u', high[0], high[1], low[0], low[1]]);
    pos + 6
}

/// Writes a `\\uXXXX` escape (two for chars outside the BMP) and returns the new position and the bytes consumed.
fn escape_unicode<const N: usize>(
    tmp: &mut [u8; N],
    pos: usize,
    value: &str,
    idx: usize,
) -> (usize, usize) {
    // Callers pass the index of a char: runs start at the string start or after a whole char or a clean ASCII chunk,
    // and stop before the end. A `str` is valid UTF-8, so the lead byte gives the length of the sequence.
    let bytes = value.as_bytes();
    let lead = u32::from(bytes[idx]);
    let continuation = |offset: usize| u32::from(bytes[idx + offset] & 0x3f);
    let (code_point, consumed) = match lead {
        0x00..=0x7f => (lead, 1),
        0xc0..=0xdf => (((lead & 0x1f) << 6) | continuation(1), 2),
        0xe0..=0xef => (
            ((lead & 0x0f) << 12) | (continuation(1) << 6) | continuation(2),
            3,
        ),
        _ => (
            ((lead & 0x07) << 18)
                | (continuation(1) << 12)
                | (continuation(2) << 6)
                | continuation(3),
            4,
        ),
    };
    let pos = if let Some(extra) = code_point.checked_sub(0x1_0000) {
        // Outside the BMP: a surrogate pair.
        #[expect(clippy::cast_possible_truncation, reason = "`extra` is below 2^20")]
        let (high, low) = (
            (0xd800 | (extra >> 10)) as u16,
            (0xdc00 | (extra & 0x3ff)) as u16,
        );
        let pos = push_unit(tmp, pos, high);
        push_unit(tmp, pos, low)
    } else {
        #[expect(clippy::cast_possible_truncation, reason = "below 0x10000")]
        push_unit(tmp, pos, code_point as u16)
    };
    (pos, consumed)
}

/// Escapes `value[idx..end]`, plus the rest of a char that straddles `end`; returns the new position and index.
#[inline(always)]
#[expect(
    clippy::inline_always,
    reason = "measured: inlining into the chunk loop is faster"
)]
fn escape_run<const N: usize>(
    tmp: &mut [u8; N],
    mut pos: usize,
    value: &str,
    mut idx: usize,
    end: usize,
) -> (usize, usize) {
    let bytes = value.as_bytes();
    while idx < end {
        let (first, second, width) = SHORT[usize::from(bytes[idx])];
        if width == 0 {
            let consumed;
            (pos, consumed) = escape_unicode(tmp, pos, value, idx);
            idx += consumed;
        } else {
            // Branchless for plain bytes and two-byte escapes: `"` in JSON bodies comes at unpredictable offsets.
            tmp[pos] = first;
            tmp[pos + 1] = second;
            pos += usize::from(width);
            idx += 1;
        }
    }
    (pos, idx)
}

/// Writes `value` as a JSON string, escaping like `json.encoder.encode_basestring_ascii`.
#[doc(hidden)]
pub fn write_str(buf: &mut Vec<u8>, value: &str) {
    let bytes = value.as_bytes();
    if bytes.len() < 16 {
        // Most HAR strings are this short: a smaller buffer is cheaper to zero.
        let mut tmp = [0u8; SHORT_BUFFER];
        tmp[0] = b'"';
        let (pos, _) = escape_run(&mut tmp, 1, value, 0, bytes.len());
        tmp[pos] = b'"';
        buf.extend_from_slice(&tmp[..=pos]);
        return;
    }
    buf.reserve(bytes.len() + 2);
    let mut tmp = [0u8; BUFFER];
    tmp[0] = b'"';
    let mut pos = 1;
    let mut idx = 0;
    while let Some(chunk) = bytes[idx..].first_chunk::<16>() {
        if pos > FLUSH {
            buf.extend_from_slice(&tmp[..pos]);
            pos = 0;
        }
        let [low, high] = [&chunk[..8], &chunk[8..]].map(|half| {
            let mut word = [0; 8];
            word.copy_from_slice(half);
            u64::from_le_bytes(word)
        });
        if escape_mask(low) | escape_mask(high) == 0 {
            tmp[pos..pos + 16].copy_from_slice(chunk);
            pos += 16;
            idx += 16;
        } else {
            (pos, idx) = escape_run(&mut tmp, pos, value, idx, idx + 16);
        }
    }
    if pos > FLUSH {
        buf.extend_from_slice(&tmp[..pos]);
        pos = 0;
    }
    // Fewer than 16 bytes are left, so they fit.
    (pos, _) = escape_run(&mut tmp, pos, value, idx, bytes.len());
    tmp[pos] = b'"';
    buf.extend_from_slice(&tmp[..=pos]);
}

#[doc(hidden)]
pub fn write_number<S: AsRef<str>>(buf: &mut Vec<u8>, value: &Number<S>) -> Result<(), Error> {
    match value {
        Number::Int(value) => buf.extend_from_slice(itoa::Buffer::new().format(*value).as_bytes()),
        Number::BigInt(digits) => {
            let digits = digits.as_ref();
            if !is_json_integer(digits) {
                return Err(Error::InvalidInteger(digits.to_owned()));
            }
            buf.extend_from_slice(digits.as_bytes());
        }
        Number::Float(value) => write_float(buf, *value)?,
    }
    Ok(())
}

/// Whether `value` is an integer in JSON grammar: an optional `-`, then `0` or digits without a leading zero.
fn is_json_integer(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value).as_bytes();
    match digits {
        [b'0'] => true,
        [b'1'..=b'9', rest @ ..] => rest.iter().all(u8::is_ascii_digit),
        _ => false,
    }
}

/// Writes `value` like Python's `float.__repr__`: the shortest round-trip digits, in positional notation
/// for decimal exponents from -4 to 15 and in scientific notation (`1e+16`, `1e-05`) otherwise.
fn write_float(buf: &mut Vec<u8>, value: f64) -> Result<(), Error> {
    if !value.is_finite() {
        return Err(Error::NonFiniteFloat(value));
    }
    let mut buffer = zmij::Buffer::new();
    let formatted = buffer.format_finite(value).as_bytes();
    if value == 0.0 || value.abs() >= 1e-4 {
        // Same layout as `repr` here, digits included (both round ties to even).
        buf.extend_from_slice(formatted);
    } else {
        write_small_float(buf, formatted);
    }
    Ok(())
}

/// Rewrites `zmij` output below 1e-4 in `repr` layout: `0.000015` -> `1.5e-05`, `1e-7` -> `1e-07`.
fn write_small_float(buf: &mut Vec<u8>, formatted: &[u8]) {
    let (sign, formatted) = match formatted.split_first() {
        Some((b'-', rest)) => (&b"-"[..], rest),
        _ => (&b""[..], formatted),
    };
    buf.extend_from_slice(sign);
    if let Some(split) = formatted.iter().position(|&byte| byte == b'e') {
        // Already scientific: pad the exponent to two digits.
        let (mantissa, exponent) = (&formatted[..split], &formatted[split + 2..]);
        buf.extend_from_slice(mantissa);
        buf.extend_from_slice(b"e-");
        if exponent.len() < 2 {
            buf.push(b'0');
        }
        buf.extend_from_slice(exponent);
    } else {
        // Positional `0.0000d...`: the value is in [1e-5, 1e-4), so the exponent is always -5.
        let digits = formatted.strip_prefix(b"0.0000").unwrap_or(formatted);
        buf.push(digits[0]);
        if digits.len() > 1 {
            buf.push(b'.');
            buf.extend_from_slice(&digits[1..]);
        }
        buf.extend_from_slice(b"e-05");
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write;

    use test_case::test_case;

    use super::*;

    fn float(value: f64) -> String {
        let mut buf = Vec::new();
        write_float(&mut buf, value).expect("finite");
        String::from_utf8(buf).expect("ASCII")
    }

    fn string(value: &str) -> String {
        let mut buf = Vec::new();
        write_str(&mut buf, value);
        String::from_utf8(buf).expect("ASCII")
    }

    #[test]
    fn floats_match_python_repr() {
        for (value, expected) in [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (0.1, "0.1"),
            (2.5, "2.5"),
            (123.456, "123.456"),
            (1e-4, "0.0001"),
            (1e-5, "1e-05"),
            (1.5e-7, "1.5e-07"),
            (1e15, "1000000000000000.0"),
            (1e16, "1e+16"),
            (1.2345e16, "1.2345e+16"),
            (-1e100, "-1e+100"),
            (5e-324, "5e-324"),
            (1.5e-5, "1.5e-05"),
            (-1e-7, "-1e-07"),
            (1.2345e-100, "1.2345e-100"),
            (1_658_206_780_088_562.3, "1658206780088562.2"),
            (f64::MAX, "1.7976931348623157e+308"),
            (123_456_789.012_345_68, "123456789.01234569"),
        ] {
            assert_eq!(float(value), expected, "{value:?}");
        }
    }

    /// Escapes one char at a time: slow, and short enough to check by eye.
    fn escape_char_by_char(value: &str) -> String {
        let mut out = String::from("\"");
        for ch in value.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                ' '..='~' => out.push(ch),
                _ => {
                    let mut units = [0; 2];
                    for unit in ch.encode_utf16(&mut units) {
                        write!(out, "\\u{unit:04x}").expect("writing to a `String` cannot fail");
                    }
                }
            }
        }
        out.push('"');
        out
    }

    #[test]
    fn strings_match_char_by_char_escaping() {
        let alphabet = [
            'a',
            'Z',
            ' ',
            '~',
            '"',
            '\\',
            '\n',
            '\r',
            '\t',
            '\u{8}',
            '\u{c}',
            '\u{1}',
            '\u{7f}',
            '\u{e9}',
            '\u{65e5}',
            '\u{1f600}',
            '\u{7ff}',
            '\u{ffff}',
            '\u{10ffff}',
        ];
        // xorshift64: escapes and multi-byte chars land at every offset of the 16-byte chunks.
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..20_000 {
            let len = usize::try_from(next() % 80).expect("small");
            let clean = next() % 4 == 0;
            let value: String = (0..len)
                .map(|_| {
                    let pick = usize::try_from(next() % 1024).expect("small") % alphabet.len();
                    if clean {
                        alphabet[pick % 4]
                    } else {
                        alphabet[pick]
                    }
                })
                .collect();
            assert_eq!(string(&value), escape_char_by_char(&value), "{value:?}");
        }
    }

    #[test]
    fn non_finite_floats_are_rejected() {
        for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!(matches!(
                write_float(&mut Vec::new(), value),
                Err(Error::NonFiniteFloat(_))
            ));
        }
    }

    #[test_case("0" ; "zero")]
    #[test_case("-0" ; "negative zero")]
    #[test_case("7" ; "one digit")]
    #[test_case("-12345678901234567890" ; "negative")]
    #[test_case("98765432109876543210" ; "positive")]
    fn big_ints_are_written_as_is(digits: &str) {
        let mut buf = Vec::new();
        write_number(&mut buf, &Number::BigInt(digits)).expect("valid integer");
        assert_eq!(buf, digits.as_bytes());
    }

    #[test_case("" ; "empty")]
    #[test_case("-" ; "sign only")]
    #[test_case("01" ; "leading zero")]
    #[test_case("-01" ; "negative leading zero")]
    #[test_case("1.5" ; "fraction")]
    #[test_case("1e3" ; "exponent")]
    #[test_case("+1" ; "plus sign")]
    #[test_case("12a" ; "letter")]
    #[test_case(" 1" ; "space")]
    #[test_case("\u{661}" ; "non-ASCII digit")]
    fn big_ints_must_be_json_integers(digits: &str) {
        let error =
            write_number(&mut Vec::new(), &Number::BigInt(digits)).expect_err("not a JSON integer");
        assert!(matches!(error, Error::InvalidInteger(_)));
    }

    #[test]
    fn strings_match_python_ensure_ascii() {
        assert_eq!(string("plain"), r#""plain""#);
        assert_eq!(string("say \"hi\"\\\n"), r#""say \"hi\"\\\n""#);
        assert_eq!(
            string("\u{0}\u{1f}\t\r\u{8}\u{c}/\u{7f}"),
            r#""\u0000\u001f\t\r\b\f/\u007f""#
        );
        assert_eq!(
            string("caf\u{e9} \u{65e5}\u{672c}\u{8a9e} \u{1f600}"),
            "\"caf\\u00e9 \\u65e5\\u672c\\u8a9e \\ud83d\\ude00\""
        );
    }
}
