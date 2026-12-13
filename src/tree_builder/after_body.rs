//! The after body and after after body insertion modes.
//!
//! `</body>` moves to the after body mode: a comment there belongs to the
//! `html` element, and other content returns to the body rules. `</html>` then
//! moves to the after after body mode, where a comment belongs to the document.

use super::rules::is_whitespace;
use super::TreeSink;
use super::{Mode, TreeBuilder};
use crate::token::Token;

impl<S: TreeSink> TreeBuilder<'_, S> {
    /// Runs a token through the body rules and keeps the current mode.
    ///
    /// The body rules may pick a new mode from the token; the caller's mode is
    /// restored only when they did not.
    fn in_body_rules(&mut self, token: Token) {
        let mode = self.mode;
        self.mode = Mode::InBody;
        self.process(token);
        if self.mode == Mode::InBody {
            self.mode = mode;
        }
    }

    /// Returns the first open element, where after-body content goes.
    ///
    /// The `html` element is at the bottom of the stack. A fragment with an
    /// `html` context has the context clone there instead.
    fn body_frame_parent(&self) -> S::Node {
        self.open
            .first()
            .copied()
            .unwrap_or_else(|| self.sink.root())
    }

    /// The after body mode: content after `</body>`.
    pub(super) fn process_after_body(&mut self, token: Token) {
        match token {
            // Whitespace stays in the body, and the mode stays after body.
            Token::Text(text) => self.in_body_rules(Token::Text(text)),
            // A comment or instruction after the body belongs to `html`.
            Token::Comment(text) => {
                let comment = self.sink.create_comment(&text);
                let html = self.body_frame_parent();
                self.attach(html, comment);
            }
            Token::ProcessingInstruction { target, data } => {
                let instruction = self.sink.create_processing_instruction(&target, &data);
                let html = self.body_frame_parent();
                self.attach(html, instruction);
            }
            Token::Doctype { .. } | Token::Eof => {}
            Token::StartTag { ref name, .. } if name == "html" => self.in_body_rules(token),
            Token::StartTag { .. } => {
                self.mode = Mode::InBody;
                self.process(token);
            }
            Token::EndTag { ref name } if name == "html" => self.mode = Mode::AfterAfterBody,
            Token::EndTag { .. } => {
                self.mode = Mode::InBody;
                self.process(token);
            }
        }
    }

    /// The after after body mode: content after `</html>`.
    pub(super) fn process_after_after_body(&mut self, token: Token) {
        match token {
            // A comment or instruction after `</html>` belongs to the document.
            Token::Comment(text) => {
                let comment = self.sink.create_comment(&text);
                self.attach(self.sink.root(), comment);
            }
            Token::ProcessingInstruction { target, data } => {
                let instruction = self.sink.create_processing_instruction(&target, &data);
                self.attach(self.sink.root(), instruction);
            }
            Token::Doctype { .. } | Token::Eof => {}
            Token::Text(text) if is_whitespace(&text) => self.in_body_rules(Token::Text(text)),
            Token::StartTag { ref name, .. } if name == "html" => self.in_body_rules(token),
            Token::Text(_) | Token::StartTag { .. } | Token::EndTag { .. } => {
                self.mode = Mode::InBody;
                self.process(token);
            }
        }
    }
}
