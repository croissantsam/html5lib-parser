//! Streaming HTML tokenizer over decoded UTF-8 text.
//!
//! The tokenizer holds a cursor into the input and returns one token per call.
//! Tag and attribute scanning lives in [`tag`]; raw text and RCDATA elements
//! are tracked so their contents are not parsed as markup.

mod tag;

use std::borrow::Cow;

use crate::character_references::decode_character_references;
use crate::raw_text::{RawText, RawTextEnd, find_raw_end};
use crate::token::Token;
use crate::token_stream::TokenizerState;

/// Streaming HTML tokenizer over decoded UTF-8 text.
pub(crate) struct Tokenizer<'a> {
    input: Cow<'a, str>,
    position: usize,
    raw: Option<RawText>,
    scripting: bool,
    /// The tokenizer started in the CDATA section state.
    cdata_state: bool,
}

impl<'a> Tokenizer<'a> {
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
            cdata_state: false,
        }
    }

    /// Starts in a state, for a caller that reads the token stream alone.
    ///
    /// A raw text state holds the input as text until the appropriate end tag.
    /// With no last start tag there is no such end tag, so the whole input is
    /// text. A `textarea` newline is not dropped: that rule belongs to the
    /// tree builder, which sees the start tag.
    pub(crate) fn with_state(
        input: &'a str,
        state: TokenizerState,
        last_start_tag: Option<&str>,
    ) -> Self {
        let mut tokenizer = Self::with_scripting(input, false);
        let name = last_start_tag.map(str::to_owned).unwrap_or_default();
        match state {
            TokenizerState::Data => {}
            TokenizerState::PlainText => {
                tokenizer.raw = Some(RawText {
                    name,
                    decode_references: false,
                    to_end: true,
                    drop_newline: false,
                });
            }
            TokenizerState::Rcdata | TokenizerState::RawText | TokenizerState::ScriptData => {
                tokenizer.raw = Some(RawText {
                    name,
                    decode_references: state == TokenizerState::Rcdata,
                    to_end: last_start_tag.is_none(),
                    drop_newline: false,
                });
            }
            TokenizerState::CdataSection => tokenizer.cdata_state = true,
        }
        tokenizer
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

    /// Scans a doctype declaration and its force-quirks flag.
    ///
    /// The flag follows the error cases of the specification: a missing name,
    /// the end of the input inside the declaration, garbage after the name, a
    /// missing or unterminated identifier. A character after the system
    /// identifier is an error but leaves the flag clear.
    fn doctype(&mut self) -> Token<'static> {
        self.position += 9;
        let mut force_quirks = false;
        self.skip_whitespace();
        let name_start = self.position;
        let name_end = name_start
            + scan_until(
                &self.input[name_start..],
                &[' ', '\t', '\n', '\r', '\x0c', '>'],
            );
        let name = self.input[name_start..name_end].to_ascii_lowercase();
        self.position = name_end;
        if name.is_empty() {
            // A doctype with no name is malformed.
            force_quirks = true;
        }

        let mut public_id = None;
        let mut system_id = None;
        // The identifiers are read once, in order: the keyword, its public
        // identifier and an optional system identifier.
        'ids: {
            self.skip_whitespace();
            let rest = &self.input[self.position..];
            if rest.is_empty() {
                force_quirks = true;
                break 'ids;
            }
            if rest.starts_with('>') {
                self.position += 1;
                break 'ids;
            }
            let keyword = if starts_with_ignore_case(rest, "public") {
                Some(true)
            } else if starts_with_ignore_case(rest, "system") {
                Some(false)
            } else {
                None
            };
            let Some(is_public) = keyword else {
                // Garbage after the name.
                force_quirks = true;
                self.skip_to_gt();
                break 'ids;
            };
            self.position += 6;
            // The keyword may touch its quote: that is an error without the
            // force-quirks flag.
            self.skip_whitespace();
            let Some(identifier) = self.quoted_doctype_id(&mut force_quirks) else {
                force_quirks = true;
                self.skip_to_gt();
                break 'ids;
            };
            if is_public {
                public_id = Some(identifier);
                // A system identifier may follow the public one.
                self.skip_whitespace();
                let rest = &self.input[self.position..];
                if rest.starts_with('>') {
                    self.position += 1;
                    break 'ids;
                }
                if rest.is_empty() {
                    force_quirks = true;
                    break 'ids;
                }
                if !rest.starts_with('"') && !rest.starts_with('\'') {
                    // A missing quote before the system identifier.
                    force_quirks = true;
                    self.skip_to_gt();
                    break 'ids;
                }
                let Some(identifier) = self.quoted_doctype_id(&mut force_quirks) else {
                    force_quirks = true;
                    self.skip_to_gt();
                    break 'ids;
                };
                system_id = Some(identifier);
            } else {
                system_id = Some(identifier);
            }
            // Only whitespace may follow the system identifier.
            self.skip_whitespace();
            let rest = &self.input[self.position..];
            if rest.starts_with('>') {
                self.position += 1;
                break 'ids;
            }
            if rest.is_empty() {
                force_quirks = true;
                break 'ids;
            }
            // A character after the identifier is an error, but it does not
            // set the force-quirks flag.
            self.skip_to_gt();
            break 'ids;
        }

        Token::Doctype {
            name,
            public_id,
            system_id,
            force_quirks,
        }
    }

    /// Scans a quoted doctype identifier.
    ///
    /// Returns `None` when no quote starts one. An identifier cut off by `>`
    /// or the end of the input sets the force-quirks flag and is still
    /// returned, with the cursor at the `>` or at the end.
    fn quoted_doctype_id(&mut self, force_quirks: &mut bool) -> Option<String> {
        let quote = self.input[self.position..].chars().next()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        self.position += quote.len_utf8();
        let rest = &self.input[self.position..];
        let mut end = rest.len();
        let mut closed = false;
        for (index, character) in rest.char_indices() {
            if character == quote {
                end = index;
                closed = true;
                break;
            }
            if character == '>' {
                end = index;
                break;
            }
        }
        let value = rest[..end].replace('\0', "\u{fffd}");
        self.position += if closed {
            end + quote.len_utf8()
        } else {
            *force_quirks = true;
            end
        };
        Some(value)
    }

    /// Moves the cursor past the next `>`, or to the end of the input.
    fn skip_to_gt(&mut self) {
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

    fn skip_whitespace(&mut self) {
        skip_whitespace(&self.input, &mut self.position);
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

/// Reports whether `text` starts with `prefix`, ignoring ASCII case.
fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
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
