//! The template insertion mode and template contents.
//!
//! A `template` element owns a contents node. Its children go into that node,
//! not into the element itself, and the tree dump shows it as `content`.
//! The mode for the contents is not fixed: the first token picks it, so table
//! markup inside a template keeps the table rules and its rows stay in the
//! contents node.
//!
//! A template also changes where fostered content goes. Content that is
//! fostered out of a table part goes into the contents node of the nearest
//! template when that template sits inside the table.

use super::TreeSink;
use super::{Mode, TreeBuilder};
use crate::sink::Namespace;
use crate::token::Token;

use crate::token::Attributes;

impl<S: TreeSink> TreeBuilder<'_, S> {
    /// Inserts a template element and its contents node.
    ///
    /// A template content is never a frameset, so the frameset-ok flag is
    /// cleared, as the specification requires.
    pub(super) fn start_template(&mut self, attributes: Attributes<'_>) {
        self.frameset_ok = false;
        let template = self.append_element("template", attributes);
        let namespace = self.sink.template_content_namespace(template);
        let contents = self.sink.create_contents();
        self.sink.set_template_namespace(contents, namespace);
        self.attach(template, contents);
        self.open.push(contents);
        self.push_marker();
        // HTML template content picks its mode from the first token. Foreign
        // template content uses the body rules of its namespace.
        let mode = if namespace == Namespace::Html {
            Mode::InTemplate
        } else {
            Mode::InBody
        };
        self.template_modes.push(mode);
        self.mode = mode;
    }

    /// Closes the nearest open template element and its contents node.
    ///
    /// The search skips the scope check, because an open table, cell or
    /// `object` above the template ends a scope but does not hide it. A foreign
    /// element that happens to be named `template` is not this template.
    pub(super) fn end_template(&mut self) {
        if !self.has_open_template() {
            return;
        }
        let found = self
            .open
            .iter()
            .rposition(|&node| self.element_name(node) == Some("template"));
        if let Some(position) = found {
            let template = self.open[position];
            self.sink.stream_finish_template(template);
            self.open.truncate(position);
        }
        self.clear_to_marker();
        self.template_modes.pop();
        self.reset_insertion_mode();
    }

    /// The template content mode: the next token picks the mode for the content.
    pub(super) fn process_in_template(&mut self, token: Token) {
        match token {
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => match name.as_ref() {
                "base" | "basefont" | "bgsound" | "link" | "meta" | "noframes" | "script"
                | "style" | "template" | "title" => self.process_in_head(Token::StartTag {
                    name,
                    attributes,
                    self_closing,
                }),
                "caption" | "colgroup" | "tbody" | "tfoot" | "thead" => {
                    self.switch_template_mode(Mode::InTable);
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    });
                }
                "col" => {
                    self.switch_template_mode(Mode::InColumnGroup);
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    });
                }
                "tr" => {
                    self.switch_template_mode(Mode::InTableBody);
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    });
                }
                "td" | "th" => {
                    self.switch_template_mode(Mode::InRow);
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    });
                }
                _ => {
                    self.switch_template_mode(Mode::InBody);
                    self.process(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    });
                }
            },
            Token::EndTag { name } => {
                if name == "template" {
                    self.end_template();
                }
            }
            Token::Eof => {
                if self.named_in_scope("template") {
                    self.end_template();
                    self.process(Token::Eof);
                }
            }
            Token::Text(text) => {
                let raw_text = self.current_name().is_some_and(|name| {
                    matches!(
                        name,
                        "script"
                            | "style"
                            | "title"
                            | "textarea"
                            | "xmp"
                            | "iframe"
                            | "noembed"
                            | "noframes"
                            | "plaintext"
                    )
                });
                if raw_text
                    || text
                        .chars()
                        .all(|character| matches!(character, '\t' | '\n' | '\x0c' | '\r' | ' '))
                {
                    self.process_in_body(Token::Text(text));
                } else {
                    self.switch_template_mode(Mode::InBody);
                    self.process(Token::Text(text));
                }
            }
            other => self.process_in_body(other),
        }
    }

    /// Replaces the mode that belongs to the current template element.
    fn switch_template_mode(&mut self, mode: Mode) {
        if let Some(last) = self.template_modes.last_mut() {
            *last = mode;
        }
        self.mode = mode;
    }

    /// Returns `true` when a template element is on the stack of open elements.
    pub(super) fn has_open_template(&self) -> bool {
        self.open
            .iter()
            .any(|&node| self.element_name(node) == Some("template"))
    }

    /// Returns the contents node of `template`.
    fn template_contents(&self, template: S::Node) -> Option<S::Node> {
        self.sink
            .children(template)
            .into_iter()
            .find(|&child| self.sink.is_contents(child))
    }

    /// Returns where fostered content goes, seen from `target`.
    ///
    /// The nearest template below `target` takes the content when no table sits
    /// between them, so a row inside a template keeps what it fosters. When a
    /// table is nearer, the content goes before that table, in the parent of the
    /// table. `None` means there is neither a template nor a table to hold the
    /// content.
    pub(super) fn foster_target_for(&self, target: S::Node) -> Option<(S::Node, Option<S::Node>)> {
        let start = self.stack_index(target)?;
        let nearest = |name: &str| {
            (0..=start)
                .rev()
                .find(|&index| self.element_name(self.open[index]) == Some(name))
        };
        let template = nearest("template");
        let table = nearest("table");
        if let Some(template) = template {
            if table.is_none_or(|table| template > table) {
                let contents = self.template_contents(self.open[template])?;
                return Some((contents, None));
            }
        }
        let table = table?;
        let table_node = self.open[table];
        let parent = self.sink.parent(table_node);
        // A fragment's table can be the context clone, whose only parent is the
        // discarded `html` root, so the content goes to the start of the
        // fragment instead, which is what an `innerHTML` setter produces.
        match parent {
            Some(parent) if self.fragment.is_none() || Some(parent) != self.html => {
                Some((parent, Some(table_node)))
            }
            _ => {
                let fragment = self.fragment?;
                let first = self.sink.children(fragment).first().copied();
                Some((fragment, first))
            }
        }
    }
}
