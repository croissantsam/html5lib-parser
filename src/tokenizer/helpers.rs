//! Free helpers of the tokenizer: shared scans, suffix holds and token ownership.

use std::borrow::Cow;

use crate::token::Token;

pub(super) fn own_token(token: Token<'_>) -> Token<'static> {
    match token {
        Token::Text(text) => Token::Text(Cow::Owned(text.into_owned())),
        Token::StartTag {
            name,
            attributes,
            self_closing,
        } => Token::StartTag {
            name: Cow::Owned(name.into_owned()),
            attributes: attributes
                .into_iter()
                .map(|(name, value)| {
                    (
                        Cow::Owned(name.into_owned()),
                        Cow::Owned(value.into_owned()),
                    )
                })
                .collect(),
            self_closing,
        },
        Token::EndTag { name } => Token::EndTag {
            name: Cow::Owned(name.into_owned()),
        },
        Token::Comment(text) => Token::Comment(text),
        Token::ProcessingInstruction { target, data } => {
            Token::ProcessingInstruction { target, data }
        }
        Token::Doctype {
            name,
            public_id,
            system_id,
            force_quirks,
        } => Token::Doctype {
            name,
            public_id,
            system_id,
            force_quirks,
        },
        Token::Eof => Token::Eof,
    }
}

/// Returns the longest suffix of `content` that may start a close tag of
/// `name`, or an escape sequence of a script, so it can wait for more input.
pub(super) fn raw_hold_suffix(content: &str, name: &str) -> usize {
    let close = format!("</{name}");
    let mut patterns: Vec<&str> = vec![close.as_str()];
    if name.eq_ignore_ascii_case("script") {
        patterns.push("<!--");
        patterns.push("-->");
        patterns.push("<script");
    }
    let max = patterns
        .iter()
        .map(|pattern| pattern.len())
        .max()
        .unwrap_or(0);
    let limit = content.len().min(max);
    for length in (1..=limit).rev() {
        let start = content.len() - length;
        if !content.is_char_boundary(start) {
            continue;
        }
        let suffix = &content[start..];
        for pattern in &patterns {
            if length <= pattern.len()
                && suffix
                    .bytes()
                    .zip(pattern.bytes())
                    .all(|(left, right)| left.to_ascii_lowercase() == right)
            {
                return length;
            }
        }
    }
    0
}

/// Returns the length of text that has no incomplete trailing character
/// reference.
pub(super) fn reference_safe_cut(text: &str) -> usize {
    let Some(index) = text.rfind('&') else {
        return text.len();
    };
    let tail = &text[index + 1..];
    if tail.is_empty() {
        return index;
    }
    if let Some(rest) = tail.strip_prefix('#') {
        if rest.is_empty() {
            return index;
        }
        let (hex, digits) =
            if let Some(hex) = rest.strip_prefix('x').or_else(|| rest.strip_prefix('X')) {
                (true, hex)
            } else {
                (false, rest)
            };
        if digits.is_empty()
            || (hex
                && digits
                    .chars()
                    .all(|character| character.is_ascii_hexdigit()))
            || (!hex && digits.chars().all(|character| character.is_ascii_digit()))
        {
            return index;
        }
        return text.len();
    }
    if tail
        .chars()
        .all(|character| character.is_ascii_alphanumeric())
    {
        return index;
    }
    text.len()
}

/// Reports whether the markup at the start of `rest` is complete.
pub(super) fn data_markup_complete(rest: &str) -> bool {
    if rest == "<" {
        return false;
    }
    if rest.starts_with("<!--") {
        return comment_end(rest).is_some();
    }
    if let Some(after) = rest.strip_prefix("<!") {
        let lower = rest[..rest.len().min(9)].to_ascii_lowercase();
        if ("<!--".starts_with(&lower) && lower.len() < 4)
            || ("<!doctype".starts_with(&lower) && lower.len() < 9)
            || "<![cdata[".starts_with(&rest.to_ascii_lowercase()[..rest.len().min(9)])
                && rest.len() < 9
        {
            return false;
        }
        if rest.starts_with("<![CDATA[") {
            return rest.contains("]]>");
        }
        return tag_end(after).is_some();
    }
    if let Some(after) = rest.strip_prefix("<?") {
        return tag_end(after).is_some();
    }
    if let Some(after) = rest.strip_prefix("</") {
        let Some(first) = after.chars().next() else {
            return false;
        };
        if first == '>' {
            return true;
        }
        if first.is_ascii_alphabetic() {
            return tag_end(after).is_some();
        }
        return after.contains('>');
    }
    let after = &rest[1..];
    let Some(first) = after.chars().next() else {
        return false;
    };
    if first.is_ascii_alphabetic() {
        return tag_end(after).is_some();
    }
    true
}

/// Returns the length of the text at the start of `slice` that holds none of
/// `stop`.
pub(super) fn scan_until(slice: &str, stop: &[char]) -> usize {
    match ascii_stop_mask(stop) {
        // Every stop set here is ASCII, so a byte scan with one bit test per
        // byte is enough. Bytes of a multi-byte character are all above `0x7f`
        // and cannot match.
        Some(mask) => slice
            .as_bytes()
            .iter()
            .position(|byte| *byte < 0x80 && (mask >> byte) & 1 == 1)
            .unwrap_or(slice.len()),
        None => slice
            .char_indices()
            .find(|(_, character)| stop.contains(character))
            .map(|(index, _)| index)
            .unwrap_or(slice.len()),
    }
}

/// Moves `position` past the ASCII whitespace at the start of `input`.
pub(super) fn skip_whitespace(input: &str, position: &mut usize) {
    let bytes = input.as_bytes();
    let mut at = *position;
    while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    *position = at;
}

/// Reports whether `text` starts with `prefix`, ignoring ASCII case.
pub(super) fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

/// Returns `text` in ASCII lowercase, borrowed when it already is.
pub(super) fn lowercased(text: &str) -> Cow<'_, str> {
    if text.is_ascii() && !text.bytes().any(|byte| byte.is_ascii_uppercase()) {
        return Cow::Borrowed(text);
    }
    let mut text = text.to_owned();
    text.make_ascii_lowercase();
    Cow::Owned(text)
}

/// Turns a stop set into a mask of its ASCII bytes, or `None` when one of them
/// is not ASCII.
pub(super) fn ascii_stop_mask(stop: &[char]) -> Option<u128> {
    let mut mask = 0u128;
    for character in stop {
        let byte = u32::from(*character);
        if byte >= 0x80 {
            return None;
        }
        mask |= 1u128 << byte;
    }
    Some(mask)
}

/// Finds the `>` that ends a tag, counted from just after its name.
///
/// A `>` inside a quoted attribute value does not end the tag. Returns `None`
/// when the input ends before the tag closes.
pub(crate) fn tag_end(rest: &str) -> Option<usize> {
    let mut quote = None;
    for (index, character) in rest.char_indices() {
        match quote {
            Some(open) => {
                if character == open {
                    quote = None;
                }
            }
            None => match character {
                '"' | '\'' => quote = Some(character),
                '>' => return Some(index),
                _ => {}
            },
        }
    }
    None
}

/// Finds the end of a comment: `-->`, or the `--!>` form that also ends one.
pub(super) fn comment_end(rest: &str) -> Option<(usize, usize)> {
    let plain = rest.find("-->").map(|index| (index, 3));
    let bang = rest.find("--!>").map(|index| (index, 4));
    match (plain, bang) {
        (Some(left), Some(right)) => Some(if left.0 <= right.0 { left } else { right }),
        (found, None) | (None, found) => found,
    }
}
