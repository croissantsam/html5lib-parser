//! End tag handling of the body mode.

use super::super::rules::{is_formatting, is_heading};
use super::super::{Mode, TreeBuilder, TreeSink};

impl<S: TreeSink> TreeBuilder<'_, S> {
    pub(super) fn end_in_body(&mut self, name: &str) {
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
    pub(super) fn end_form(&mut self) {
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
    pub(super) fn end_list_item(&mut self, name: &str) {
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
    pub(super) fn end_heading(&mut self) {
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
    pub(super) fn nearest_heading(&self) -> Option<usize> {
        self.open
            .iter()
            .rposition(|&node| self.element_name(node).is_some_and(is_heading))
    }

    /// Closes a block element whose end tag follows the common rules.
    pub(super) fn end_block(&mut self, name: &str) {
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
    pub(super) fn end_any_other(&mut self, name: &str) {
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
    pub(super) fn in_list_item_scope(&self, name: &str) -> bool {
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
