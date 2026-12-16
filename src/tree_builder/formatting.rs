//! The list of active formatting elements.
//!
//! Formatting elements stay in this list after they leave the stack of open
//! elements. When text or an inline element arrives, the list is reconstructed
//! so the formatting continues in the new position.
//!
//! A marker is a length, not an entry: it records where the list of an outer
//! cell, caption or template ended, and reconstruction never crosses it.
//!
//! The list holds node handles of one [`TreeSink`], so it is generic over them.

use std::borrow::Cow;

use super::{TreeBuilder, TreeSink};
use crate::token::Attributes;

/// One entry: the element, and the attributes it had when it entered the list.
///
/// The specification keeps the token that created the entry, not the element
/// itself. A script can change an element after the parser made it, and a clone
/// of the entry then keeps the attributes of that token.
#[derive(Clone, Debug)]
struct Entry<N> {
    node: N,
    attributes: Vec<(String, String)>,
}

/// Copies the attributes of a token into owned strings.
///
/// An attribute that is already owned keeps its allocation.
fn owned(attributes: Attributes<'_>) -> Vec<(String, String)> {
    attributes
        .into_iter()
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect()
}

/// Returns the attributes of an entry, owned.
fn owned_slice(attributes: &[(String, String)]) -> Attributes<'static> {
    attributes
        .iter()
        .map(|(name, value)| (Cow::Owned(name.to_owned()), Cow::Owned(value.to_owned())))
        .collect()
}

/// The list of active formatting elements, oldest first.
#[derive(Debug)]
pub(super) struct ActiveFormatting<N> {
    entries: Vec<Entry<N>>,
    /// Lengths to clear the list back to, one per open cell or caption.
    markers: Vec<usize>,
}

impl<N> Default for ActiveFormatting<N> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            markers: Vec::new(),
        }
    }
}

impl<N: Copy + PartialEq> ActiveFormatting<N> {
    /// Returns the number of entries.
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns the element at `index`.
    pub(super) fn get(&self, index: usize) -> Option<N> {
        self.entries.get(index).map(|entry| entry.node)
    }

    /// Returns the attributes that the element at `index` was created from.
    pub(super) fn attributes_at(&self, index: usize) -> Option<&[(String, String)]> {
        self.entries
            .get(index)
            .map(|entry| entry.attributes.as_slice())
    }

    /// Replaces the element at `index`, and keeps the attributes of the entry.
    pub(super) fn set(&mut self, index: usize, node: N) {
        if let Some(entry) = self.entries.get_mut(index) {
            entry.node = node;
        }
    }

    /// Appends an element with the attributes it was created from.
    pub(super) fn push(&mut self, node: N, attributes: Attributes<'_>) {
        self.entries.push(Entry {
            node,
            attributes: owned(attributes),
        });
    }

    /// Removes the element at `index`.
    pub(super) fn remove_at(&mut self, index: usize) {
        if index < self.entries.len() {
            self.entries.remove(index);
        }
    }

    /// Removes every entry that refers to `node`.
    pub(super) fn remove(&mut self, node: N) {
        self.entries.retain(|entry| entry.node != node);
    }

    /// Returns the index of `node`, when the list holds it.
    pub(super) fn position(&self, node: N) -> Option<usize> {
        self.entries.iter().position(|entry| entry.node == node)
    }

    /// Inserts an element at `index`, clamped to the list length.
    pub(super) fn insert(&mut self, index: usize, node: N, attributes: Attributes<'_>) {
        let index = index.min(self.entries.len());
        self.entries.insert(
            index,
            Entry {
                node,
                attributes: owned(attributes),
            },
        );
    }

    /// Replaces every entry that refers to `old` with `new`.
    ///
    /// The entry keeps the attributes of the element it replaces, because they
    /// are the attributes of the token that created it.
    pub(super) fn replace(&mut self, old: N, new: N) {
        for entry in &mut self.entries {
            if entry.node == old {
                entry.node = new;
            }
        }
    }

    /// Returns `true` when the list holds `node`.
    pub(super) fn contains(&self, node: N) -> bool {
        self.position(node).is_some()
    }

    /// Records the current length as a marker.
    pub(super) fn push_marker(&mut self) {
        self.markers.push(self.entries.len());
    }

    /// Returns the length of the list at the last marker, or zero.
    ///
    /// Entries before that length belong to an outer cell, caption or table,
    /// so reconstruction leaves them alone.
    pub(super) fn last_marker(&self) -> usize {
        self.markers.last().copied().unwrap_or(0)
    }

    /// Drops every entry that came after the last marker.
    pub(super) fn clear_to_marker(&mut self) {
        if let Some(length) = self.markers.pop() {
            self.entries.truncate(length);
        }
    }
}

impl<S: TreeSink> TreeBuilder<'_, S> {
    /// Adds an open formatting element to the list.
    ///
    /// The list keeps at most three entries with the same name and attributes:
    /// the earliest of them is dropped, so a long run of one formatting element
    /// does not grow the list without limit.
    pub(super) fn push_formatting(&mut self, node: S::Node) {
        if let Some(earliest) = self.earliest_duplicate(node) {
            self.active.remove(earliest);
        }
        let attributes = self.attributes_of(node);
        self.active.push(node, attributes);
    }

    /// Returns the earliest entry that matches `node`, when three entries do.
    ///
    /// Only entries after the last marker count, so a cell, a caption or a
    /// template keeps its own entries out of the comparison.
    fn earliest_duplicate(&self, node: S::Node) -> Option<S::Node> {
        let attributes = owned(self.attributes_of(node));
        let name = self.element_name(node)?.to_owned();
        let mut matching = Vec::new();
        for index in self.active.last_marker()..self.active.len() {
            let Some(candidate) = self.active.get(index) else {
                break;
            };
            if self.element_name(candidate) != Some(name.as_ref()) {
                continue;
            }
            let mut other = self
                .active
                .attributes_at(index)
                .unwrap_or_default()
                .to_vec();
            other.sort_unstable();
            let mut expected = attributes.clone();
            expected.sort_unstable();
            if other == expected {
                matching.push(candidate);
            }
        }
        if matching.len() < 3 {
            return None;
        }
        matching.first().copied()
    }

    /// Returns the index of the last active formatting element named `name`.
    ///
    /// The search stops at the last marker: entries before it belong to an
    /// outer cell, caption or template and are not matched.
    pub(super) fn last_formatting_index(&self, name: &str) -> Option<usize> {
        (self.active.last_marker()..self.active.len())
            .rev()
            .find(|&index| {
                self.active
                    .get(index)
                    .is_some_and(|node| self.element_name(node) == Some(name))
            })
    }

    /// Returns the index of the last active formatting element named `name`,
    /// across every marker.
    ///
    /// The adoption agency algorithm matches an element that an outer cell,
    /// caption or table put below a marker, because a marker only stops the
    /// reconstruction of formatting elements.
    pub(super) fn last_formatting_index_across_markers(&self, name: &str) -> Option<usize> {
        (0..self.active.len()).rev().find(|&index| {
            self.active
                .get(index)
                .is_some_and(|node| self.element_name(node) == Some(name))
        })
    }

    /// Returns the last active formatting element named `name`.
    pub(super) fn last_formatting_element(&self, name: &str) -> Option<S::Node> {
        self.last_formatting_index(name)
            .and_then(|index| self.active.get(index))
    }

    /// Rebuilds the formatting elements that left the open element stack.
    ///
    /// The walk starts at the last entry and stops at the first element that is
    /// still open. Every entry after that point is replaced by a fresh element
    /// with the same name and attributes, attached to the current node.
    pub(super) fn reconstruct_formatting(&mut self) {
        let mut index = if let Some(index) = self.reconstruct_resume.take() {
            index
        } else {
            // Entries at or before the last marker belong to an outer cell, caption
            // or template, so they are not reconstructed here.
            let floor = self.active.last_marker();
            let Some(last) = self.active.len().checked_sub(1) else {
                return;
            };
            if last < floor {
                return;
            }
            let Some(node) = self.active.get(last) else {
                return;
            };
            if self.on_stack(node) {
                return;
            }

            let mut index = last;
            while index > floor {
                index -= 1;
                if self
                    .active
                    .get(index)
                    .is_some_and(|node| self.on_stack(node))
                {
                    index += 1;
                    break;
                }
            }
            index
        };

        while let Some(node) = self.active.get(index) {
            let Some(name) = self.element_name(node).map(str::to_owned) else {
                break;
            };
            // The clone keeps the attributes of the token that created the
            // entry, not the attributes that the element has now.
            let Some(attributes) = self.active.attributes_at(index).map(owned_slice) else {
                break;
            };
            let element = self.append_element(&name, attributes);
            self.active.set(index, element);
            if self.sink.stream_halted() {
                break;
            }
            index += 1;
            if self.sink.stream_checkpoint() {
                self.reconstruct_resume = Some(index);
                self.stream_paused = true;
                return;
            }
        }
    }
}
