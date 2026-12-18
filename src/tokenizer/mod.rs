//! Streaming HTML tokenizer over decoded UTF-8 text.
//!
//! The tokenizer holds a cursor into the input and returns one token per call.
//! Tag and attribute scanning lives in [`tag`]; raw text and RCDATA elements
//! are tracked so their contents are not parsed as markup.
mod doctype;
mod helpers;
mod states;
mod stream;
mod tag;

use std::borrow::Cow;

use crate::raw_text::RawText;
use crate::token::Token;
pub(crate) use helpers::tag_end;
use helpers::{lowercased, scan_until, skip_whitespace};

use crate::token_stream::TokenizerState;

/// Result of one tokenizer step for a streaming parser.
pub(crate) enum StreamToken {
    Token(Token<'static>),
    NeedMore,
}

/// Streaming HTML tokenizer over decoded UTF-8 text.
pub(crate) struct Tokenizer<'a> {
    input: Cow<'a, str>,
    position: usize,
    raw: Option<RawText>,
    scripting: bool,
    /// The tokenizer started in the CDATA section state.
    cdata_state: bool,
    /// A carriage return at the end of the last appended chunk waits for the
    /// next chunk to see whether a line feed follows it.
    pending_cr: bool,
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
            pending_cr: false,
        }
    }

    /// Creates an empty tokenizer that accepts input chunks.
    pub(crate) fn new_streaming(scripting: bool) -> Self {
        Self {
            input: Cow::Owned(String::new()),
            position: 0,
            raw: None,
            scripting,
            cdata_state: false,
            pending_cr: false,
        }
    }

    /// Appends a chunk to the input stream, with input preprocessing.
    pub(crate) fn append_streaming(&mut self, chunk: &str) {
        let mut rest = chunk;
        if self.pending_cr {
            self.pending_cr = false;
            if let Some(after) = rest.strip_prefix('\n') {
                rest = after;
            }
            self.input.to_mut().push('\n');
        }
        let mut index = 0;
        while index < rest.len() {
            let rest_part = &rest[index..];
            let Some((offset, character)) = rest_part.char_indices().next() else {
                break;
            };
            if character != '\r' {
                self.input.to_mut().push(character);
                index += offset + character.len_utf8();
                continue;
            }
            index += 1;
            if index < rest.len() && rest.as_bytes()[index] == b'\n' {
                index += 1;
            }
            if index >= rest.len() && chunk.ends_with('\r') {
                self.pending_cr = true;
            } else {
                self.input.to_mut().push('\n');
            }
        }
    }

    /// Flushes a trailing carriage return at end of input.
    pub(crate) fn finish_streaming(&mut self) {
        if self.pending_cr {
            self.pending_cr = false;
            self.input.to_mut().push('\n');
        }
    }

    /// Starts the tokenizer in a raw text state for a fragment context.
    pub(crate) fn set_raw_state(&mut self, name: &str, decode_references: bool, to_end: bool) {
        self.raw = Some(RawText {
            name: name.to_owned(),
            decode_references,
            to_end,
            drop_newline: false,
        });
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
}
