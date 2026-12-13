//! Insertion modes that run before the body.
//!
//! The handlers keep the implied `html`, `head` and `body` elements correct and
//! move to the next mode when the token does not belong to the current one.

use std::borrow::Cow;

use super::rules::{doctype_is_quirks, is_head_content, is_whitespace, split_leading_whitespace};
use super::{Mode, TreeBuilder, TreeSink};
use crate::token::{Attributes, Token};

impl<S: TreeSink> TreeBuilder<'_, S> {
    pub(super) fn process_before_head(&mut self, token: Token) {
        // The initial mode sets quirks mode when no doctype comes first. A
        // comment, a processing instruction or whitespace does not count as
        // content and keeps the document in the mode.
        let sets_quirks = !matches!(
            &token,
            Token::Doctype { .. } | Token::Comment(_) | Token::ProcessingInstruction { .. }
        ) && !matches!(&token, Token::Text(text) if is_whitespace(text));
        if sets_quirks && self.html.is_none() && !self.document_has_doctype() {
            self.quirks = true;
        }
        match token {
            Token::Doctype {
                name,
                public_id,
                system_id,
                force_quirks,
            } => {
                if self.html.is_none() {
                    self.quirks = force_quirks
                        || doctype_is_quirks(public_id.as_deref(), system_id.as_deref());
                    let doctype =
                        self.sink
                            .create_doctype(&name, public_id.as_deref(), system_id.as_deref());
                    self.attach(self.sink.root(), doctype);
                }
            }
            Token::Comment(text) => {
                let comment = self.sink.create_comment(&text);
                let parent = if self.html.is_some() {
                    self.current()
                } else {
                    self.sink.root()
                };
                self.attach(parent, comment);
            }
            Token::ProcessingInstruction { target, data } => {
                let instruction = self.sink.create_processing_instruction(&target, &data);
                let parent = if self.html.is_some() {
                    self.current()
                } else {
                    self.sink.root()
                };
                self.attach(parent, instruction);
            }
            Token::Text(text) => {
                // Whitespace before the html element is dropped, so only the
                // rest of the run reaches the body.
                let (_, rest) = split_leading_whitespace(&text);
                if rest.is_empty() {
                    return;
                }
                self.enter_body();
                self.process(Token::Text(Cow::Owned(rest.to_owned())));
            }
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => match name.as_ref() {
                "html" => {
                    let html = self.ensure_html();
                    self.merge_attributes(html, attributes);
                }
                "head" => {
                    let html = self.ensure_html();
                    let head = self.ensure_head();
                    self.apply_attributes(head, attributes);
                    self.open = vec![html, head];
                    self.mode = Mode::InHead;
                }
                // A template counts as head content here, but it is not in the
                // `is_head_content` list because the body mode handles it itself.
                "template" => {
                    self.open_head();
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing: false,
                    });
                }
                name if is_head_content(name) => {
                    self.open_head();
                    self.process(Token::StartTag {
                        name: Cow::Owned(name.to_owned()),
                        attributes,
                        self_closing: false,
                    });
                }
                "body" => {
                    let html = self.ensure_html();
                    self.ensure_head();
                    let body = self.ensure_body();
                    self.apply_attributes(body, attributes);
                    self.open = vec![html, body];
                    self.mode = Mode::InBody;
                    // An explicit body rules out a frameset document.
                    self.frameset_ok = false;
                }
                _ => {
                    self.enter_body();
                    // A self-closing `svg` or `math` element ends at once, so
                    // the flag must survive the mode change.
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    });
                }
            },
            Token::EndTag { name } => match name.as_ref() {
                "head" => {
                    self.ensure_html();
                    self.ensure_head();
                    self.leave_head();
                }
                "body" | "html" | "br" => {
                    self.enter_body();
                    self.process(Token::EndTag { name });
                }
                _ => {}
            },
            // At end of input the implied `head` and `body` are created, as
            // the specification's end-of-input rules do.
            Token::Eof => self.enter_body(),
        }
    }

    pub(super) fn process_in_head(&mut self, token: Token) {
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
    pub(super) fn process_in_head_noscript(&mut self, token: Token) {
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

    pub(super) fn process_after_head(&mut self, token: Token) {
        match token {
            // Whitespace after the head belongs to `html`, before the body.
            Token::Text(text) => {
                let (leading, rest) = split_leading_whitespace(&text);
                if !leading.is_empty() {
                    self.append_text(leading);
                }
                if rest.is_empty() {
                    return;
                }
                self.enter_body();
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
                "body" => {
                    let html = self.ensure_html();
                    let body = self.ensure_body();
                    self.merge_attributes(body, attributes);
                    self.open = vec![html, body];
                    self.mode = Mode::InBody;
                    // An explicit body rules out a frameset document.
                    self.frameset_ok = false;
                }
                "head" => {}
                // Head content that follows `</head>` goes back into the head.
                "template" => {
                    self.restart_head_content(Cow::Borrowed("template"), attributes, self_closing)
                }
                name if is_after_head_content(name) => {
                    self.restart_head_content(Cow::Owned(name.to_owned()), attributes, self_closing)
                }
                _ => {
                    self.enter_body();
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    });
                }
            },
            Token::EndTag { name } => match name.as_ref() {
                "body" | "html" | "br" => {
                    self.enter_body();
                    self.process(Token::EndTag { name });
                }
                _ => {}
            },
            Token::Eof => self.enter_body(),
        }
    }

    /// Parses head content that follows `</head>` inside the head element.
    ///
    /// The head is pushed onto the open element stack for the token, then
    /// removed again. A raw text element stays open, so the mode stays in the
    /// head until its end tag closes it.
    fn restart_head_content(
        &mut self,
        name: Cow<'static, str>,
        attributes: Attributes<'_>,
        self_closing: bool,
    ) {
        let html = self.ensure_html();
        let head = self.ensure_head();
        self.open = vec![html, head];
        self.mode = Mode::InHead;
        self.process(Token::StartTag {
            name,
            attributes,
            self_closing,
        });
        // The head only lent its place in the stack; a raw text element above
        // it stays open.
        self.open.retain(|&node| Some(node) != self.head);
        if self.mode == Mode::InHead && self.current() == html {
            self.mode = Mode::AfterHead;
        }
    }
}

/// Returns `true` for start tags that return to the head after `</head>`.
///
/// A `noscript` is not in this list: after the head it belongs to the body.
fn is_after_head_content(name: &str) -> bool {
    matches!(
        name,
        "base"
            | "basefont"
            | "bgsound"
            | "link"
            | "meta"
            | "noframes"
            | "script"
            | "style"
            | "title"
    )
}
