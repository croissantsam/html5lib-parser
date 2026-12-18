//! Element creation and stack helpers of the tree builder.

use super::{Mode, TreeBuilder, foreign};
use crate::sink::{Namespace, TreeSink};

impl<'a, S: TreeSink> TreeBuilder<'a, S> {
    pub(super) fn ensure_html(&mut self) -> S::Node {
        if let Some(html) = self.html {
            return html;
        }
        let html = self.sink.create_element(Namespace::Html, "html");
        let root = self.sink.root();
        self.attach(root, html);
        self.html = Some(html);
        if self.open.is_empty() {
            self.open.push(html);
        }
        html
    }

    pub(super) fn ensure_head(&mut self) -> S::Node {
        if let Some(head) = self.head {
            return head;
        }
        let html = self.ensure_html();
        let head = self.sink.create_element(Namespace::Html, "head");
        self.attach(html, head);
        self.head = Some(head);
        head
    }

    pub(super) fn ensure_body(&mut self) -> S::Node {
        if let Some(body) = self.body {
            return body;
        }
        let html = self.ensure_html();
        let body = self.sink.create_element(Namespace::Html, "body");
        self.attach(html, body);
        self.body = Some(body);
        body
    }

    pub(super) fn open_head(&mut self) {
        let html = self.ensure_html();
        let head = self.ensure_head();
        self.open = vec![html, head];
        self.mode = Mode::InHead;
    }

    /// Picks the mode that matches the current open element.
    pub(super) fn reset_insertion_mode(&mut self) {
        self.mode_reset += 1;
        for (index, &node) in self.open.iter().rev().enumerate() {
            // `last` marks the first node of the stack, the bottom of it.
            let last = index + 1 == self.open.len();
            if self.sink.is_contents(node) {
                // A template contents node holds the node the modes belong to.
                self.mode = self.template_modes.last().copied().unwrap_or(Mode::InBody);
                return;
            }
            let Some(name) = self.element_name(node).map(str::to_owned) else {
                // A foreign element does not pick an insertion mode.
                continue;
            };
            self.mode = match name.as_ref() {
                "td" | "th" if !last => Mode::InCell,
                "tr" => Mode::InRow,
                "tbody" | "thead" | "tfoot" => Mode::InTableBody,
                "caption" => Mode::InCaption,
                "select" => self.select_mode(),
                "colgroup" => Mode::InColumnGroup,
                "table" => Mode::InTable,
                "template" => self.template_modes.last().copied().unwrap_or(Mode::InBody),
                "head" if !last => Mode::InHead,
                "body" => Mode::InBody,
                "html" => match self.head {
                    Some(_) => Mode::AfterHead,
                    None => Mode::BeforeHead,
                },
                "frameset" => Mode::InFrameset,
                _ => continue,
            };
            return;
        }
        self.mode = Mode::InBody;
    }

    pub(super) fn leave_head(&mut self) {
        self.open.truncate(1);
        self.mode = Mode::AfterHead;
    }

    pub(super) fn enter_body(&mut self) {
        let html = self.ensure_html();
        self.ensure_head();
        let body = self.ensure_body();
        self.open = vec![html, body];
        self.mode = Mode::InBody;
        // An implied body makes the document suitable for frames again, so a
        // template in the head does not rule out a frameset.
        self.frameset_ok = true;
    }

    pub(super) fn current(&self) -> S::Node {
        *self.open.last().expect("open element stack is never empty")
    }

    /// Pops the current open element, but never the last one.
    ///
    /// A fragment's stack bottom is the context clone, so a mode that pops the
    /// current node must keep that clone in place.
    pub(super) fn pop_open(&mut self) {
        if self.open.len() > 1 {
            self.open.pop();
        }
    }

    /// Returns the HTML element name of `node`.
    ///
    /// A foreign element has no HTML name: it is not an HTML scope boundary, a
    /// table part or an implied end tag, so the scope checks skip it.
    pub(super) fn element_name(&self, node: S::Node) -> Option<&str> {
        if self.sink.element_namespace(node)? != Namespace::Html {
            return None;
        }
        self.sink.element_name(node)
    }

    /// Returns the element name of `node`, in any namespace.
    pub(super) fn any_name(&self, node: S::Node) -> Option<&str> {
        self.sink.element_name(node)
    }

    /// Returns the name of the current open element, in any namespace.
    pub(super) fn current_name(&self) -> Option<&str> {
        self.any_name(self.current())
    }

    /// Returns `true` when children of `node` are HTML again, because `node` is
    /// a foreign integration point.
    pub(super) fn is_integration_point(&self, node: S::Node) -> bool {
        let Some(namespace) = self.sink.element_namespace(node) else {
            return false;
        };
        let Some(name) = self.sink.element_name(node) else {
            return false;
        };
        foreign::is_integration_point(namespace, name, self.sink.attribute(node, "encoding"))
    }

    /// Returns `true` when children of the current element are HTML again.
    pub(super) fn current_is_integration_point(&self) -> bool {
        self.is_integration_point(self.current())
    }

    pub(super) fn on_stack(&self, node: S::Node) -> bool {
        self.open.contains(&node)
    }

    pub(super) fn stack_index(&self, node: S::Node) -> Option<usize> {
        self.open.iter().position(|&candidate| candidate == node)
    }

    pub(super) fn remove_from_stack(&mut self, node: S::Node) {
        self.open.retain(|&candidate| candidate != node);
    }
}
