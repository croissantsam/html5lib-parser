//! Start tag, end tag and attribute scanning.
//!
//! Tag and attribute names are ASCII-lowercased. The first duplicate attribute
//! wins. Unquoted values end at whitespace or `>`.
//!
//! A name or a value that needs no change stays borrowed from the input, so a
//! plain tag allocates nothing.

use std::borrow::Cow;

use super::{Tokenizer, lowercased, scan_until, skip_whitespace, tag_end};
use crate::character_references::decode_attribute_references;
use crate::raw_text::raw_text_for;
use crate::token::Token;

/// The characters that end a tag name.
const NAME_STOP: &[char] = &[' ', '\t', '\n', '\r', '\x0c', '/', '>'];

/// The characters that end an attribute name.
const ATTRIBUTE_NAME_STOP: &[char] = &[' ', '\t', '\n', '\r', '\x0c', '=', '/', '>'];

impl<'a> Tokenizer<'a> {
    pub(super) fn start_tag(&mut self) -> Token<'_> {
        let name_start = self.position + 1;
        let name_end = name_start + scan_until(&self.input[name_start..], NAME_STOP);
        self.position = name_end;
        let name = lowercased(&self.input[name_start..name_end]);
        // A foreign `title` is not raw text, so the tree builder cancels this
        // state when the element turns out to be in a foreign namespace.
        self.raw = raw_text_for(&name, self.scripting);

        let mut attributes: Vec<(Cow<'_, str>, Cow<'_, str>)> = Vec::new();
        let mut self_closing = false;

        loop {
            skip_whitespace(&self.input, &mut self.position);
            let rest = &self.input[self.position..];
            if rest.is_empty() {
                // A tag that never reaches a `>` is dropped at end of input,
                // which is where the tokenizer reports end of file. The raw
                // text state is set only by a tag that closes.
                self.raw = None;
                self.position = self.input.len();
                return Token::Eof;
            }
            if rest.starts_with('>') {
                self.position += 1;
                break;
            }
            if rest.starts_with("/>") {
                self.position += 2;
                self_closing = true;
                break;
            }
            if rest.starts_with('/') {
                self.position += 1;
                continue;
            }

            let attribute_start = self.position;
            let attribute_end =
                attribute_start + scan_until(&self.input[attribute_start..], ATTRIBUTE_NAME_STOP);
            self.position = attribute_end;
            let attribute_name = lowercased(&self.input[attribute_start..attribute_end]);
            skip_whitespace(&self.input, &mut self.position);
            let mut value: Cow<'_, str> = Cow::Borrowed("");
            if self.input[self.position..].starts_with('=') {
                self.position += 1;
                skip_whitespace(&self.input, &mut self.position);
                value = attribute_value(&self.input, &mut self.position);
            }
            if !attribute_name.is_empty()
                && !attributes
                    .iter()
                    .any(|(existing, _)| existing.as_ref() == attribute_name.as_ref())
            {
                attributes.push((attribute_name, value));
            }
        }

        Token::StartTag {
            name,
            attributes,
            self_closing,
        }
    }

    pub(super) fn end_tag(&mut self) -> Token<'_> {
        let name_start = self.position + 2;
        let name_end = name_start + scan_until(&self.input[name_start..], NAME_STOP);
        // Attributes in an end tag are a parse error, but the tag still closes
        // at its `>`, which a quoted value may hide.
        let Some(end) = tag_end(&self.input[name_end..]) else {
            // A tag that never reaches a `>` is dropped at end of input.
            self.position = self.input.len();
            return self.next_token();
        };
        self.position = name_end + end + 1;
        let name = lowercased(&self.input[name_start..name_end]);
        Token::EndTag { name }
    }
}

/// Returns an attribute value and moves `position` past it.
///
/// A value with no character reference stays borrowed from `input`.
fn attribute_value<'s>(input: &'s str, position: &mut usize) -> Cow<'s, str> {
    let rest = &input[*position..];
    let Some(first) = rest.chars().next() else {
        return Cow::Borrowed("");
    };
    if first == '"' || first == '\'' {
        *position += first.len_utf8();
        let rest = &input[*position..];
        let end = rest.find(first).unwrap_or(rest.len());
        let value = decode_attribute_references(&rest[..end]);
        *position += end;
        if input[*position..].starts_with(first) {
            *position += first.len_utf8();
        }
        return value;
    }

    // An unquoted value ends at whitespace or `>`.
    let end = unquoted_value_end(rest);
    let value = decode_attribute_references(&rest[..end]);
    *position += end;
    value
}

/// Returns the length of an unquoted attribute value.
fn unquoted_value_end(rest: &str) -> usize {
    rest.as_bytes()
        .iter()
        .position(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'>'))
        .unwrap_or(rest.len())
}
