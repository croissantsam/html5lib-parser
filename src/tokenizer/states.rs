//! Tokenizer states: markup, comments, CDATA sections and raw text.

use std::borrow::Cow;

use super::Tokenizer;
use super::helpers::comment_end;
use crate::character_references::decode_character_references;
use crate::raw_text::{RawTextEnd, find_raw_end};
use crate::token::Token;

impl<'a> Tokenizer<'a> {
    pub(crate) fn next_token(&mut self) -> Token<'_> {
        if self.cdata_state {
            return self.cdata_section();
        }
        if self.raw.is_some() {
            return self.raw_text();
        }
        if self.position >= self.input.len() {
            return Token::Eof;
        }

        let remaining = &self.input[self.position..];
        // Text is the most common token, so leave the markup checks to the
        // calls that can match one.
        if !remaining.starts_with('<') {
            return self.text_until_tag();
        }
        if remaining.starts_with("<!--") {
            return self.comment();
        }
        if remaining
            .get(..9)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("<!doctype"))
        {
            return self.doctype();
        }
        if remaining.starts_with("<![CDATA[") {
            return self.cdata();
        }
        if remaining.starts_with("<!") {
            return self.bogus_comment(2);
        }
        if let Some(body) = remaining.strip_prefix("<?") {
            // An unterminated target is dropped at end of input, as the
            // specification discards a token whose markup never closes. A
            // stray `?` with no target still makes a bogus comment.
            let target_like = body
                .chars()
                .next()
                .is_some_and(|character| character.is_ascii_alphabetic() || character == '_');
            let reserved = body
                .get(..3)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("xml"));
            if !body.contains('>') && (body.is_empty() || (target_like && !reserved)) {
                self.position = self.input.len();
                return Token::Eof;
            }
            return match self.processing_instruction() {
                Some(token) => token,
                None => self.bogus_comment(1),
            };
        }
        if let Some(after_slash) = remaining.strip_prefix("</") {
            match after_slash.chars().next() {
                Some(character) if character.is_ascii_alphabetic() => return self.end_tag(),
                // `</>` names no element, so it produces no token.
                Some('>') => {
                    self.position += 3;
                    return self.next_token();
                }
                // `</#` and `</ COMMENT >` start a bogus comment.
                Some(_) => return self.bogus_comment(2),
                // A `</` at end of input stays text.
                None => {}
            }
        }
        // `remaining` starts with `<` here, and every branch above returned.
        let after_angle = &remaining[1..];
        if after_angle
            .chars()
            .next()
            .is_some_and(|character| character.is_ascii_alphabetic())
        {
            return self.start_tag();
        }
        self.position += 1;
        Token::Text(Cow::Borrowed("<"))
    }

    fn text_until_tag(&mut self) -> Token<'_> {
        let rest = &self.input[self.position..];
        let end = rest.find('<').unwrap_or(rest.len());
        // A run of characters is one token, whitespace included: an insertion
        // mode that keeps whitespace where it is splits the run itself.
        let text = &rest[..end];
        self.position += end;
        // Text with no `&` stays borrowed, so the usual run copies nothing.
        Token::Text(decode_character_references(text))
    }

    fn comment(&mut self) -> Token<'_> {
        self.position += 4;
        let rest = &self.input[self.position..];
        // `<!-->` and `<!--->` close an empty comment at once.
        if rest.starts_with('>') {
            self.position += 1;
            return Token::Comment(String::new());
        }
        if rest.starts_with("->") {
            self.position += 2;
            return Token::Comment(String::new());
        }
        let end = comment_end(rest);
        let Some((index, length)) = end else {
            // A comment that reaches the end of the input keeps the dashes
            // that started its end out of the data, as the states do.
            let content = rest
                .strip_suffix("--")
                .or_else(|| rest.strip_suffix('-'))
                .unwrap_or(rest)
                .to_owned();
            self.position = self.input.len();
            return Token::Comment(content.replace('\0', "\u{fffd}"));
        };
        let content = rest[..index].to_owned();
        self.position += index + length;
        Token::Comment(content.replace('\0', "\u{fffd}"))
    }

    /// Scans a `<?target data?>` sequence.
    ///
    /// Returns `None` when the target is not valid, or starts with `xml`, so
    /// the caller falls back to a bogus comment. The cursor moves only on a
    /// match.
    fn processing_instruction(&mut self) -> Option<Token<'static>> {
        let rest = &self.input[self.position + 2..];
        let mut chars = rest.char_indices();
        let (_, first) = chars.next()?;
        if !(first.is_ascii_alphabetic() || first == '_') {
            return None;
        }
        let mut end = first.len_utf8();
        for (index, character) in chars {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                end = index + character.len_utf8();
            } else {
                break;
            }
        }
        let target = &rest[..end];
        if target
            .get(..3)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("xml"))
        {
            return None;
        }
        let after = &rest[end..];
        let mut after_chars = after.chars();
        let next = after_chars.next()?;
        if !(next.is_ascii_whitespace() || next == '?' || next == '>') {
            return None;
        }

        let data_start = end + after.len() - after.trim_start().len();
        let data_rest = &rest[data_start..];
        // A `>` inside a quoted pseudo-attribute belongs to the data, not to
        // the end of the instruction.
        let mut quote: Option<u8> = None;
        let mut data_end = data_rest.len();
        for (index, byte) in data_rest.bytes().enumerate() {
            match quote {
                Some(open) if byte == open => quote = None,
                Some(_) => {}
                None if (byte == b'"' || byte == b'\'')
                    && data_rest[index + 1..].contains(byte as char) =>
                {
                    quote = Some(byte);
                }
                None if byte == b'>' => {
                    data_end = index;
                    break;
                }
                None => {}
            }
        }
        let data = data_rest[..data_end]
            .strip_suffix('?')
            .unwrap_or(&data_rest[..data_end]);
        let consumed = 2 + data_start + data_end + usize::from(data_end < data_rest.len());
        self.position += consumed;
        Some(Token::ProcessingInstruction {
            target: target.to_owned(),
            data: data.replace('\0', "\u{fffd}"),
        })
    }

    /// Scans a `<![CDATA[ ... ]]>` section.
    ///
    /// The section ends at `]]>`, not at the first `>`, so `<` and `>` inside
    /// it are text. The tokenizer has no namespace, so it cannot tell whether
    /// the section is text or a bogus comment: the token is a comment that
    /// starts with a NUL, which no real comment holds. The tree builder keeps
    /// it as text in foreign content and as the usual comment elsewhere.
    fn cdata(&mut self) -> Token<'_> {
        self.position += 9;
        let rest = &self.input[self.position..];
        match rest.find("]]>") {
            Some(index) => {
                let text = rest[..index].to_owned();
                self.position += index + 3;
                Token::Comment(format!("\0{text}"))
            }
            None => {
                let text = rest.to_owned();
                self.position = self.input.len();
                Token::Comment(format!("\0{text}"))
            }
        }
    }

    fn bogus_comment(&mut self, marker: usize) -> Token<'_> {
        self.position += marker;
        let rest = &self.input[self.position..];
        let end = rest.find('>').unwrap_or(rest.len());
        let content = rest[..end].to_owned();
        self.position += end;
        if self.input[self.position..].starts_with('>') {
            self.position += 1;
        }
        Token::Comment(content.replace('\0', "\u{fffd}"))
    }

    /// Moves the cursor past the next `>`, or to the end of the input.
    pub(super) fn skip_to_gt(&mut self) {
        match self.input[self.position..].find('>') {
            Some(index) => self.position += index + 1,
            None => self.position = self.input.len(),
        }
    }

    /// Reads the rest of the input in the CDATA section state.
    ///
    /// The section ends at `]]>`, which returns the tokenizer to the data
    /// state. Its text is character data, not a CDATA comment.
    fn cdata_section(&mut self) -> Token<'_> {
        let rest = &self.input[self.position..];
        if rest.is_empty() {
            return Token::Eof;
        }
        let (text, consumed) = match rest.find("]]>") {
            Some(index) => {
                self.cdata_state = false;
                (&rest[..index], index + 3)
            }
            None => (rest, rest.len()),
        };
        let text = text.replace('\0', "\u{fffd}");
        self.position += consumed;
        Token::Text(Cow::Owned(text))
    }

    fn raw_text(&mut self) -> Token<'_> {
        let Some(raw) = self.raw.as_ref() else {
            return Token::Eof;
        };
        let name = raw.name.clone();
        let decode = raw.decode_references;
        let to_end = raw.to_end;
        let drop_newline = raw.drop_newline;
        let content = &self.input[self.position..];
        let end = if to_end {
            RawTextEnd {
                offset: content.len(),
                cut_off: false,
            }
        } else {
            find_raw_end(content, &name, name == "script").unwrap_or(RawTextEnd {
                offset: content.len(),
                cut_off: false,
            })
        };
        // A `textarea` drops one newline directly after its start tag.
        let mut start = 0;
        if drop_newline && content.starts_with("\r\n") {
            start = 2;
        } else if drop_newline && content.starts_with('\n') {
            start = 1;
        }
        let stop = end.offset;
        // A close tag cut off before its `>` is dropped with the rest of the
        // input, so no end tag token follows the text.
        let text_start = self.position + start;
        self.position = if end.cut_off {
            self.input.len()
        } else {
            self.position + end.offset
        };
        self.raw = None;
        if stop == start {
            return self.next_token();
        }
        let text = &self.input[text_start..self.position.min(text_start + stop - start)];
        // A NUL in raw text has no representation, so it becomes U+FFFD.
        if !text.contains('\0') {
            return if decode {
                Token::Text(decode_character_references(text))
            } else {
                Token::Text(Cow::Borrowed(text))
            };
        }
        let text = text.replace('\0', "\u{fffd}");
        if decode {
            Token::Text(Cow::Owned(decode_character_references(&text).into_owned()))
        } else {
            Token::Text(Cow::Owned(text))
        }
    }
}
