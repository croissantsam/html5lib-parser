//! The frameset insertion modes and the body replacement they need.
//!
//! A frameset document has no body: the frameset replaces the body as the second
//! child of `html`. A document keeps its body, and ignores the frameset, as soon
//! as anything that rules out frames has been seen.
//!
//! After the frameset closes, the after frameset mode keeps comments and
//! `noframes` content. `</html>` then moves to the after after frameset mode,
//! where comments belong to the document.

use super::{Mode, TreeBuilder, TreeSink};
use crate::token::Token;

use crate::token::Attributes;

impl<S: TreeSink> TreeBuilder<'_, S> {
    /// Replaces the body with a frameset, when frames are still allowed.
    ///
    /// A frameset document has no body: the frameset becomes the second child of
    /// `html` and the open element stack holds only `html` and the frameset.
    pub(super) fn replace_body_with_frameset(&mut self, attributes: Attributes<'_>) {
        if !self.frameset_ok {
            return;
        }
        // A fragment of a body has no body element to replace, so the frameset
        // is dropped, as an `innerHTML` setter does.
        let Some(body) = self.body.take() else {
            return;
        };
        let html = self.ensure_html();
        // The body is always a child of `html` here, so removal cannot fail.
        let _ = self.sink.remove_child(html, body);
        let frameset = self.create_element("frameset", attributes);
        self.attach(html, frameset);
        self.open = vec![html, frameset];
        self.frameset = Some(frameset);
        self.mode = Mode::InFrameset;
    }

    /// Inserts text in a frameset mode.
    ///
    /// The raw text of an open `noframes` element is kept as it is. Other text
    /// keeps its whitespace and drops the rest, as the frameset rules say.
    fn append_frameset_text(&mut self, text: &str) {
        if self.element_name(self.current()) == Some("noframes") {
            self.append_text(text);
            return;
        }
        let kept: String = text
            .chars()
            .filter(|character| character.is_ascii_whitespace())
            .collect();
        if !kept.is_empty() {
            self.append_text(&kept);
        }
    }

    /// The frameset mode: only frames, nested framesets and `noframes` are kept.
    pub(super) fn process_in_frameset(&mut self, token: Token) {
        match token {
            Token::Text(text) => self.append_frameset_text(&text),
            Token::Comment(text) => {
                let comment = self.sink.create_comment(&text);
                self.attach(self.current(), comment);
            }
            Token::ProcessingInstruction { target, data } => {
                let instruction = self.sink.create_processing_instruction(&target, &data);
                self.attach(self.current(), instruction);
            }
            Token::Doctype { .. } | Token::Eof => {}
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => match name.as_ref() {
                "html" => {
                    let html = self.ensure_html();
                    self.merge_attributes(html, attributes);
                }
                "frameset" => {
                    self.append_element("frameset", attributes);
                }
                "frame" => {
                    let frame = self.create_element("frame", attributes);
                    self.attach(self.current(), frame);
                }
                // `noframes` holds raw text, which the head rules handle.
                "noframes" => self.process_in_head(Token::StartTag {
                    name,
                    attributes,
                    self_closing,
                }),
                _ => {}
            },
            Token::EndTag { name } => match name.as_ref() {
                "frameset" => {
                    if self.open.len() > 1 {
                        self.open.pop();
                    }
                    // An outer frameset that closes leaves the html element on
                    // top of the stack: the frameset document is complete.
                    if self.element_name(self.current()) != Some("frameset") {
                        self.mode = Mode::AfterFrameset;
                    }
                }
                "noframes" => {
                    self.close_element("noframes");
                }
                _ => {}
            },
        }
    }

    /// The after frameset mode: content after the frameset closed.
    pub(super) fn process_after_frameset(&mut self, token: Token) {
        match token {
            Token::Text(text) => self.append_frameset_text(&text),
            Token::Comment(text) => {
                let comment = self.sink.create_comment(&text);
                self.attach(self.current(), comment);
            }
            Token::ProcessingInstruction { target, data } => {
                let instruction = self.sink.create_processing_instruction(&target, &data);
                self.attach(self.current(), instruction);
            }
            Token::Doctype { .. } | Token::Eof => {}
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => match name.as_ref() {
                "html" => {
                    let html = self.ensure_html();
                    self.merge_attributes(html, attributes);
                }
                "noframes" => self.process_in_head(Token::StartTag {
                    name,
                    attributes,
                    self_closing,
                }),
                _ => {}
            },
            Token::EndTag { name } => match name.as_ref() {
                "html" => self.mode = Mode::AfterAfterFrameset,
                "noframes" => {
                    self.close_element("noframes");
                }
                _ => {}
            },
        }
    }

    /// The after after frameset mode: content after `</html>`.
    pub(super) fn process_after_after_frameset(&mut self, token: Token) {
        match token {
            Token::Text(text) => self.append_frameset_text(&text),
            // After `</html>` a comment or instruction belongs to the document.
            Token::Comment(text) => {
                let comment = self.sink.create_comment(&text);
                self.attach(self.sink.root(), comment);
            }
            Token::ProcessingInstruction { target, data } => {
                let instruction = self.sink.create_processing_instruction(&target, &data);
                self.attach(self.sink.root(), instruction);
            }
            Token::Doctype { .. } | Token::Eof => {}
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => match name.as_ref() {
                "html" => {
                    let html = self.ensure_html();
                    self.merge_attributes(html, attributes);
                }
                "noframes" => self.process_in_head(Token::StartTag {
                    name,
                    attributes,
                    self_closing,
                }),
                _ => {}
            },
            Token::EndTag { name } if name == "noframes" => {
                self.close_element("noframes");
            }
            Token::EndTag { .. } => {}
        }
    }
}
