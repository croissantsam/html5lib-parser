//! The select insertion modes.
//!
//! A `select` element owns `option` and `optgroup` elements, and it also holds
//! other content. The body rules close an option or an optgroup only when it is
//! the current node, so the select modes add the rules that read the open
//! select instead: a start tag closes the element that it replaces, `hr` closes
//! both, another `select` closes the open one, and an `input` leaves the select.
//! A table part closes the select too, which is the "in select in table" mode.
//!
//! Every other token runs through the body rules, so an option keeps its text
//! and its markup.

use std::borrow::Cow;

use super::TreeSink;
use super::rules::is_special;
use super::{Mode, TreeBuilder};
use crate::token::{Attributes, Token};

/// The start and end tags that close a select inside a table.
const TABLE_PARTS: [&str; 8] = [
    "caption", "table", "tbody", "tfoot", "thead", "tr", "td", "th",
];

/// A node that a `selectedcontent` copy keeps, with the data it needs.
enum Copied {
    /// A text node.
    Text(String),
    /// An element, with its name and its attributes.
    Element {
        /// The tag name.
        name: String,
        /// The attributes, as name and value pairs.
        attributes: Attributes<'static>,
    },
}

/// Returns `true` for the elements that a `selectedcontent` copy leaves out.
fn is_hidden_from_selectedcontent(name: &str) -> bool {
    matches!(name, "script" | "frame" | "iframe" | "embed" | "object")
}

impl<S: TreeSink> TreeBuilder<'_, S> {
    /// The "in select" insertion mode.
    pub(super) fn process_in_select(&mut self, token: Token<'_>) {
        match token {
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => match name.as_ref() {
                "option" => self.start_option(attributes),
                "optgroup" => self.start_optgroup(attributes),
                "hr" => self.start_hr(attributes),
                "select" => self.start_nested_select(),
                "input" => self.start_input_in_select(attributes, self_closing),
                "template" => self.process_in_head(Token::StartTag {
                    name,
                    attributes,
                    self_closing,
                }),
                name if TABLE_PARTS.contains(&name) => {}
                _ => self.process_in_body(Token::StartTag {
                    name,
                    attributes,
                    self_closing,
                }),
            },
            Token::EndTag { name } => match name.as_ref() {
                "option" => self.end_option(),
                "optgroup" => self.end_optgroup(),
                "select" => self.end_select(),
                "template" => self.process_in_head(Token::EndTag { name }),
                _ => self.process_in_body(Token::EndTag { name }),
            },
            other => self.process_in_body(other),
        }
    }

    /// The "in select in table" insertion mode.
    ///
    /// A table part closes the select and then runs again in the table mode, so
    /// a cell, a row or a caption continues in the table that holds the select.
    pub(super) fn process_in_select_in_table(&mut self, token: Token) {
        let closes = match &token {
            Token::StartTag { name, .. } => TABLE_PARTS.contains(&name.as_ref()),
            Token::EndTag { name } => TABLE_PARTS.contains(&name.as_ref()),
            _ => false,
        };
        if !closes {
            self.process_in_select(token);
            return;
        }
        // An end tag closes the select only for an element that is in scope.
        if let Token::EndTag { name } = &token {
            if !self.held_in_table_scope(name) {
                return;
            }
        }
        if self.leave_select() {
            self.process(token);
        }
    }

    /// Inserts a select element and picks the mode that holds its children.
    pub(super) fn start_select(&mut self, attributes: Attributes<'_>) {
        self.frameset_ok = false;
        self.reconstruct_formatting();
        if self.stream_paused {
            return;
        }
        self.append_element("select", attributes);
        self.mode = self.select_mode();
    }

    /// Returns the mode for the children of the select that opens now.
    ///
    /// A select that sits inside an open table keeps the table rules, so that
    /// the next table part closes it. A reset uses the same rule for the open
    /// select.
    pub(super) fn select_mode(&self) -> Mode {
        if self.open_table().is_some() {
            Mode::InSelectInTable
        } else {
            Mode::InSelect
        }
    }

    /// Inserts an option, after the option or optgroup that it replaces.
    fn start_option(&mut self, attributes: Attributes<'_>) {
        if self.named_in_scope("select") {
            self.close_implied_end_tags(Some("optgroup"));
        } else if self.is_current("option") {
            self.pop_open();
        }
        self.reconstruct_formatting();
        if self.stream_paused {
            return;
        }
        self.append_element("option", attributes);
    }

    /// Inserts an optgroup, after the option and optgroup that it replaces.
    fn start_optgroup(&mut self, attributes: Attributes<'_>) {
        if self.named_in_scope("select") {
            self.close_implied_end_tags(None);
        } else if self.is_current("option") {
            self.pop_open();
        }
        self.reconstruct_formatting();
        if self.stream_paused {
            return;
        }
        self.append_element("optgroup", attributes);
    }

    /// Inserts an hr as a child of the select, so that it is a sibling of the
    /// option and optgroup elements around it.
    fn start_hr(&mut self, attributes: Attributes<'_>) {
        if self.paragraph_in_button_scope() {
            self.close_element("p");
        }
        if self.named_in_scope("select") {
            self.close_implied_end_tags(None);
        }
        self.frameset_ok = false;
        self.append_element("hr", attributes);
        self.pop_open();
    }

    /// A select start tag closes the open select, and the tag is then dropped.
    fn start_nested_select(&mut self) {
        if self.in_select_fragment() {
            return;
        }
        let _ = self.leave_select();
    }

    /// An input leaves the open select, and belongs to the content around it.
    ///
    /// The select of a fragment context cannot close, so its input is dropped.
    fn start_input_in_select(&mut self, attributes: Attributes<'_>, self_closing: bool) {
        if self.in_select_fragment() || !self.leave_select() {
            return;
        }
        self.process_in_body(Token::StartTag {
            name: Cow::Borrowed("input"),
            attributes,
            self_closing,
        });
    }

    fn end_option(&mut self) {
        if self.is_current("option") {
            self.pop_open();
        }
    }

    /// Closes an optgroup, and the option inside it.
    fn end_optgroup(&mut self) {
        let option_in_optgroup = self.open.len() >= 2
            && self.element_name(self.open[self.open.len() - 1]) == Some("option")
            && self.element_name(self.open[self.open.len() - 2]) == Some("optgroup");
        if option_in_optgroup {
            self.pop_open();
        }
        if self.is_current("optgroup") {
            self.pop_open();
        }
    }

    /// Closes the open select, as the "any other end tag" rule does.
    ///
    /// An element that is not special may sit above the select, and a special
    /// element keeps the select open.
    fn end_select(&mut self) {
        let mut closes = false;
        for &node in self.open.iter().rev() {
            match self.element_name(node) {
                Some("select") => {
                    closes = true;
                    break;
                }
                Some(name) if is_special(name) => break,
                _ => {}
            }
        }
        if closes && self.close_element("select") {
            self.reset_insertion_mode();
        }
    }

    /// Pops the open select and the elements above it, and picks the mode of
    /// what is left.
    ///
    /// Returns `false` when no select is in scope, or when the select is a
    /// fragment's context clone, which stays open.
    fn leave_select(&mut self) -> bool {
        if !self.named_in_scope("select") || !self.close_element("select") {
            return false;
        }
        self.reset_insertion_mode();
        true
    }

    /// Returns `true` when the current open element is the HTML element `name`.
    fn is_current(&self, name: &str) -> bool {
        self.element_name(self.current()) == Some(name)
    }

    /// Copies the selected option into each select's `selectedcontent`.
    ///
    /// The specification copies the option when the parser has finished the
    /// children of a select, so the parse runs this once, at its end. A
    /// `selectedcontent` element holds the children of the selected option, and
    /// no option leaves it empty.
    pub(super) fn finish_selected_contents(&mut self) {
        if !self.has_selectedcontent {
            return;
        }
        let mut selects = Vec::new();
        self.collect_named(self.sink.root(), "select", &mut selects);
        for select in selects {
            let mut contents = Vec::new();
            self.collect_named(select, "selectedcontent", &mut contents);
            let Some(&content) = contents.first() else {
                continue;
            };
            let mut options = Vec::new();
            self.collect_select_options(select, false, &mut options);
            let selected = self.selected_option(select, &options);
            self.clear_children(content);
            if let Some(option) = selected {
                for child in self.child_nodes(option) {
                    self.clone_node(child, content);
                }
            }
        }
    }

    /// Collects the options of one select in tree order.
    ///
    /// An option under another option, an `hr`, a `datalist`, a nested
    /// `selectedcontent`, a nested `select`, or a nested `optgroup` does not
    /// belong to the list.
    fn collect_select_options(&self, parent: S::Node, in_optgroup: bool, found: &mut Vec<S::Node>) {
        for child in self.child_nodes(parent) {
            match self.element_name(child) {
                Some("option") => {
                    found.push(child);
                    continue;
                }
                Some("optgroup") => {
                    if in_optgroup {
                        continue;
                    }
                    self.collect_select_options(child, true, found);
                    continue;
                }
                Some("hr" | "datalist" | "selectedcontent" | "select") => continue,
                _ => {}
            }
            self.collect_select_options(child, in_optgroup, found);
        }
    }

    /// Returns the option that the select shows.
    ///
    /// An option with a `selected` attribute wins, and the last one of them
    /// unselects the earlier ones. Without one, a single-line select with no
    /// `multiple` attribute selects its first enabled option.
    fn selected_option(&self, select: S::Node, options: &[S::Node]) -> Option<S::Node> {
        let chosen = options
            .iter()
            .rposition(|&option| self.sink.attribute(option, "selected").is_some())
            .and_then(|index| options.get(index).copied());
        if chosen.is_some() {
            return chosen;
        }
        if self.sink.attribute(select, "multiple").is_some() {
            return None;
        }
        let size = self
            .sink
            .attribute(select, "size")
            .and_then(|raw| raw.trim().parse::<usize>().ok())
            .filter(|size| *size > 1)
            .unwrap_or(1);
        if size != 1 {
            return None;
        }
        options
            .iter()
            .copied()
            .find(|&option| !self.option_disabled_in_select(option, select))
    }

    /// Returns true when an option is disabled through itself, its nearest
    /// optgroup, or the select.
    fn option_disabled_in_select(&self, option: S::Node, select: S::Node) -> bool {
        if self.sink.attribute(option, "disabled").is_some() {
            return true;
        }
        let mut ancestor = self.sink.parent(option);
        let mut seen_optgroup = false;
        while let Some(current) = ancestor {
            if current == select {
                return self.sink.attribute(current, "disabled").is_some();
            }
            match self.element_name(current) {
                Some("optgroup") => {
                    if seen_optgroup {
                        return false;
                    }
                    seen_optgroup = true;
                    if self.sink.attribute(current, "disabled").is_some() {
                        return true;
                    }
                }
                Some("option" | "hr" | "datalist" | "selectedcontent" | "select") => return false,
                _ => {}
            }
            ancestor = self.sink.parent(current);
        }
        false
    }

    /// Collects the descendants of `parent` named `name`, in tree order.
    fn collect_named(&self, parent: S::Node, name: &str, found: &mut Vec<S::Node>) {
        for child in self.child_nodes(parent) {
            if self.element_name(child) == Some(name) {
                found.push(child);
            }
            self.collect_named(child, name, found);
        }
    }

    /// Returns the children of `node`, as a list that a caller may change.
    fn child_nodes(&self, node: S::Node) -> Vec<S::Node> {
        self.sink.children(node)
    }

    /// Removes every child of `node`.
    fn clear_children(&mut self, node: S::Node) {
        for child in self.child_nodes(node) {
            let _ = self.sink.remove_child(node, child);
        }
    }

    /// Copies `source` and its children below `target`.
    ///
    /// The copy keeps the text, the element names and the attributes, which is
    /// what a `selectedcontent` element shows.
    fn clone_node(&mut self, source: S::Node, target: S::Node) {
        let copy = if let Some(text) = self.sink.text(source) {
            Copied::Text(text.to_owned())
        } else if let Some(name) = self.sink.element_name(source) {
            Copied::Element {
                name: name.to_owned(),
                attributes: self.attributes_of(source),
            }
        } else {
            return;
        };
        match copy {
            Copied::Text(text) => {
                let _ = self.sink.append_text(target, &text);
            }
            Copied::Element { name, attributes } => {
                if is_hidden_from_selectedcontent(&name) {
                    return;
                }
                let clone = self.create_element(&name, attributes);
                if !self.sink.append_child(target, clone) {
                    return;
                }
                for child in self.child_nodes(source) {
                    self.clone_node(child, clone);
                }
            }
        }
    }

    /// Returns `true` when the fragment context is a select element.
    fn in_select_fragment(&self) -> bool {
        self.fragment
            .is_some_and(|node| self.element_name(node) == Some("select"))
    }

    /// Returns `true` when an open element named `name` is in table scope.
    fn held_in_table_scope(&self, name: &str) -> bool {
        for &node in self.open.iter().rev() {
            match self.element_name(node) {
                Some(element) if element == name => return true,
                Some("html" | "table" | "template") => return false,
                _ => {}
            }
        }
        false
    }
}
