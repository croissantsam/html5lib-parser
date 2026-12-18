//! Element insertion, fostering and script hooks of the tree builder.

use std::borrow::Cow;

use super::{ScriptFrame, TreeBuilder, rules};
use crate::sink::{Namespace, TreeSink};
use crate::token::Attributes;

impl<'a, S: TreeSink> TreeBuilder<'a, S> {
    /// Copies the name and attributes of `node` for a replacement element.
    pub(super) fn attributes_of(&self, node: S::Node) -> Attributes<'static> {
        self.sink
            .attributes(node)
            .into_iter()
            .map(|(_, name, value)| (Cow::Owned(name.to_owned()), Cow::Owned(value.to_owned())))
            .collect()
    }

    pub(super) fn create_element(&mut self, name: &str, attributes: Attributes<'_>) -> S::Node {
        let listed = matches!(
            name,
            "button" | "fieldset" | "input" | "object" | "output" | "select" | "textarea"
        );
        let has_form_attribute = attributes
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case("form"));
        let form = self.form;
        let element = self.sink.create_element(Namespace::Html, name);
        self.apply_attributes(element, attributes);
        if let Some(form) = form
            && ((listed && !has_form_attribute) || name == "img")
        {
            self.sink.associate_form_control(element, form);
        }
        element
    }

    pub(super) fn apply_attributes(&mut self, node: S::Node, attributes: Attributes<'_>) {
        for (name, value) in attributes {
            assert!(
                self.sink.set_attribute(node, None, &name, &value),
                "tokenizer produces valid attribute names"
            );
        }
    }

    /// Applies the attributes of a repeated `html` or `body` start tag.
    ///
    /// The tree construction rules add an attribute only when the element has
    /// no attribute with that name, so the first value wins and a later value
    /// for the same name is ignored.
    pub(super) fn merge_attributes(&mut self, node: S::Node, attributes: Attributes<'_>) {
        for (name, value) in attributes {
            if self.sink.attribute(node, &name).is_some() {
                continue;
            }
            assert!(
                self.sink.set_attribute(node, None, &name, &value),
                "tokenizer produces valid attribute names"
            );
        }
    }

    pub(super) fn append_element(&mut self, name: &str, attributes: Attributes<'_>) -> S::Node {
        let element = self.create_element(name, attributes);
        self.attach_open(element);
        self.open.push(element);
        element
    }

    /// Attaches a node to the current element, or before the open table when
    /// foster parenting is on.
    pub(super) fn attach_open(&mut self, child: S::Node) {
        if self.foster {
            if let Some((parent, reference)) = self.foster_location() {
                // A document holds one element child, so fostered content
                // cannot join it: the DOM rejects the insertion and the token
                // is dropped.
                if parent == self.sink.root() {
                    return;
                }
                if self.sink.insert_before(parent, child, reference) {
                    return;
                }
            }
        }
        self.attach(self.current(), child);
    }

    /// Returns where a fostered node goes: the parent, and the node to insert
    /// before, which is `None` to append.
    ///
    /// The node goes before the open table, in the parent of the table, or into
    /// the contents node of a template that sits inside that table.
    pub(super) fn foster_location(&self) -> Option<(S::Node, Option<S::Node>)> {
        // Foster parenting moves content out of a table part only. Inside a
        // block that was already fostered, content belongs to that block.
        if !self.is_table_part(self.current()) {
            return None;
        }
        self.foster_target_for(self.current())
    }

    /// Returns `true` for the elements that hold table content.
    pub(super) fn is_table_part(&self, node: S::Node) -> bool {
        self.element_name(node)
            .is_some_and(|name| matches!(name, "table" | "tbody" | "tfoot" | "thead" | "tr"))
    }

    /// Returns the innermost open `table` element.
    pub(super) fn open_table(&self) -> Option<S::Node> {
        self.open
            .iter()
            .rev()
            .copied()
            .find(|&node| self.element_name(node) == Some("table"))
    }

    pub(super) fn append_text(&mut self, text: &str) {
        // The text of the open `script` element is also the script source.
        let current = self.current();
        if let Some(script) = self.script.as_mut() {
            if script.node == current {
                script.source.push_str(text);
            }
        }
        if self.foster {
            if let Some((parent, reference)) = self.foster_location() {
                // A document holds no text child, so fostered text that would
                // join one is dropped, as the DOM drops it.
                if parent == self.sink.root() {
                    return;
                }
                if self.insert_fostered_text(parent, reference, text) {
                    return;
                }
            }
        }
        let current = self.current();
        self.sink
            .append_text(current, text)
            .expect("tree builder appends text to a container");
    }

    /// Inserts fostered text before the open table, merging it with a text node
    /// that already sits there.
    pub(super) fn insert_fostered_text(
        &mut self,
        parent: S::Node,
        reference: Option<S::Node>,
        text: &str,
    ) -> bool {
        let previous = reference.and_then(|reference| {
            let children = self.sink.children(parent);
            let position = children.iter().position(|&child| child == reference)?;
            position
                .checked_sub(1)
                .and_then(|index| children.get(index).copied())
        });
        let existing = previous
            .and_then(|node| self.sink.text(node))
            .map(str::to_owned);
        if let Some((existing, previous)) = existing.zip(previous) {
            let combined = format!("{existing}{text}");
            let node = self.sink.create_text(&combined);
            if !self.sink.remove_child(parent, previous) {
                return false;
            }
            return self.sink.insert_before(parent, node, reference);
        }
        let node = self.sink.create_text(text);
        self.sink.insert_before(parent, node, reference)
    }

    /// Records the `script` element that just opened, when a hook can run it.
    pub(super) fn start_script(&mut self, node: S::Node) {
        self.script = Some(ScriptFrame {
            node,
            source: String::new(),
        });
    }

    /// Tells the sink that a script is still open at the end of the input.
    pub(super) fn note_unclosed_script(&mut self, eof: bool) {
        if !eof {
            return;
        }
        if let Some(frame) = self.script.as_ref() {
            self.sink.script_unclosed(frame.node);
        }
    }

    /// Runs the script that just closed and keeps the text that it wrote.
    pub(super) fn finish_script(&mut self) {
        let Some(frame) = self.script.take() else {
            return;
        };
        if self.pause_scripts {
            self.deferred_script = Some(frame);
            return;
        }
        let Some(runner) = self.scripts.as_mut() else {
            return;
        };
        if let Some(written) = runner.run_script(&mut self.sink, &frame.source) {
            self.script_output.push_str(&written);
        }
    }

    /// Records a marker in the list of active formatting elements.
    pub(super) fn push_marker(&mut self) {
        self.active.push_marker();
    }

    /// Drops the active formatting elements above the last marker.
    pub(super) fn clear_to_marker(&mut self) {
        self.active.clear_to_marker();
    }

    pub(super) fn attach(&mut self, parent: S::Node, child: S::Node) {
        assert!(
            self.sink.append_child(parent, child),
            "tree builder creates valid parent and child links"
        );
    }

    /// Closes the nearest open element named `name`, without a special check.
    pub(super) fn close_element(&mut self, name: &str) -> bool {
        let found = self.open.iter().rposition(|&node| {
            self.sink
                .element_name(node)
                .is_some_and(|element| element == name)
        });
        match found {
            Some(position) if position > 0 => {
                self.open.truncate(position);
                true
            }
            _ => false,
        }
    }

    /// Closes an open list item or definition item, and the elements above it.
    ///
    /// A special element other than `address`, `div` or `p` stops the walk, so a
    /// `search` between the list items keeps the first item open.
    pub(super) fn close_list_item(&mut self, names: &[&str]) {
        for position in (0..self.open.len()).rev() {
            let Some(&node) = self.open.get(position) else {
                break;
            };
            let Some(element) = self.element_name(node).map(str::to_owned) else {
                break;
            };
            if names.contains(&element.as_str()) {
                self.open.truncate(position.max(1));
                return;
            }
            if rules::is_special(&element) && !matches!(element.as_str(), "address" | "div" | "p") {
                return;
            }
        }
    }
}
