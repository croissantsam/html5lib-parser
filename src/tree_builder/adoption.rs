//! The adoption agency algorithm for formatting end tags.
//!
//! The algorithm keeps the tree balanced when a formatting element is closed in
//! the wrong place. When a block element sits between the formatting element
//! and its end tag, that block becomes the furthest block: its children move
//! into a clone of the formatting element, and the clone stays open below the
//! block.
//!
//! This module uses the open element stack as a `Vec` with `html` first and the
//! current node last. The specification describes the same stack from the other
//! end, so a node "below" another node here means a larger index.

use super::TreeBuilder;
use super::TreeSink;
use super::rules::is_special;
use std::borrow::Cow;

/// Maximum number of outer loop passes, as the specification requires.
const MAX_OUTER_PASSES: usize = 8;

/// Where the replacement element goes in the list of active formatting elements.
#[derive(Clone, Copy)]
enum Bookmark<N> {
    /// At the position where the formatting element was.
    Replace,
    /// Directly after `anchor`.
    After(N),
}

impl<S: TreeSink> TreeBuilder<'_, S> {
    /// Runs the adoption agency algorithm for the end tag `name`.
    pub(super) fn adoption_agency(&mut self, name: &str) {
        if self.adoption_fast_path(name) {
            return;
        }
        for _ in 0..MAX_OUTER_PASSES {
            if !self.adoption_pass(name) {
                return;
            }
        }
    }

    /// Handles the simple case: the current node is the formatting element and
    /// it is not in the list of active formatting elements.
    fn adoption_fast_path(&mut self, name: &str) -> bool {
        let current = self.current();
        if self.element_name(current) == Some(name) && !self.active.contains(current) {
            self.pop_open();
            return true;
        }
        false
    }

    /// Runs one pass of the outer loop. Returns `true` to run another pass.
    fn adoption_pass(&mut self, name: &str) -> bool {
        let Some(formatting_index) = self.last_formatting_index_across_markers(name) else {
            self.close_element(name);
            return false;
        };
        let Some(formatting) = self.active.get(formatting_index) else {
            return false;
        };
        // The replacement element is created for the token of the entry, so it
        // takes the attributes that the entry recorded.
        let Some(formatting_attributes) = self
            .active
            .attributes_at(formatting_index)
            .map(<[_]>::to_vec)
        else {
            return false;
        };
        let Some(stack_index) = self.stack_index(formatting) else {
            self.active.remove_at(formatting_index);
            return false;
        };
        if !self.in_scope(formatting) {
            return false;
        }
        let Some(furthest_index) = self.furthest_block(stack_index) else {
            self.open.truncate(stack_index.max(1));
            self.active.remove_at(formatting_index);
            return false;
        };
        let Some(common_ancestor) = stack_index.checked_sub(1).map(|index| self.open[index]) else {
            return false;
        };
        let furthest = self.open[furthest_index];
        let Some((bookmark, last_node)) =
            self.adoption_inner_loop(furthest, furthest_index, formatting)
        else {
            return false;
        };

        if !self.insert_at_target(common_ancestor, last_node) {
            return false;
        }
        let Some(replacement) = self.clone_element(formatting) else {
            return false;
        };
        let children = self.sink.children(furthest);
        for child in children {
            if !self.sink.remove_child(furthest, child)
                || !self.sink.append_child(replacement, child)
            {
                return false;
            }
        }
        if !self.sink.append_child(furthest, replacement) {
            return false;
        }

        let position = self.active.position(formatting);
        self.active.remove(formatting);
        let insert_at = match bookmark {
            Bookmark::Replace => position,
            Bookmark::After(anchor) => self.active.position(anchor).map(|index| index + 1),
        };
        let insert_at = insert_at.unwrap_or_else(|| self.active.len());
        let formatting_attributes = formatting_attributes
            .into_iter()
            .map(|(name, value)| (Cow::Owned(name), Cow::Owned(value)))
            .collect();
        self.active
            .insert(insert_at, replacement, formatting_attributes);

        self.remove_from_stack(formatting);
        let Some(furthest_index) = self.stack_index(furthest) else {
            return false;
        };
        self.open.insert(furthest_index + 1, replacement);
        true
    }

    /// Runs the inner loop and returns the bookmark with the last moved node.
    ///
    /// Every formatting element between the furthest block and the formatting
    /// element is cloned, and the nodes above it move into the clone.
    fn adoption_inner_loop(
        &mut self,
        furthest: S::Node,
        furthest_index: usize,
        formatting: S::Node,
    ) -> Option<(Bookmark<S::Node>, S::Node)> {
        let mut bookmark = Bookmark::Replace;
        let mut last_node = furthest;
        let mut position = furthest_index;
        let mut counter = 0_usize;
        loop {
            counter += 1;
            position = position.checked_sub(1)?;
            let node = *self.open.get(position)?;
            if node == formatting {
                break;
            }
            if counter > 3 {
                self.active.remove(node);
            }
            if !self.active.contains(node) {
                self.open.remove(position);
                continue;
            }
            let replacement = self.clone_element(node)?;
            self.active.replace(node, replacement);
            *self.open.get_mut(position)? = replacement;
            if last_node == furthest {
                bookmark = Bookmark::After(replacement);
            }
            if !self.move_subtree(replacement, last_node) {
                return None;
            }
            last_node = replacement;
        }
        Some((bookmark, last_node))
    }

    /// Returns the index of the first special element below `formatting_index`.
    fn furthest_block(&self, formatting_index: usize) -> Option<usize> {
        self.open
            .iter()
            .enumerate()
            .skip(formatting_index + 1)
            .find(|&(_, &node)| self.element_name(node).is_some_and(is_special))
            .map(|(index, _)| index)
    }

    /// Creates an element with the name and attributes of `node`.
    fn clone_element(&mut self, node: S::Node) -> Option<S::Node> {
        let name = self.element_name(node)?.to_owned();
        let attributes = self.attributes_of(node);
        Some(self.create_element(&name, attributes))
    }

    /// Inserts `child` at the appropriate place for `target`.
    ///
    /// A table part holds table content only, so a node that belongs to it goes
    /// where foster parenting puts it instead: before the table, or into the
    /// contents node of a template inside the table.
    fn insert_at_target(&mut self, target: S::Node, child: S::Node) -> bool {
        if !self.is_table_part(target) {
            if self.sink.parent(child) == Some(target) {
                return true;
            }
            return self.move_subtree(target, child);
        }
        let Some((parent, reference)) = self.foster_target_for(target) else {
            return self.move_subtree(target, child);
        };
        if let Some(current_parent) = self.sink.parent(child) {
            if !self.sink.remove_child(current_parent, child) {
                return false;
            }
        }
        match reference {
            Some(reference) => self.sink.insert_before(parent, child, Some(reference)),
            None => self.sink.append_child(parent, child),
        }
    }

    /// Moves `child` to the end of the children of `parent`.
    ///
    /// Returns `false` when the DOM rejects the move, so the algorithm stops
    /// instead of leaving a half-applied tree.
    fn move_subtree(&mut self, parent: S::Node, child: S::Node) -> bool {
        if child == parent {
            return false;
        }
        if let Some(current_parent) = self.sink.parent(child) {
            if !self.sink.remove_child(current_parent, child) {
                return false;
            }
        }
        self.sink.append_child(parent, child)
    }
}
