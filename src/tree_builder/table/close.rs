//! Helpers of the table insertion modes: closing elements and scope checks.

use super::super::TreeSink;
use super::{Mode, TreeBuilder};
use crate::token::Token;

impl<S: TreeSink> TreeBuilder<'_, S> {
    /// Copies a token through the table mode and comes back.
    ///
    /// The mode is kept only when the table rules did not pick a new one, so a
    /// template that opens or closes here is not undone.
    pub(super) fn reprocess_in_table(&mut self, token: Token) {
        let mode = self.mode;
        let resets = self.mode_reset;
        self.mode = Mode::InTable;
        self.process(token);
        if self.mode_reset == resets && self.mode == Mode::InTable {
            self.mode = mode;
        }
    }

    /// Handles a token in the body mode with foster parenting turned on.
    pub(super) fn foster_in_body(&mut self, token: Token) {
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
    pub(super) fn close_table(&mut self) -> bool {
        if !self.named_in_table_scope("table") || !self.close_element("table") {
            return false;
        }
        self.reset_insertion_mode();
        true
    }

    /// Pops the open table section and returns to the table mode.
    ///
    /// Returns `false` when the section is the fragment context clone.
    pub(super) fn close_section(&mut self) -> bool {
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
    pub(super) fn close_row(&mut self) -> bool {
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
    pub(super) fn close_cell(&mut self) -> bool {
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
    pub(super) fn close_caption(&mut self) -> bool {
        if !self.close_element("caption") {
            return false;
        }
        self.clear_to_marker();
        self.mode = Mode::InTable;
        true
    }

    /// Leaves the column group mode, or reports that the group is the fragment
    /// context clone, which cannot be popped.
    pub(super) fn leave_column_group(&mut self) -> bool {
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
    pub(super) fn column_group_open(&self) -> bool {
        self.element_name(self.current()) == Some("colgroup")
    }

    /// Returns `true` when an open `td` or `th` element is in table scope.
    pub(super) fn cell_in_table_scope(&self) -> bool {
        self.named_in_table_scope("td") || self.named_in_table_scope("th")
    }

    pub(super) fn section_in_scope(&self) -> bool {
        self.named_in_table_scope("tbody")
            || self.named_in_table_scope("tfoot")
            || self.named_in_table_scope("thead")
    }

    /// Returns `true` when an open element named `name` is in table scope.
    ///
    /// Table scope ends at `html`, `table` and `template` only, so a cell or a
    /// foreign element above the table does not hide it.
    pub(super) fn named_in_table_scope(&self, name: &str) -> bool {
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
    pub(super) fn pop_current(&mut self) -> bool {
        if self.open.len() > 1 {
            self.open.pop();
            return true;
        }
        false
    }

    pub(super) fn clear_to_table_context(&mut self) {
        self.clear_to(&["table", "template", "html"]);
    }

    pub(super) fn clear_to_table_body_context(&mut self) {
        self.clear_to(&["tbody", "tfoot", "thead", "template", "html"]);
    }

    pub(super) fn clear_to_row_context(&mut self) {
        self.clear_to(&["tr", "template", "html"]);
    }

    /// Pops open elements until the current one is one of `names`.
    ///
    /// A foreign element is never a table part, so the walk pops it and
    /// continues; a template contents node has no name and stops the walk.
    pub(super) fn clear_to(&mut self, names: &[&str]) {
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
