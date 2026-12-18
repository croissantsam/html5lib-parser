//! Scope queries and implied end tags of the tree builder.

use super::rules::is_scope_boundary;
use super::{TreeBuilder, foreign, rules};
use crate::sink::{Namespace, TreeSink};
use crate::token::Token;

impl<'a, S: TreeSink> TreeBuilder<'a, S> {
    /// Returns `true` when `node` is in scope: no scope boundary sits above it.
    pub(super) fn in_scope(&self, node: S::Node) -> bool {
        for &candidate in self.open.iter().rev() {
            if candidate == node {
                return true;
            }
            if self.scope_boundary(candidate) {
                return false;
            }
        }
        false
    }

    /// Returns `true` when the open `p` element is in button scope.
    ///
    /// Button scope is the default scope with `button` as an extra boundary, so
    /// a `button` above the `p` keeps it out of scope.
    pub(super) fn paragraph_in_button_scope(&self) -> bool {
        for &candidate in self.open.iter().rev() {
            if self.element_name(candidate) == Some("p") {
                return true;
            }
            if self.element_name(candidate) == Some("button") || self.scope_boundary(candidate) {
                return false;
            }
        }
        false
    }

    /// Returns `true` when `node` ends an element scope.
    ///
    /// Besides the HTML special elements, the scope lists name the foreign
    /// elements that are integration points, plus MathML `annotation-xml`.
    pub(super) fn scope_boundary(&self, node: S::Node) -> bool {
        let Some(namespace) = self.sink.element_namespace(node) else {
            return false;
        };
        let Some(name) = self.sink.element_name(node) else {
            return false;
        };
        if namespace == Namespace::Html {
            return is_scope_boundary(name);
        }
        self.is_integration_point(node)
            || (namespace == Namespace::MathMl && name == "annotation-xml")
    }

    /// Returns the namespace of the current element.
    ///
    /// An empty stack counts as HTML, because the implied `html` element is
    /// created by the first token.
    pub(super) fn current_namespace(&self) -> Namespace {
        self.open
            .last()
            .and_then(|&node| {
                self.sink
                    .template_namespace(node)
                    .or_else(|| self.sink.element_namespace(node))
            })
            .unwrap_or(Namespace::Html)
    }

    /// Returns `true` when a foreign template contents boundary is nearer than
    /// any HTML integration point, so an HTML breakout tag is ignored.
    pub(super) fn in_foreign_template(&self) -> bool {
        for &node in self.open.iter().rev() {
            if let Some(namespace) = self.sink.template_namespace(node) {
                return namespace != Namespace::Html;
            }
            if let Some(namespace) = self.sink.element_namespace(node) {
                if namespace == Namespace::Html {
                    return false;
                }
                if self.is_integration_point(node) {
                    return false;
                }
            }
        }
        false
    }

    /// Returns `true` when the foreign content rules take `token`.
    ///
    /// The children of an integration point are HTML again, so a start tag or a
    /// character token there runs in the current insertion mode. An end tag
    /// still uses the foreign rules, because it closes the foreign element that
    /// holds its text.
    pub(super) fn takes_foreign_token(&self, token: &Token) -> bool {
        if self.open.is_empty() {
            return false;
        }
        self.current_namespace() != Namespace::Html
            && (!self.current_is_integration_point() || matches!(token, Token::EndTag { .. }))
    }

    /// Returns `true` when `node` is in the specification's special category.
    ///
    /// The category holds HTML elements by name, plus the foreign elements in
    /// `foreign::is_special`.
    pub(super) fn is_special_node(&self, node: S::Node) -> bool {
        let Some(namespace) = self.sink.element_namespace(node) else {
            return false;
        };
        let Some(name) = self.sink.element_name(node) else {
            return false;
        };
        match namespace {
            Namespace::Html => rules::is_special(name),
            _ => foreign::is_special(namespace, name),
        }
    }

    /// Closes the open foreign elements of a breakout.
    ///
    /// The walk stops at an HTML element or at an integration point, because the
    /// children of an integration point are HTML again: the breakout tag is then
    /// inserted inside it.
    pub(super) fn pop_foreign(&mut self) {
        while self.open.len() > 1 {
            if self.current_namespace() == Namespace::Html
                || self.current_is_integration_point()
                || self
                    .open
                    .last()
                    .is_some_and(|&node| self.sink.template_namespace(node).is_some())
            {
                break;
            }
            self.open.pop();
        }
    }

    /// Returns `true` when an open element named `name` is in scope.
    pub(super) fn named_in_scope(&self, name: &str) -> bool {
        for &candidate in self.open.iter().rev() {
            if self.element_name(candidate) == Some(name) {
                return true;
            }
            if self.scope_boundary(candidate) {
                return false;
            }
        }
        false
    }

    /// Pops the elements that an implied end tag closes.
    ///
    /// The walk stops at the first element that is not in that set, and at an
    /// element named `except` when one is given.
    pub(super) fn close_implied_end_tags(&mut self, except: Option<&str>) {
        while self.open.len() > 1 {
            let Some(&top) = self.open.last() else {
                break;
            };
            let Some(name) = self.element_name(top).map(str::to_owned) else {
                break;
            };
            if !rules::is_implied_end(&name) || except == Some(name.as_ref()) {
                break;
            }
            self.open.pop();
        }
    }
}
