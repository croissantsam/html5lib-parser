//! Streaming HTML tokenizer over decoded UTF-8 text.
//!
//! The tokenizer holds a cursor into the input and returns one token per call.
//! Tag and attribute scanning lives in [`tag`]; raw text and RCDATA elements
//! are tracked so their contents are not parsed as markup.

mod tag;

use std::borrow::Cow;

use crate::character_references::decode_character_references;
use crate::raw_text::{find_raw_end, RawText, RawTextEnd};
use crate::token::Token;

/// Streaming HTML tokenizer over decoded UTF-8 text.
pub(crate) struct Tokenizer<'a> {
    input: Cow<'a, str>,
    position: usize,
    raw: Option<RawText>,
    scripting: bool,
}

impl<'a> Tokenizer<'a> {
    #[cfg(test)]
    pub(crate) fn new(input: &'a str) -> Self {
        Self::with_scripting(input, false)
    }

    pub(crate) fn with_scripting(input: &'a str, scripting: bool) -> Self {
        // Input stream preprocessing turns CR and CRLF into LF before the
        // tokenizer sees them, so a carriage return never reaches a token.
        let input = if input.contains('\r') {
            Cow::Owned(input.replace("\r\n", "\n").replace('\r', "\n"))
        } else {
            Cow::Borrowed(input)
        };
        Self {
            input,
            position: 0,
            raw: None,
            scripting,
        }
    }

    /// Inserts `text` at the current position, so the tokenizer reads it next.
    ///
    /// The tree builder uses this for the text that a script wrote with
    /// `document.write`: the text belongs where the script ended.
    pub(super) fn inject(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let position = self.position;
        self.input.to_mut().insert_str(position, text);
    }

    /// Drops a raw text state that a foreign element does not use.
    ///
    /// Raw text belongs to HTML elements: an SVG `title` keeps its markup, so
    /// the tree builder cancels the state once it knows the namespace.
    pub(super) fn cancel_raw_text(&mut self) {
        self.raw = None;
    }

    pub(crate) fn next_token(&mut self) -> Token<'_> {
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
        let data_end = data_rest.find('>').unwrap_or(data_rest.len());
        let data = data_rest[..data_end]
            .strip_suffix('?')
            .unwrap_or(&data_rest[..data_end]);
        let consumed = 2 + data_start + data_end + usize::from(data_end < data_rest.len());
        self.position += consumed;
        Some(Token::ProcessingInstruction {
            target: target.to_owned(),
            data: data.to_owned(),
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

    fn doctype(&mut self) -> Token<'_> {
        self.position += 9;
        self.skip_whitespace();
        let name = self.take_lowercased(&[' ', '\t', '\n', '\r', '\x0c', '>']);
        let mut public_id = None;
        let mut system_id = None;
        self.skip_whitespace();

        if self.starts_with_keyword("public") {
            self.position += 6;
            public_id = self.quoted_doctype_id();
            self.skip_whitespace();
            system_id = self.quoted_doctype_id();
        } else if self.starts_with_keyword("system") {
            self.position += 6;
            system_id = self.quoted_doctype_id();
        }

        if let Some(end) = self.input[self.position..].find('>') {
            self.position += end + 1;
        } else {
            self.position = self.input.len();
        }
        Token::Doctype {
            name,
            public_id,
            system_id,
        }
    }

    fn starts_with_keyword(&self, keyword: &str) -> bool {
        let rest = &self.input[self.position..];
        match rest.get(..keyword.len()) {
            Some(prefix) if prefix.eq_ignore_ascii_case(keyword) => rest[keyword.len()..]
                .chars()
                .next()
                .map_or(true, |character| {
                    // A quoted identifier may follow the keyword with no space.
                    character.is_ascii_whitespace()
                        || character == '>'
                        || character == '"'
                        || character == '\''
                }),
            _ => false,
        }
    }

    fn quoted_doctype_id(&mut self) -> Option<String> {
        self.skip_whitespace();
        let quote = self.input[self.position..].chars().next()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        self.position += quote.len_utf8();
        let rest = &self.input[self.position..];
        let end = rest.find(quote)?;
        let value = rest[..end].to_owned();
        self.position += end + quote.len_utf8();
        Some(value)
    }

    fn raw_text(&mut self) -> Token<'_> {
        let Some(raw) = self.raw.as_ref() else {
            return Token::Eof;
        };
        let name = raw.name.clone();
        let decode = raw.decode_references;
        let to_end = raw.to_end;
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
        if name == "textarea" && content.starts_with("\r\n") {
            start = 2;
        } else if name == "textarea" && content.starts_with('\n') {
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

    fn skip_whitespace(&mut self) {
        skip_whitespace(&self.input, &mut self.position);
    }

    fn take_until(&mut self, stop: &[char]) -> String {
        let rest = &self.input[self.position..];
        let end = scan_until(rest, stop);
        let text = rest[..end].to_owned();
        self.position += end;
        text
    }

    /// Takes the text up to one of `stop`, in ASCII lowercase.
    fn take_lowercased(&mut self, stop: &[char]) -> String {
        let mut text = self.take_until(stop);
        text.make_ascii_lowercase();
        text
    }
}

/// Returns the length of the text at the start of `slice` that holds none of
/// `stop`.
fn scan_until(slice: &str, stop: &[char]) -> usize {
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
fn skip_whitespace(input: &str, position: &mut usize) {
    let bytes = input.as_bytes();
    let mut at = *position;
    while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    *position = at;
}

/// Returns `text` in ASCII lowercase, borrowed when it already is.
fn lowercased(text: &str) -> Cow<'_, str> {
    if text.is_ascii() && !text.bytes().any(|byte| byte.is_ascii_uppercase()) {
        return Cow::Borrowed(text);
    }
    let mut text = text.to_owned();
    text.make_ascii_lowercase();
    Cow::Owned(text)
}

/// Turns a stop set into a mask of its ASCII bytes, or `None` when one of them
/// is not ASCII.
fn ascii_stop_mask(stop: &[char]) -> Option<u128> {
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
fn comment_end(rest: &str) -> Option<(usize, usize)> {
    let plain = rest.find("-->").map(|index| (index, 3));
    let bang = rest.find("--!>").map(|index| (index, 4));
    match (plain, bang) {
        (Some(left), Some(right)) => Some(if left.0 <= right.0 { left } else { right }),
        (found, None) | (None, found) => found,
    }
}

#[cfg(test)]
mod tests;
