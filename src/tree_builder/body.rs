//! The in-body insertion mode.
//!
//! Start tags close the elements that the supported optional end tag rules
//! close, then append the new element. Formatting elements are recorded in the
//! list of active formatting elements so they can be reconstructed, and their
//! end tags run the adoption agency algorithm.

use super::foreign::{
    adjusted_attribute, foreign_attribute, is_breakout, is_mathml_text_integration_point,
    is_svg_switch, svg_name,
};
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

    /// Handles a token whose adjusted current node is a foreign element.
    ///
    /// Returns `None` when the token belongs to the foreign content or is
    /// dropped, and the token again when it leaves the foreign content: a
    /// breakout start tag, `</p>` or `</br>`.
    pub(super) fn foreign_token<'t>(&mut self, token: Token<'t>) -> Option<Token<'t>> {
        // A document holds one doctype, so a later doctype token is dropped.
        // The initial mode creates the implied `html` lazily, so it cannot use
        // that element to tell the first doctype from a later one.
        if matches!(token, Token::Doctype { .. }) && self.document_has_doctype() {
            return None;
        }
        // A CDATA section is text when the adjusted current node is not an HTML
        // element, even at an HTML integration point, because the tokenizer's
        // decision uses the same rule. Everywhere else it is a bogus comment,
        // as the tokenizer would make for `<!` that is not a comment.
        let token = match token {
            Token::Comment(text) => match text.strip_prefix('\0') {
                Some(data) => {
                    if self.current_namespace() == Namespace::Html {
                        Token::Comment(format!("[CDATA[{data}]]"))
                    } else {
                        Token::Text(Cow::Owned(data.to_owned()))
                    }
                }
                None => Token::Comment(text),
            },
            other => other,
        };
        if !self.takes_foreign_token(&token) {
            return Some(token);
        }
        match token {
            Token::Text(text) => {
                // In foreign content a NUL becomes U+FFFD, and only a
                // character that is neither NUL nor whitespace makes the
                // document unsuitable for a frameset.
                if text
                    .chars()
                    .any(|character| character != '\0' && !character.is_ascii_whitespace())
                {
                    self.frameset_ok = false;
                }
                let text = if text.contains('\0') {
                    Cow::Owned(text.replace('\0', "\u{fffd}"))
                } else {
                    text
                };
                if !text.is_empty() {
                    self.append_text(&text);
                }
                None
            }
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => {
                if is_breakout(&name, &attributes) {
                    if self.in_foreign_template() {
                        return None;
                    }
                    self.pop_foreign();
                    Some(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    })
                } else if is_svg_switch(
                    self.current_namespace(),
                    self.current_name().unwrap_or_default(),
                    &name,
                ) {
                    self.push_foreign(Namespace::Svg, "svg", attributes, self_closing);
                    None
                } else {
                    let namespace = self.current_namespace();
                    self.push_foreign(namespace, &name, attributes, self_closing);
                    None
                }
            }
            Token::EndTag { name } if matches!(name.as_ref(), "p" | "br") => {
                if self.in_foreign_template() {
                    return None;
                }
                self.pop_foreign();
                Some(Token::EndTag { name })
            }
            // A template end tag closes the HTML template, together with the
            // foreign elements above it, so it keeps its body rules.
            Token::EndTag { name } if name == "template" => Some(Token::EndTag { name }),
            Token::EndTag { name } => self.foreign_end_tag(&name),
            other => Some(other),
        }
    }

    /// Handles an end tag in foreign content.
    ///
    /// The walk pops the element that the tag names. When it reaches an HTML
    /// element first, the HTML rules of the current mode take the token, so a
    /// special element above the target ignores it.
    fn foreign_end_tag(&mut self, name: &str) -> Option<Token<'static>> {
        let mut index = self.open.len();
        while index > 1 {
            let node = self.open[index - 1];
            if self.sink.is_contents(node) {
                return None;
            }
            if self
                .sink
                .element_name(node)
                .is_some_and(|element| element.eq_ignore_ascii_case(name))
            {
                self.open.truncate(index - 1);
                return None;
            }
            index -= 1;
            if self.sink.is_contents(self.open[index - 1]) {
                return None;
            }
            // The previous entry takes over the walk, unless it belongs to
            // HTML: then the body rules close it.
            if self.element_name(self.open[index - 1]).is_some() {
                return Some(Token::EndTag {
                    name: Cow::Owned(name.to_owned()),
                });
            }
        }
        None
    }

    /// Returns `true` when the document root already holds a doctype.
    pub(super) fn document_has_doctype(&self) -> bool {
        let root = self.sink.root();
        self.sink
            .children(root)
            .into_iter()
            .any(|child| self.sink.is_doctype(child))
    }

    /// Returns `true` when the current element drops a newline that starts its
    /// content.
    ///
    /// A `pre` or `listing` element ignores one newline directly after its
    /// start tag. While its content has no children, the next character token
    /// is the one that the rule applies to.
    fn drops_leading_newline(&self) -> bool {
        self.current_namespace() == Namespace::Html
            && matches!(self.current_name(), Some("pre" | "listing"))
            && self.sink.children(self.current()).is_empty()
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

    /// Inserts an SVG or MathML element, with its adjusted name and attributes.
    fn push_foreign(
        &mut self,
        namespace: Namespace,
        name: &str,
        attributes: Attributes<'_>,
        self_closing: bool,
    ) {
        let name = if namespace == Namespace::Svg {
            svg_name(name)
        } else {
            name
        };
        let element = self.sink.create_element(namespace, name);
        let mut has_href = false;
        for (key, value) in attributes {
            if key.eq_ignore_ascii_case("href") || key.eq_ignore_ascii_case("xlink:href") {
                has_href = true;
            }
            let key = adjusted_attribute(namespace, key.as_ref());
            let applied = match foreign_attribute(key) {
                Some((prefix, local)) => {
                    self.sink
                        .set_attribute(element, Some(prefix), local, &value)
                }
                None => self.sink.set_attribute(element, None, key, &value),
            };
            assert!(applied, "tokenizer produces valid attribute names");
        }
        // A foreign element inside a table uses the same insertion location
        // as any other fostered node.
        self.attach_open(element);
        if !self_closing {
            self.open.push(element);
        }
        // An SVG `script` element is a script element too: its text runs when
        // the parser reaches its end tag.
        if !self_closing && namespace == Namespace::Svg && name == "script" && !has_href {
            self.start_script(element);
        }
    }

    /// Inserts a formatting element and records it for reconstruction.
    ///
    /// A second `a` closes the first one, and a nested `nobr` closes the outer
    /// one, as the specification requires.
    fn start_formatting(&mut self, name: &str, attributes: Attributes<'_>) {
        if name == "a" {
            if let Some(existing) = self.last_formatting_element("a") {
                self.adoption_agency("a");
                self.active.remove(existing);
                self.remove_from_stack(existing);
            }
            self.reconstruct_formatting();
            if self.stream_paused {
                return;
            }
        } else if name == "nobr" {
            self.reconstruct_formatting();
            if self.stream_paused {
                return;
            }
            // A `nobr` looks for the open element, not the active list, so a
            // marker between them does not hide the outer element.
            if self.named_in_scope("nobr") {
                self.adoption_agency("nobr");
                self.reconstruct_formatting();
                if self.stream_paused {
                    return;
                }
            }
        } else {
            self.reconstruct_formatting();
            if self.stream_paused {
                return;
            }
        }

        let element = self.append_element(name, attributes);
        self.push_formatting(element);
    }

    fn end_in_body(&mut self, name: &str) {
        if is_formatting(name) {
            self.adoption_agency(name);
            return;
        }
        if is_heading(name) {
            self.end_heading();
            return;
        }
        match name {
            "template" => self.end_template(),
            "body" => {
                if self.named_in_scope("body") {
                    self.mode = Mode::AfterBody;
                }
            }
            "html" => {
                if self.named_in_scope("body") {
                    // A fragment has no document structure: `</html>` leaves
                    // the after body mode, where a comment joins the context
                    // clone, not the document.
                    self.mode = if self.fragment.is_some() {
                        Mode::AfterBody
                    } else {
                        Mode::AfterAfterBody
                    };
                }
            }
            "head" => {}
            "br" => self.start_in_body("br", Vec::new(), false),
            "form" => self.end_form(),
            "applet" | "marquee" | "object" => {
                if self.named_in_scope(name) {
                    self.close_implied_end_tags(None);
                    let _ = self.close_element(name);
                    self.clear_to_marker();
                }
            }
            "p" => {
                if self.paragraph_in_button_scope() {
                    let _ = self.close_element("p");
                } else {
                    // An end tag without a paragraph inserts an empty one, then
                    // leaves it closed again.
                    self.append_element("p", Vec::new());
                    self.pop_open();
                }
            }
            "li" | "dd" | "dt" => self.end_list_item(name),
            "address" | "article" | "aside" | "blockquote" | "button" | "center" | "details"
            | "dialog" | "dir" | "div" | "dl" | "fieldset" | "figcaption" | "figure" | "footer"
            | "header" | "hgroup" | "listing" | "main" | "menu" | "nav" | "ol" | "pre"
            | "search" | "section" | "summary" | "ul" => self.end_block(name),
            _ => self.end_any_other(name),
        }
    }

    /// Closes a form element without closing the elements above it.
    ///
    /// The specification removes only the form node from the stack, so content
    /// that follows still belongs to the block around it.
    fn end_form(&mut self) {
        // A form inside a template is content, not the document's form, so its
        // end tag closes it and the elements above it, as any other end tag
        // does.
        if self.has_open_template() {
            let form = self
                .open
                .iter()
                .rev()
                .copied()
                .find(|&node| self.element_name(node) == Some("form"));
            let Some(form) = form else {
                return;
            };
            self.close_implied_end_tags(None);
            if let Some(position) = self.stack_index(form) {
                self.open.truncate(position.max(1));
            }
            return;
        }
        // The form element pointer is cleared even when the end tag is ignored,
        // because the document has no other form element.
        let Some(form) = self.form.take() else {
            return;
        };
        if !self.in_scope(form) {
            return;
        }
        self.close_implied_end_tags(None);
        self.open.retain(|&node| node != form);
    }

    /// Closes a list item or a definition item, when it is in scope.
    ///
    /// A nested `ol` or `ul` ends list item scope, so `</li>` leaves an outer
    /// list item open.
    fn end_list_item(&mut self, name: &str) {
        let in_scope = if name == "li" {
            self.in_list_item_scope(name)
        } else {
            self.named_in_scope(name)
        };
        if !in_scope {
            return;
        }
        self.close_implied_end_tags(Some(name));
        let _ = self.close_element(name);
    }

    /// Closes the nearest open heading, whatever its level.
    ///
    /// An end tag closes an open heading of another level, so `</h1>` closes an
    /// `h3`, and the heading must be in scope. The walk stops at a scope
    /// boundary, and a cell or a table keeps its own heading open.
    fn end_heading(&mut self) {
        let Some(position) = self.nearest_heading() else {
            return;
        };
        if position == 0 || !self.in_scope(self.open[position]) {
            return;
        }
        self.close_implied_end_tags(None);
        if let Some(position) = self.nearest_heading() {
            self.open.truncate(position);
        }
    }

    /// Returns the position of the last open heading element.
    fn nearest_heading(&self) -> Option<usize> {
        self.open
            .iter()
            .rposition(|&node| self.element_name(node).is_some_and(is_heading))
    }

    /// Closes a block element whose end tag follows the common rules.
    fn end_block(&mut self, name: &str) {
        if !self.named_in_scope(name) {
            return;
        }
        self.close_implied_end_tags(None);
        let _ = self.close_element(name);
    }

    /// The fallback end tag rule: close the element unless a special element
    /// sits above it.
    ///
    /// The element is matched by name in any namespace, because a foreign
    /// element inside an HTML integration point is closed like an HTML one.
    fn end_any_other(&mut self, name: &str) {
        for position in (0..self.open.len()).rev() {
            let Some(&node) = self.open.get(position) else {
                break;
            };
            let matches = self.sink.element_name(node) == Some(name);
            if matches {
                self.close_implied_end_tags(Some(name));
                if position > 0 {
                    self.open.truncate(position);
                }
                return;
            }
            if self.is_special_node(node) {
                return;
            }
        }
    }

    /// Returns `true` when an open element named `name` is in list item scope.
    fn in_list_item_scope(&self, name: &str) -> bool {
        for &candidate in self.open.iter().rev() {
            match self.element_name(candidate) {
                Some(element) if element == name => return true,
                Some("ol" | "ul") => return false,
                _ => {}
            }
            if self.scope_boundary(candidate) {
                return false;
            }
        }
        false
    }
}
