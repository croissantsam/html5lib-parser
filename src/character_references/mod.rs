//! Character reference decoding for text and attribute values.
//!
//! The named table is the full WHATWG list, generated into `table.rs`. A named
//! reference matches by longest prefix, with its semicolon, or without it for
//! the legacy names. Numeric references accept the decimal and hexadecimal
//! forms, with or without a semicolon, and the C1 range maps to Windows-1252.

mod table;

use std::borrow::Cow;
use table::NAMED;

/// The longest reference name, including its semicolon.
const MAX_NAME: usize = 32;

/// Replaces character references in text with characters.
///
/// A text with no `&` comes back borrowed, so the caller copies nothing.
pub(crate) fn decode_character_references(value: &str) -> Cow<'_, str> {
    decode(value, false)
}

/// Replaces character references in an attribute value with characters.
///
/// A legacy reference that has no semicolon stays literal when it is followed by
/// an ASCII letter, digit or `=`, as the specification requires.
pub(crate) fn decode_attribute_references(value: &str) -> Cow<'_, str> {
    decode(value, true)
}

fn decode(value: &str, in_attribute: bool) -> Cow<'_, str> {
    if !value.contains('&') {
        return Cow::Borrowed(value);
    }
    let mut output = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(index) = rest.find('&') {
        output.push_str(&rest[..index]);
        let after = &rest[index + 1..];
        match reference(after, in_attribute) {
            Some((text, consumed)) => {
                output.push_str(&text);
                rest = &after[consumed..];
            }
            None => {
                output.push('&');
                rest = after;
            }
        }
    }
    output.push_str(rest);
    Cow::Owned(output)
}

/// Decodes one reference after its `&`, with the number of bytes it used.
fn reference(after: &str, in_attribute: bool) -> Option<(Cow<'static, str>, usize)> {
    if after.starts_with('#') {
        return numeric(after);
    }
    let (length, value, legacy) = named(after)?;
    if legacy && in_attribute {
        let next = after[length..].chars().next();
        if next.is_some_and(|character| character.is_ascii_alphanumeric() || character == '=') {
            return None;
        }
    }
    Some((Cow::Borrowed(value), length))
}

/// Finds the longest named reference that starts `after`.
fn named(after: &str) -> Option<(usize, &'static str, bool)> {
    let bytes = after.as_bytes();
    let limit = bytes.len().min(MAX_NAME);
    for length in (2..=limit).rev() {
        if !after.is_char_boundary(length) {
            continue;
        }
        let candidate = &bytes[..length];
        if let Ok(index) = NAMED.binary_search_by(|(name, _)| name.as_bytes().cmp(candidate)) {
            let (name, value) = NAMED[index];
            return Some((length, value, !name.ends_with(';')));
        }
    }
    None
}

/// Decodes a decimal or hexadecimal numeric reference.
fn numeric(after: &str) -> Option<(Cow<'static, str>, usize)> {
    let digits = &after[1..];
    let (hexadecimal, digits) = match digits
        .strip_prefix('x')
        .or_else(|| digits.strip_prefix('X'))
    {
        Some(rest) => (true, rest),
        None => (false, digits),
    };
    let count = if hexadecimal {
        digits.bytes().take_while(u8::is_ascii_hexdigit).count()
    } else {
        digits.bytes().take_while(u8::is_ascii_digit).count()
    };
    if count == 0 {
        return None;
    }
    let radix = if hexadecimal { 16 } else { 10 };
    let value = u32::from_str_radix(&digits[..count], radix).unwrap_or(0xfffd);
    let consumed =
        1 + usize::from(hexadecimal) + count + usize::from(digits[count..].starts_with(';'));
    Some((Cow::Owned(numeric_character(value).to_string()), consumed))
}

/// Maps one numeric reference value to its character.
fn numeric_character(value: u32) -> char {
    let value = match value {
        0 => 0xfffd,
        0x80..=0x9f => c1_character(value),
        _ => value,
    };
    char::from_u32(value).unwrap_or('\u{fffd}')
}

/// Maps the C1 range to the Windows-1252 characters the specification names.
fn c1_character(value: u32) -> u32 {
    match value {
        0x80 => 0x20ac,
        0x82 => 0x201a,
        0x83 => 0x0192,
        0x84 => 0x201e,
        0x85 => 0x2026,
        0x86 => 0x2020,
        0x87 => 0x2021,
        0x88 => 0x02c6,
        0x89 => 0x2030,
        0x8a => 0x0160,
        0x8b => 0x2039,
        0x8c => 0x0152,
        0x8e => 0x017d,
        0x91 => 0x2018,
        0x92 => 0x2019,
        0x93 => 0x201c,
        0x94 => 0x201d,
        0x95 => 0x2022,
        0x96 => 0x2013,
        0x97 => 0x2014,
        0x98 => 0x02dc,
        0x99 => 0x2122,
        0x9a => 0x0161,
        0x9b => 0x203a,
        0x9c => 0x0153,
        0x9e => 0x017e,
        0x9f => 0x0178,
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::{decode_attribute_references, decode_character_references};

    #[test]
    fn decodes_a_reference_that_has_no_semicolon() {
        assert_eq!(decode_character_references("FOO&gtBAR"), "FOO>BAR");
        assert_eq!(decode_character_references("FOO&gt BAR"), "FOO> BAR");
    }

    #[test]
    fn uses_the_longest_name_and_keeps_the_rest() {
        assert_eq!(
            decode_character_references("I'm &notit; I tell you"),
            "I'm \u{ac}it; I tell you"
        );
        assert_eq!(
            decode_character_references("I'm &notin; I tell you"),
            "I'm \u{2209} I tell you"
        );
    }

    #[test]
    fn decodes_numeric_references_without_a_semicolon() {
        assert_eq!(decode_character_references("FOO&#xBAR"), "FOO\u{ba}R");
        assert_eq!(decode_character_references("FOO&#41BAR"), "FOO)BAR");
        assert_eq!(decode_character_references("FOO&#x41ZOO"), "FOOAZOO");
    }

    #[test]
    fn maps_nul_and_the_c1_range() {
        assert_eq!(
            decode_character_references("FOO&#x0000;ZOO"),
            "FOO\u{fffd}ZOO"
        );
        assert_eq!(
            decode_character_references("FOO&#x0080;ZOO"),
            "FOO\u{20ac}ZOO"
        );
        assert_eq!(
            decode_character_references("FOO&#x009F;ZOO"),
            "FOO\u{178}ZOO"
        );
    }

    #[test]
    fn an_attribute_keeps_a_legacy_reference_before_a_name_or_equals() {
        assert_eq!(decode_attribute_references("x&amp=y"), "x&amp=y");
        assert_eq!(decode_attribute_references("x&ampy"), "x&ampy");
        assert_eq!(decode_attribute_references("x&amp;"), "x&");
        assert_eq!(decode_character_references("x&amp=y"), "x&=y");
    }
}
