//! Start tag, end tag and attribute scanning.
//!
//! Tag and attribute names are ASCII-lowercased. The first duplicate attribute
//! wins. Unquoted values end at whitespace or `>`.

use super::{tag_end, Tokenizer};
use crate::character_references::decode_attribute_references;
use crate::token::Token;

impl<'a> Tokenizer<'a> {
    pub(super) fn start_tag(&mut self) -> Token {
        self.position += 1;
        let name = self.take_lowercased(&[' ', '\t', '\n', '\r', '\x0c', '/', '>']);
        let mut attributes: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;

        loop {
            self.skip_whitespace();
            let rest = &self.input[self.position..];
            if rest.is_empty() {
                // A tag that never reaches a `>` is dropped at end of input.
                self.position = self.input.len();
                return self.next_token();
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

            let attribute_name =
                self.take_lowercased(&[' ', '\t', '\n', '\r', '\x0c', '=', '/', '>']);
            self.skip_whitespace();
            let mut value = String::new();
            if self.input[self.position..].starts_with('=') {
                self.position += 1;
                self.skip_whitespace();
                value = self.attribute_value();
            }
            if !attribute_name.is_empty()
                && !attributes
                    .iter()
                    .any(|(existing, _)| existing == &attribute_name)
            {
                attributes.push((attribute_name, value));
            }
        }

        // A foreign `title` is not raw text, so the tree builder cancels this
        // state when the element turns out to be in a foreign namespace.
        self.begin_raw_text(&name);
        Token::StartTag {
            name,
            attributes,
            self_closing,
        }
    }

    fn attribute_value(&mut self) -> String {
        let rest = &self.input[self.position..];
        let Some(first) = rest.chars().next() else {
            return String::new();
        };
        if first == '"' || first == '\'' {
            self.position += first.len_utf8();
            let rest = &self.input[self.position..];
            let end = rest.find(first).unwrap_or(rest.len());
            let value = decode_attribute_references(&rest[..end]);
            self.position += end;
            if self.input[self.position..].starts_with(first) {
                self.position += first.len_utf8();
            }
            return value;
        }

        // An unquoted value ends at whitespace or `>`. Decoding the slice
        // directly copies the value once instead of twice.
        let end = unquoted_value_end(rest);
        let value = decode_attribute_references(&rest[..end]);
        self.position += end;
        value
    }

    pub(super) fn end_tag(&mut self) -> Token {
        self.position += 2;
        let name = self.take_lowercased(&[' ', '\t', '\n', '\r', '\x0c', '/', '>']);
        // Attributes in an end tag are a parse error, but the tag still closes
        // at its `>`, which a quoted value may hide.
        let Some(end) = tag_end(&self.input[self.position..]) else {
            // A tag that never reaches a `>` is dropped at end of input.
            self.position = self.input.len();
            return self.next_token();
        };
        self.position += end + 1;
        Token::EndTag { name }
    }
}

/// Returns the length of an unquoted attribute value.
fn unquoted_value_end(rest: &str) -> usize {
    rest.as_bytes()
        .iter()
        .position(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c | b'>'))
        .unwrap_or(rest.len())
}
