//! The in-body insertion mode.
//!
//! Start tags close the elements that the supported optional end tag rules
//! close, then append the new element. Formatting elements are recorded in the
//! list of active formatting elements so they can be reconstructed, and their
//! end tags run the adoption agency algorithm.

use super::foreign::is_mathml_text_integration_point;
use super::rules::{
    closes_paragraph, is_block_start, is_formatting, is_heading, is_void, is_whitespace,
};
use std::borrow::Cow;

use super::TreeSink;
use super::{Mode, TreeBuilder};
use crate::sink::Namespace;
use crate::token::{Attributes, Token};

/// Returns `text` without the NUL characters that body text drops.
fn without_nul(text: Cow<'_, str>) -> Cow<'_, str> {
    if !text.contains('\0') {
        return text;
    }
    Cow::Owned(text.replace('\0', ""))
}

/// Returns `text` without one newline at its start.
fn strip_leading_newline(text: Cow<'_, str>) -> Cow<'_, str> {
    match text {
        Cow::Borrowed(text) => Cow::Borrowed(text.strip_prefix('\n').unwrap_or(text)),
        Cow::Owned(mut text) => {
            if text.starts_with('\n') {
                text.remove(0);
            }
            Cow::Owned(text)
        }
    }
}

mod end;
mod foreign;
mod start;

impl<S: TreeSink> TreeBuilder<'_, S> {
    pub(super) fn process_in_body(&mut self, token: Token<'_>) {
        match token {
            Token::Text(text) => {
                // A NUL in body text is a parse error, and its token is dropped.
                let text = without_nul(text);
                // A `pre` or `listing` element drops one newline that directly
                // starts its content.
                let text = if self.drops_leading_newline() {
                    strip_leading_newline(text)
                } else {
                    text
                };
                if text.is_empty() {
                    return;
                }
                if !is_whitespace(&text) {
                    self.frameset_ok = false;
                }
                self.reconstruct_formatting();
                if self.stream_paused || self.sink.stream_halted() {
                    return;
                }
                self.append_text(&text);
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
            } => {
                self.start_in_body(&name, attributes, self_closing);
            }
            Token::EndTag { name } => self.end_in_body(&name),
            Token::Eof => {
                if self.has_open_template() {
                    self.mode = Mode::InTemplate;
                    self.process(Token::Eof);
                }
            }
        }
    }

    pub(super) fn start_in_body(
        &mut self,
        name: &str,
        attributes: Attributes<'_>,
        self_closing: bool,
    ) {
        // `image` is a parse error for a void `img`, so its token becomes `img`.
        let name = if name == "image" { "img" } else { name };
        // A select copies its selected option into the first content element,
        // and the parse runs that copy at its end.
        if name == "selectedcontent" {
            self.has_selectedcontent = true;
        }
        // `mglyph` and `malignmark` stay in the MathML namespace even inside a
        // MathML text integration point, where other tags are HTML again.
        if matches!(name, "mglyph" | "malignmark")
            && is_mathml_text_integration_point(
                self.current_namespace(),
                self.current_name().unwrap_or_default(),
            )
        {
            self.push_foreign(Namespace::MathMl, name, attributes, self_closing);
            return;
        }
        match name {
            "svg" => {
                self.push_foreign(Namespace::Svg, "svg", attributes, self_closing);
                return;
            }
            "math" => {
                self.push_foreign(Namespace::MathMl, "math", attributes, self_closing);
                return;
            }
            _ => {}
        }
        match name {
            "html" => {
                // Inside a template the `html` element already exists, so the
                // token carries nothing that belongs to the document.
                if self.has_open_template() {
                    return;
                }
                let html = self.ensure_html();
                self.merge_attributes(html, attributes);
                return;
            }
            "body" => {
                if self.has_open_template() {
                    return;
                }
                if let Some(body) = self.body {
                    // A repeated body start tag rules out a frameset document.
                    self.frameset_ok = false;
                    self.merge_attributes(body, attributes);
                }
                return;
            }
            "head" => return,
            "form" => {
                // A document has one form element. Inside a template the form
                // is content, so a second form is allowed there.
                if self.form.is_some() && !self.has_open_template() {
                    return;
                }
                if self.paragraph_in_button_scope() {
                    self.close_element("p");
                }
                let form = self.append_element("form", attributes);
                if !self.has_open_template() {
                    self.form = Some(form);
                }
                return;
            }
            "template" => {
                self.start_template(attributes);
                return;
            }
            "frameset" => {
                self.replace_body_with_frameset(attributes);
                return;
            }
            "select" => {
                self.start_select(attributes);
                return;
            }
            _ => {}
        }

        // A head start tag in the body runs the head rules, which attach the
        // element to the current node without reconstructing the active
        // formatting elements.
        if matches!(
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
        ) {
            self.process_in_head(Token::StartTag {
                name: Cow::Owned(name.to_owned()),
                attributes,
                self_closing,
            });
            return;
        }

        // These start tags belong to a table, and the body ignores them.
        if matches!(
            name,
            "caption"
                | "col"
                | "colgroup"
                | "frame"
                | "head"
                | "tbody"
                | "td"
                | "tfoot"
                | "th"
                | "thead"
                | "tr"
        ) {
            return;
        }

        // A second `button` closes the first one before it is inserted.
        if name == "button" && self.named_in_scope("button") {
            self.close_implied_end_tags(None);
            let _ = self.close_element("button");
        }
        // Only the start tags in the specification's list rule out a frameset.
        // A hidden input does not count as content.
        let hidden_input = name == "input"
            && attributes
                .iter()
                .any(|(key, value)| key == "type" && value.eq_ignore_ascii_case("hidden"));
        let breaks_frameset = matches!(
            name,
            "pre"
                | "listing"
                | "li"
                | "dd"
                | "dt"
                | "button"
                | "applet"
                | "marquee"
                | "object"
                | "table"
                | "area"
                | "br"
                | "embed"
                | "img"
                | "keygen"
                | "wbr"
                | "input"
                | "hr"
                | "textarea"
                | "xmp"
                | "iframe"
                | "select"
        );
        if breaks_frameset && !hidden_input {
            self.frameset_ok = false;
        }

        // These elements push a marker, so formatting is not reconstructed
        // across them.
        if matches!(name, "applet" | "marquee" | "object") {
            self.reconstruct_formatting();
            if self.stream_paused {
                return;
            }
            self.append_element(name, attributes);
            self.push_marker();
            return;
        }

        if is_formatting(name) {
            self.start_formatting(name, attributes);
            return;
        }

        // In quirks mode a table does not close an open paragraph.
        let closes = closes_paragraph(name) && !(self.quirks && name == "table");
        if closes && self.paragraph_in_button_scope() {
            self.close_element("p");
        }
        // `xmp` closes an open paragraph, as the block elements do, but it is
        // not a block for formatting reconstruction.
        if name == "xmp" && self.paragraph_in_button_scope() {
            self.close_element("p");
        }
        if matches!(name, "rb" | "rt" | "rtc" | "rp") && self.named_in_scope("ruby") {
            // Ruby text closes the previous ruby text, except that `rt` and `rp`
            // stay inside an open `rtc`.
            let except = matches!(name, "rt" | "rp").then_some("rtc");
            self.close_implied_end_tags(except);
        }
        if name == "li" {
            self.close_list_item(&["li"]);
        }
        if name == "dt" || name == "dd" {
            self.close_list_item(&["dt", "dd"]);
        }
        // A list item closes the paragraph that holds it, whether the item is
        // still open or a block already broke the walk.
        if matches!(name, "li" | "dt" | "dd") && self.paragraph_in_button_scope() {
            self.close_element("p");
        }
        // A heading start tag closes the heading that is open right now, so a
        // heading inside a cell stays in the cell.
        if is_heading(name) && self.element_name(self.current()).is_some_and(is_heading) {
            self.pop_open();
        }
        // A new `option` or `optgroup` closes the open option only when it is
        // the current node.
        if matches!(name, "option" | "optgroup")
            && self.element_name(self.current()) == Some("option")
        {
            self.pop_open();
        }
        if !is_block_start(name) {
            self.reconstruct_formatting();
            if self.stream_paused {
                return;
            }
        }

        self.append_element(name, attributes);
        if name == "table" {
            self.mode = Mode::InTable;
        }
        if is_void(name) {
            self.pop_open();
        }
    }
}
