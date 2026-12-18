//! Start tag helpers of the body mode.

use super::super::TreeBuilder;
use crate::sink::Namespace;
use crate::sink::TreeSink;
use crate::token::Attributes;

impl<S: TreeSink> TreeBuilder<'_, S> {
    /// Returns `true` when the current element drops a newline that starts its
    /// content.
    ///
    /// A `pre` or `listing` element ignores one newline directly after its
    /// start tag. While its content has no children, the next character token
    /// is the one that the rule applies to.
    pub(super) fn drops_leading_newline(&self) -> bool {
        self.current_namespace() == Namespace::Html
            && matches!(self.current_name(), Some("pre" | "listing"))
            && self.sink.children(self.current()).is_empty()
    }

    /// Inserts a formatting element and records it for reconstruction.
    ///
    /// A second `a` closes the first one, and a nested `nobr` closes the outer
    /// one, as the specification requires.
    pub(super) fn start_formatting(&mut self, name: &str, attributes: Attributes<'_>) {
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
}
