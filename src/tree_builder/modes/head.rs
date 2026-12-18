//! The head insertion modes and the noscript mode inside the head.

use std::borrow::Cow;

use super::super::rules::split_leading_whitespace;
use super::super::{Mode, TreeBuilder, TreeSink};
use crate::token::Token;

impl<S: TreeSink> TreeBuilder<'_, S> {
    pub(crate) fn process_in_head(&mut self, token: Token) {
        match token {
            Token::Text(text) => {
                // A raw text element above the head keeps its text; text that
                // reaches the head itself belongs to the body instead, and the
                // whitespace before it stays in the head.
                if self.head != Some(self.current()) {
                    self.append_text(&text);
                    return;
                }
                let (leading, rest) = split_leading_whitespace(&text);
                if rest.is_empty() {
                    self.append_text(&text);
                    return;
                }
                if !leading.is_empty() {
                    self.append_text(leading);
                }
                self.leave_head();
                self.process(Token::Text(Cow::Owned(rest.to_owned())));
            }
            Token::Comment(text) => {
                let comment = self.sink.create_comment(&text);
                self.attach(self.current(), comment);
            }
            Token::ProcessingInstruction { target, data } => {
                let instruction = self.sink.create_processing_instruction(&target, &data);
                self.attach(self.current(), instruction);
            }
            Token::Doctype { .. } => {}
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => match name.as_ref() {
                "html" => {
                    let html = self.ensure_html();
                    self.merge_attributes(html, attributes);
                }
                "base" | "basefont" | "bgsound" | "link" | "meta" => {
                    let element = self.create_element(&name, attributes);
                    // The body rules reach these tags inside a table, where a
                    // head element belongs before the table.
                    self.attach_open(element);
                }
                // `noframes` belongs in the head and holds raw text like the
                // other raw text elements there.
                "title" | "style" | "noframes" => {
                    self.append_element(&name, attributes);
                }
                // A `script` element keeps its text, and a hook may run it when
                // its end tag arrives.
                "script" => {
                    let element = self.append_element(&name, attributes);
                    self.start_script(element);
                }
                "noscript" => {
                    self.append_element(&name, attributes);
                    // With scripting on the element holds raw text, so the
                    // tokenizer closes it and no separate mode is needed.
                    if !self.scripting {
                        self.mode = Mode::InHeadNoscript;
                    }
                }
                "template" => self.start_template(attributes),
                "head" => {}
                _ => {
                    self.leave_head();
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    });
                }
            },
            Token::EndTag { name } => match name.as_ref() {
                "head" => self.leave_head(),
                "template" => self.end_template(),
                "title" | "style" | "script" | "noframes" => {
                    self.close_element(&name);
                    // A head element restarted after `</head>` is not on the
                    // stack, so the head is complete again here.
                    if self.mode == Mode::InHead
                        && self.head.is_some_and(|head| !self.open.contains(&head))
                    {
                        self.mode = Mode::AfterHead;
                    }
                }
                "noscript" => {
                    self.close_element(&name);
                }
                "body" | "html" | "br" => {
                    self.leave_head();
                    self.process(Token::EndTag { name });
                }
                _ => {}
            },
            Token::Eof => self.enter_body(),
        }
    }

    /// Inside a `noscript` element in the head, with scripting off.
    ///
    /// A `noscript` start tag is dropped, and content that does not belong in the
    /// head leaves the element again.
    pub(crate) fn process_in_head_noscript(&mut self, token: Token) {
        let at_noscript = self
            .element_name(self.current())
            .is_some_and(|name| name == "noscript");
        match token {
            Token::Text(text) => {
                if !at_noscript {
                    self.append_text(&text);
                    return;
                }
                let (leading, rest) = split_leading_whitespace(&text);
                if rest.is_empty() {
                    self.append_text(&text);
                    return;
                }
                if !leading.is_empty() {
                    self.append_text(leading);
                }
                self.leave_noscript();
                self.process(Token::Text(Cow::Owned(rest.to_owned())));
            }
            Token::Comment(text) => {
                let comment = self.sink.create_comment(&text);
                self.attach(self.current(), comment);
            }
            Token::ProcessingInstruction { target, data } => {
                let instruction = self.sink.create_processing_instruction(&target, &data);
                self.attach(self.current(), instruction);
            }
            Token::Doctype { .. } => {}
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => match name.as_ref() {
                "html" => {
                    let html = self.ensure_html();
                    self.merge_attributes(html, attributes);
                }
                "base" | "basefont" | "bgsound" | "link" | "meta" => {
                    let element = self.create_element(&name, attributes);
                    self.attach(self.current(), element);
                }
                "noframes" | "style" => {
                    self.append_element(&name, attributes);
                }
                "head" | "noscript" => {}
                _ => {
                    self.leave_noscript();
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    });
                }
            },
            Token::EndTag { name } => match name.as_ref() {
                "noscript" => self.leave_noscript(),
                "br" => {
                    self.leave_noscript();
                    self.process(Token::EndTag { name });
                }
                _ => {}
            },
            Token::Eof => {}
        }
    }

    /// Pops the `noscript` element and returns to the head.
    fn leave_noscript(&mut self) {
        self.close_element("noscript");
        self.mode = Mode::InHead;
    }
}
