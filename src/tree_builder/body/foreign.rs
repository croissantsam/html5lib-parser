//! Foreign content in the body mode: breakout tags, foreign end tags and
//! foreign element insertion.

use std::borrow::Cow;

use super::super::TreeBuilder;
use super::super::foreign::{
    adjusted_attribute, foreign_attribute, is_breakout, is_svg_switch, svg_name,
};
use crate::sink::Namespace;
use crate::sink::TreeSink;
use crate::token::{Attributes, Token};

impl<S: TreeSink> TreeBuilder<'_, S> {
    /// Handles a token whose adjusted current node is a foreign element.
    ///
    /// Returns `None` when the token belongs to the foreign content or is
    /// dropped, and the token again when it leaves the foreign content: a
    /// breakout start tag, `</p>` or `</br>`.
    pub(crate) fn foreign_token<'t>(&mut self, token: Token<'t>) -> Option<Token<'t>> {
        // A document holds one doctype, so a later doctype token is dropped.
        // The initial mode creates the implied `html` lazily, so it cannot use
        // that element to tell the first doctype from a later one.
        if matches!(token, Token::Doctype { .. }) && self.document_has_doctype() {
            return None;
        }
        // A CDATA section is text when the adjusted current node is not an HTML
        // element, even at an HTML integration point, because the tokenizer's
        // decision uses the same rule. Everywhere else it is a bogus comment,
        // as the tokenizer would make for `<!` that is not a comment.
        let token = match token {
            Token::Comment(text) => match text.strip_prefix('\0') {
                Some(data) => {
                    if self.current_namespace() == Namespace::Html {
                        Token::Comment(format!("[CDATA[{data}]]"))
                    } else {
                        Token::Text(Cow::Owned(data.to_owned()))
                    }
                }
                None => Token::Comment(text),
            },
            other => other,
        };
        if !self.takes_foreign_token(&token) {
            return Some(token);
        }
        match token {
            Token::Text(text) => {
                // In foreign content a NUL becomes U+FFFD, and only a
                // character that is neither NUL nor whitespace makes the
                // document unsuitable for a frameset.
                if text
                    .chars()
                    .any(|character| character != '\0' && !character.is_ascii_whitespace())
                {
                    self.frameset_ok = false;
                }
                let text = if text.contains('\0') {
                    Cow::Owned(text.replace('\0', "\u{fffd}"))
                } else {
                    text
                };
                if !text.is_empty() {
                    self.append_text(&text);
                }
                None
            }
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => {
                if is_breakout(&name, &attributes) {
                    if self.in_foreign_template() {
                        return None;
                    }
                    self.pop_foreign();
                    Some(Token::StartTag {
                        name,
                        attributes,
                        self_closing,
                    })
                } else if is_svg_switch(
                    self.current_namespace(),
                    self.current_name().unwrap_or_default(),
                    &name,
                ) {
                    self.push_foreign(Namespace::Svg, "svg", attributes, self_closing);
                    None
                } else {
                    let namespace = self.current_namespace();
                    self.push_foreign(namespace, &name, attributes, self_closing);
                    None
                }
            }
            Token::EndTag { name } if matches!(name.as_ref(), "p" | "br") => {
                if self.in_foreign_template() {
                    return None;
                }
                self.pop_foreign();
                Some(Token::EndTag { name })
            }
            // A template end tag closes the HTML template, together with the
            // foreign elements above it, so it keeps its body rules.
            Token::EndTag { name } if name == "template" => Some(Token::EndTag { name }),
            Token::EndTag { name } => self.foreign_end_tag(&name),
            other => Some(other),
        }
    }

    /// Handles an end tag in foreign content.
    ///
    /// The walk pops the element that the tag names. When it reaches an HTML
    /// element first, the HTML rules of the current mode take the token, so a
    /// special element above the target ignores it.
    pub(super) fn foreign_end_tag(&mut self, name: &str) -> Option<Token<'static>> {
        let mut index = self.open.len();
        while index > 1 {
            let node = self.open[index - 1];
            if self.sink.is_contents(node) {
                return None;
            }
            if self
                .sink
                .element_name(node)
                .is_some_and(|element| element.eq_ignore_ascii_case(name))
            {
                self.open.truncate(index - 1);
                return None;
            }
            index -= 1;
            if self.sink.is_contents(self.open[index - 1]) {
                return None;
            }
            // The previous entry takes over the walk, unless it belongs to
            // HTML: then the body rules close it.
            if self.element_name(self.open[index - 1]).is_some() {
                return Some(Token::EndTag {
                    name: Cow::Owned(name.to_owned()),
                });
            }
        }
        None
    }

    /// Returns `true` when the document root already holds a doctype.
    pub(crate) fn document_has_doctype(&self) -> bool {
        let root = self.sink.root();
        self.sink
            .children(root)
            .into_iter()
            .any(|child| self.sink.is_doctype(child))
    }

    /// Inserts an SVG or MathML element, with its adjusted name and attributes.
    pub(super) fn push_foreign(
        &mut self,
        namespace: Namespace,
        name: &str,
        attributes: Attributes<'_>,
        self_closing: bool,
    ) {
        let name = if namespace == Namespace::Svg {
            svg_name(name)
        } else {
            name
        };
        let element = self.sink.create_element(namespace, name);
        for (key, value) in attributes {
            let key = adjusted_attribute(namespace, key.as_ref());
            let applied = match foreign_attribute(key) {
                Some((prefix, local)) => {
                    self.sink
                        .set_attribute(element, Some(prefix), local, &value)
                }
                None => self.sink.set_attribute(element, None, key, &value),
            };
            assert!(applied, "tokenizer produces valid attribute names");
        }
        // A foreign element inside a table uses the same insertion location
        // as any other fostered node.
        self.attach_open(element);
        if !self_closing {
            self.open.push(element);
        }
        // An SVG `script` element is a script element too: its text runs when
        // the parser reaches its end tag.
        if !self_closing && namespace == Namespace::Svg && name == "script" {
            self.start_script(element);
        }
    }
}
