//! Raw text, RCDATA and script data handling.
//!
//! `script`, `style`, `xmp`, `iframe`, `noembed` and `noframes` keep their
//! contents verbatim, and a `noscript` does too while scripting is on. `title`
//! and `textarea` keep their contents as text but decode character references.
//! `plaintext` keeps the rest of the input.

use crate::tokenizer::tag_end;

/// Raw text scanning state for one open raw text element.
#[derive(Clone)]
pub(crate) struct RawText {
    pub(crate) name: String,
    pub(crate) decode_references: bool,
    /// `plaintext` has no end tag: it keeps the rest of the input.
    pub(crate) to_end: bool,
    /// A `textarea` drops one newline that starts its content.
    pub(crate) drop_newline: bool,
}

/// The end of the content of one raw text element.
pub(crate) struct RawTextEnd {
    /// Byte offset of the close tag, counted from the first content byte.
    pub(crate) offset: usize,
    /// The close tag never reaches a `>`, so it and the rest of the input are
    /// dropped.
    pub(crate) cut_off: bool,
}

/// Returns the raw text state for an element name, if it is a raw text element.
///
/// A `noscript` element is a raw text element only when scripting is on. With
/// scripting off its children are markup, which the tree builder parses.
pub(crate) fn raw_text_for(name: &str, scripting: bool) -> Option<RawText> {
    match name {
        "script" | "style" | "xmp" | "iframe" | "noembed" | "noframes" => Some(RawText {
            name: name.to_owned(),
            decode_references: false,
            to_end: false,
            drop_newline: false,
        }),
        "plaintext" => Some(RawText {
            name: name.to_owned(),
            decode_references: false,
            to_end: true,
            drop_newline: false,
        }),
        "textarea" => Some(RawText {
            name: name.to_owned(),
            decode_references: true,
            to_end: false,
            drop_newline: true,
        }),
        "title" => Some(RawText {
            name: name.to_owned(),
            decode_references: true,
            to_end: false,
            drop_newline: false,
        }),
        "noscript" if scripting => Some(RawText {
            name: name.to_owned(),
            decode_references: false,
            to_end: false,
            drop_newline: false,
        }),
        _ => None,
    }
}

/// Finds the end of the content of a raw text element.
///
/// The content stops at a close tag for `name`; a close tag cut off before its
/// `>` stops it at end of input, and is dropped.
///
/// A `script` element also follows the escaped states of the script data
/// tokenizer: `<!--` enters them, a `<script` tag in the escaped state enters
/// the double escaped state, and `-->` leaves both. A `</script` tag in those
/// states does not close the element.
pub(crate) fn find_raw_end(input: &str, name: &str, script: bool) -> Option<RawTextEnd> {
    let mut index = 0;
    let mut escaped = false;
    let mut double = false;
    while index < input.len() {
        let rest = &input[index..];
        let bytes = rest.as_bytes();
        if script && double {
            if rest.starts_with("-->") {
                double = false;
                escaped = false;
                index += 3;
                continue;
            }
            if starts_a_tag(bytes, b"</script") {
                // The tag leaves the double escaped state without closing.
                double = false;
                index += 8;
                continue;
            }
        } else if script && escaped {
            if rest.starts_with("-->") {
                escaped = false;
                index += 3;
                continue;
            }
            if starts_a_tag(bytes, b"<script") {
                double = true;
                index += 7;
                continue;
            }
        } else if script && rest.starts_with("<!--") {
            escaped = true;
            index += 4;
            continue;
        }
        if let Some(cut_off) = closes_at(rest, name) {
            return Some(RawTextEnd {
                offset: index,
                cut_off,
            });
        }
        index += rest.chars().next().map_or(1, char::len_utf8);
    }
    None
}

/// Reports a close tag for `name` at the start of `rest`.
///
/// `Some(false)` is a complete tag, `Some(true)` a tag cut off at end of input,
/// and `None` no close tag for that name.
fn closes_at(rest: &str, name: &str) -> Option<bool> {
    let after = rest.strip_prefix("</")?;
    if !after
        .get(..name.len())
        .is_some_and(|candidate| candidate.eq_ignore_ascii_case(name))
    {
        return None;
    }
    let tail = &after[name.len()..];
    // The name must end there, not continue as `</scriptx>`.
    let boundary = tail.chars().next().is_some_and(is_tag_boundary);
    if !boundary {
        return None;
    }
    match tag_end(tail) {
        // A `<` before the `>` restarts the tag, so this is no close tag.
        Some(end) if tail[..end].contains('<') => None,
        Some(_) => Some(false),
        // Without a `>` the tag never ends, so the rest of the input is lost.
        None => Some(true),
    }
}

/// Returns `true` when `bytes` starts with `prefix` and a tag boundary follows.
fn starts_a_tag(bytes: &[u8], prefix: &[u8]) -> bool {
    bytes.len() > prefix.len()
        && bytes[..prefix.len()].eq_ignore_ascii_case(prefix)
        && is_tag_boundary(bytes[prefix.len()] as char)
}

/// Returns `true` for the characters that end a tag name.
fn is_tag_boundary(character: char) -> bool {
    character.is_ascii_whitespace() || character == '/' || character == '>'
}
