//! The table insertion modes and foster parenting.
//!
//! A table is built by its own modes: `table`, then a table body, a row and a
//! cell. Content that does not belong in a table is foster parented: it goes
//! before the table, in the parent of the table, as the specification requires.

use std::borrow::Cow;

use super::rules::{is_whitespace, split_leading_whitespace};
use super::TreeSink;
use super::{Mode, TreeBuilder};
use crate::token::Token;

impl<S: TreeSink> TreeBuilder<'_, S> {
    pub(super) fn process_in_table(&mut self, token: Token) {
        match token {
            Token::Text(text) => {
                if is_whitespace(&text) {
                    self.append_text(&text);
                } else {
                    self.foster_in_body(Token::Text(text));
                }
            }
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
                "caption" => {
                    self.clear_to_table_context();
                    self.push_marker();
                    self.append_element("caption", attributes);
                    self.mode = Mode::InCaption;
                }
                "colgroup" => {
                    self.clear_to_table_context();
                    self.append_element("colgroup", attributes);
                    self.mode = Mode::InColumnGroup;
                }
                "col" => {
                    self.clear_to_table_context();
                    self.append_element("colgroup", Vec::new());
                    self.mode = Mode::InColumnGroup;
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    });
                }
                "tbody" | "tfoot" | "thead" => {
                    self.clear_to_table_context();
                    self.append_element(&name, attributes);
                    self.mode = Mode::InTableBody;
                }
                "td" | "th" | "tr" => {
                    self.clear_to_table_context();
                    self.append_element("tbody", Vec::new());
                    self.mode = Mode::InTableBody;
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    });
                }
                "table" => {
                    if self.close_table() {
                        self.process(Token::StartTag {
                            name,
                            attributes,
                            self_closing,
                        });
                    }
                }
                "style" | "script" | "template" => self.process_in_head(Token::StartTag {
                    name,
                    attributes,
                    self_closing,
                }),
                // A form in a table belongs to the table, and a document has
                // one form element unless a template holds it.
                "form" => {
                    if self.form.is_some() && !self.has_open_template() {
                        return;
                    }
                    let form = self.create_element("form", attributes);
                    self.attach(self.current(), form);
                    if !self.has_open_template() {
                        self.form = Some(form);
                    }
                }
                "input" => {
                    let hidden = attributes
                        .iter()
                        .any(|(key, value)| key == "type" && value.eq_ignore_ascii_case("hidden"));
                    if hidden {
                        let input = self.create_element("input", attributes);
                        self.attach(self.current(), input);
                    } else {
                        self.foster_in_body(Token::StartTag {
                            name,
                            attributes,
                            self_closing,
                        });
                    }
                }
                _ => self.foster_in_body(Token::StartTag {
                    name,
                    attributes,
                    self_closing,
                }),
            },
            Token::EndTag { name } => match name.as_ref() {
                "table" => {
                    let _ = self.close_table();
                }
                // A template end tag belongs to the head rules, and it closes
                // the template without fostering anything.
                "template" => self.process_in_head(Token::EndTag { name }),
                "body" | "caption" | "col" | "colgroup" | "html" | "tbody" | "td" | "tfoot"
                | "th" | "thead" | "tr" => {}
                _ => self.foster_in_body(Token::EndTag { name }),
            },
        }
    }

    pub(super) fn process_in_table_body(&mut self, token: Token) {
        match token {
            Token::StartTag {
                ref name,
                ref attributes,
                self_closing,
            } => match name.as_ref() {
                "tr" => {
                    self.clear_to_table_body_context();
                    self.append_element("tr", attributes.clone());
                    self.mode = Mode::InRow;
                }
                "td" | "th" => {
                    self.clear_to_table_body_context();
                    self.append_element("tr", Vec::new());
                    self.mode = Mode::InRow;
                    self.process(Token::StartTag {
                        name: name.clone(),
                        attributes: attributes.clone(),
                        self_closing,
                    });
                }
                "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead" => {
                    if self.section_in_scope() && self.close_section() {
                        self.process(Token::StartTag {
                            name: name.clone(),
                            attributes: attributes.clone(),
                            self_closing,
                        });
                    }
                }
                _ => self.reprocess_in_table(token),
            },
            Token::EndTag { ref name } => match name.as_ref() {
                "tbody" | "tfoot" | "thead" => {
                    if self.named_in_table_scope(name) {
                        let _ = self.close_section();
                    }
                }
                "table" => {
                    if self.section_in_scope() && self.close_section() {
                        self.process(Token::EndTag { name: name.clone() });
                    }
                }
                _ => self.reprocess_in_table(token),
            },
            _ => self.reprocess_in_table(token),
        }
    }

    pub(super) fn process_in_row(&mut self, token: Token) {
        match token {
            Token::StartTag {
                ref name,
                ref attributes,
                self_closing,
            } => match name.as_ref() {
                "td" | "th" => {
                    self.clear_to_row_context();
                    self.append_element(name, attributes.clone());
                    self.push_marker();
                    self.mode = Mode::InCell;
                }
                "caption" | "col" | "colgroup" | "tbody" | "tfoot" | "thead" | "tr" => {
                    if self.named_in_table_scope("tr") && self.close_row() {
                        self.process(Token::StartTag {
                            name: name.clone(),
                            attributes: attributes.clone(),
                            self_closing,
                        });
                    }
                }
                _ => self.reprocess_in_table(token),
            },
            Token::EndTag { ref name } => match name.as_ref() {
                "tr" => {
                    if self.named_in_table_scope("tr") {
                        let _ = self.close_row();
                    }
                }
                "table" => {
                    if self.named_in_table_scope("tr") && self.close_row() {
                        self.process(Token::EndTag { name: name.clone() });
                    }
                }
                "tbody" | "tfoot" | "thead" => {
                    if self.named_in_table_scope(name) && self.close_row() {
                        self.process(Token::EndTag { name: name.clone() });
                    }
                }
                _ => self.reprocess_in_table(token),
            },
            _ => self.reprocess_in_table(token),
        }
    }

    pub(super) fn process_in_cell(&mut self, token: Token) {
        match token {
            Token::EndTag { ref name } => match name.as_ref() {
                "td" | "th" => {
                    if self.named_in_table_scope(name) {
                        let _ = self.close_cell();
                    }
                }
                // The table part end tags close the cell and continue outside it.
                "table" | "tbody" | "tfoot" | "thead" | "tr" => {
                    if self.named_in_table_scope(name) && self.close_cell() {
                        self.process(Token::EndTag { name: name.clone() });
                    }
                }
                // These end tags belong outside the cell and are ignored here.
                "body" | "caption" | "col" | "colgroup" | "html" => {}
                _ => self.process_in_body(token),
            },
            Token::StartTag { ref name, .. }
                if matches!(
                    name.as_ref(),
                    "caption"
                        | "col"
                        | "colgroup"
                        | "tbody"
                        | "td"
                        | "tfoot"
                        | "th"
                        | "thead"
                        | "tr"
                ) =>
            {
                if self.cell_in_table_scope() && self.close_cell() {
                    self.process(token);
                }
            }
            _ => self.process_in_body(token),
        }
    }

    pub(super) fn process_in_column_group(&mut self, token: Token) {
        match token {
            Token::Text(text) => {
                // The whitespace of a run stays in the column group, and the
                // rest of it leaves the group.
                let (leading, rest) = split_leading_whitespace(&text);
                if !leading.is_empty() {
                    self.append_text(leading);
                }
                if rest.is_empty() {
                    return;
                }
                if self.column_group_open() && self.leave_column_group() {
                    self.process(Token::Text(Cow::Owned(rest.to_owned())));
                }
            }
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
                "col" => {
                    let column = self.create_element("col", attributes);
                    self.attach(self.current(), column);
                }
                "template" => self.process_in_head(Token::StartTag {
                    name,
                    attributes,
                    self_closing,
                }),
                _ => {
                    if self.column_group_open() && self.leave_column_group() {
                        self.process(Token::StartTag {
                            name,
                            attributes,
                            self_closing,
                        });
                    }
                }
            },
            Token::EndTag { name } => match name.as_ref() {
                "colgroup" => {
                    let _ = self.leave_column_group();
                }
                "col" => {}
                _ => {
                    if self.column_group_open() && self.leave_column_group() {
                        self.process(Token::EndTag { name });
                    }
                }
            },
        }
    }

    pub(super) fn process_in_caption(&mut self, token: Token) {
        match token {
            Token::EndTag { ref name } if name == "caption" => {
                if self.named_in_table_scope("caption") {
                    let _ = self.close_caption();
                }
            }
            Token::EndTag { ref name } if name == "table" => {
                if self.named_in_table_scope("caption") && self.close_caption() {
                    self.process(token);
                }
            }
            Token::EndTag { ref name }
                if matches!(
                    name.as_ref(),
                    "body"
                        | "col"
                        | "colgroup"
                        | "html"
                        | "tbody"
                        | "td"
                        | "tfoot"
                        | "th"
                        | "thead"
                        | "tr"
                ) => {}
            Token::StartTag { ref name, .. }
                if matches!(
                    name.as_ref(),
                    "caption"
                        | "col"
                        | "colgroup"
                        | "tbody"
                        | "td"
                        | "tfoot"
                        | "th"
                        | "thead"
                        | "tr"
                ) =>
            {
                if self.named_in_table_scope("caption") && self.close_caption() {
                    self.process(token);
                }
            }
            _ => self.process_in_body(token),
        }
    }

    /// Copies a token through the table mode and comes back.
    ///
    /// The mode is kept only when the table rules did not pick a new one, so a
    /// template that opens or closes here is not undone.
    fn reprocess_in_table(&mut self, token: Token) {
        let mode = self.mode;
        let resets = self.mode_reset;
        self.mode = Mode::InTable;
        self.process(token);
        if self.mode_reset == resets && self.mode == Mode::InTable {
            self.mode = mode;
        }
    }

    /// Handles a token in the body mode with foster parenting turned on.
    fn foster_in_body(&mut self, token: Token) {
        let mode = self.mode;
        let resets = self.mode_reset;
        self.mode = Mode::InBody;
        self.foster = true;
        self.process(token);
        self.foster = false;
        if self.mode_reset == resets && self.mode == Mode::InBody {
            self.mode = mode;
        }
    }

    /// Closes the open table.
    ///
    /// Returns `false` when the table is the fragment context clone: a
    /// fragment cannot close its own container, and the token is then ignored.
    fn close_table(&mut self) -> bool {
        if !self.named_in_table_scope("table") || !self.close_element("table") {
            return false;
        }
        self.reset_insertion_mode();
        true
    }

    /// Pops the open table section and returns to the table mode.
    ///
    /// Returns `false` when the section is the fragment context clone.
    fn close_section(&mut self) -> bool {
        self.clear_to_table_body_context();
        if !self.pop_current() {
            return false;
        }
        self.mode = Mode::InTable;
        true
    }

    /// Pops the open row and returns to the table body mode.
    ///
    /// Returns `false` when the row is the fragment context clone.
    fn close_row(&mut self) -> bool {
        self.clear_to_row_context();
        if !self.pop_current() {
            return false;
        }
        self.mode = Mode::InTableBody;
        true
    }

    /// Closes the open cell and returns to the row mode.
    ///
    /// Returns `false` when the cell is the fragment context clone.
    fn close_cell(&mut self) -> bool {
        self.close_implied_end_tags(None);
        let Some(position) = self.open.iter().rposition(|&node| {
            self.element_name(node)
                .is_some_and(|name| matches!(name, "td" | "th"))
        }) else {
            return false;
        };
        // A cell at the bottom of the stack is a fragment context clone, which
        // cannot be popped.
        if position == 0 {
            return false;
        }
        self.open.truncate(position);
        self.clear_to_marker();
        self.mode = Mode::InRow;
        true
    }

    /// Closes the open caption, or reports that it is the fragment context
    /// clone, which cannot be closed.
    fn close_caption(&mut self) -> bool {
        if !self.close_element("caption") {
            return false;
        }
        self.clear_to_marker();
        self.mode = Mode::InTable;
        true
    }

    /// Leaves the column group mode, or reports that the group is the fragment
    /// context clone, which cannot be popped.
    fn leave_column_group(&mut self) -> bool {
        if self.column_group_open() && !self.pop_current() {
            return false;
        }
        self.mode = Mode::InTable;
        true
    }

    /// Returns `true` when the current open element is a `colgroup`.
    ///
    /// Only a column group can be left; inside a template the contents node
    /// holds the columns, so a token that does not belong to the group is
    /// ignored instead.
    fn column_group_open(&self) -> bool {
        self.element_name(self.current()) == Some("colgroup")
    }

    /// Returns `true` when an open `td` or `th` element is in table scope.
    fn cell_in_table_scope(&self) -> bool {
        self.named_in_table_scope("td") || self.named_in_table_scope("th")
    }

    fn section_in_scope(&self) -> bool {
        self.named_in_table_scope("tbody")
            || self.named_in_table_scope("tfoot")
            || self.named_in_table_scope("thead")
    }

    /// Returns `true` when an open element named `name` is in table scope.
    ///
    /// Table scope ends at `html`, `table` and `template` only, so a cell or a
    /// foreign element above the table does not hide it.
    fn named_in_table_scope(&self, name: &str) -> bool {
        for &candidate in self.open.iter().rev() {
            match self.element_name(candidate) {
                Some(element) if element == name => return true,
                Some("html" | "table" | "template") => return false,
                _ => {}
            }
        }
        false
    }

    /// Pops the current open element and reports whether it popped one.
    fn pop_current(&mut self) -> bool {
        if self.open.len() > 1 {
            self.open.pop();
            return true;
        }
        false
    }

    fn clear_to_table_context(&mut self) {
        self.clear_to(&["table", "template", "html"]);
    }

    fn clear_to_table_body_context(&mut self) {
        self.clear_to(&["tbody", "tfoot", "thead", "template", "html"]);
    }

    fn clear_to_row_context(&mut self) {
        self.clear_to(&["tr", "template", "html"]);
    }

    /// Pops open elements until the current one is one of `names`.
    ///
    /// A foreign element is never a table part, so the walk pops it and
    /// continues; a template contents node has no name and stops the walk.
    fn clear_to(&mut self, names: &[&str]) {
        while self.open.len() > 1 {
            let current = self.current();
            if self.sink.is_contents(current) {
                break;
            }
            let Some(name) = self.element_name(current).map(str::to_owned) else {
                self.pop_open();
                continue;
            };
            if names.contains(&name.as_ref()) {
                break;
            }
            self.pop_open();
        }
    }
}
