//! Fragment parsing and the context element.
//!
//! A fragment has no `html`, `head` or `body` of its own: its children are the
//! nodes that an `innerHTML` setter would insert into the context element. The
//! builder therefore attaches a context clone, parses into it, and the finished
//! document holds the clone's children directly.

use std::borrow::Cow;

use super::TreeSink;
use super::{Mode, ParseOptions, TreeBuilder};
use crate::sink::Namespace;
use crate::token::Token;
use crate::tokenizer::Tokenizer;

/// Parses `input` as the content of the context element `context`, into
/// `sink`.
///
/// `context` is a tag name such as `div`, or a foreign element in the html5lib
/// form `svg path` or `math mi`. The returned sink holds the fragment children
/// directly under its root, because a fragment has no document structure of its
/// own.
///
/// A raw text context element (`title`, `textarea`, `style`, `script`, `xmp`,
/// `iframe`, `noembed`, `noframes`, `plaintext`, or `noscript` with scripting
/// on) keeps the whole input as text: a fragment has no appropriate end tag, so
/// `</title>` and `</script>` do not close it.
pub fn parse_fragment_into<S: TreeSink>(
    sink: S,
    input: &str,
    context: &str,
    options: ParseOptions,
) -> S {
    let (namespace, name, encoding) = split_context(context);
    let mut builder = TreeBuilder::new(sink, options, None);
    builder.setup_fragment(namespace, &name, encoding.as_deref());

    let raw = raw_context_text(input, namespace, &name, options.scripting);
    match raw {
        Some(text) => {
            if !text.is_empty() {
                builder.process(Token::Text(Cow::Owned(text)));
            }
        }
        None => {
            let mut tokenizer = Tokenizer::with_scripting(input, options.scripting);
            builder.drive(&mut tokenizer);
        }
    }
    builder.process(Token::Eof);
    builder.finish_fragment()
}

/// Splits an html5lib context name into its namespace and local name.
///
/// A MathML `annotation-xml` context may carry a third part with its encoding,
/// so the context clone is an HTML integration point when it has one.
fn split_context(context: &str) -> (Namespace, String, Option<String>) {
    let mut parts = context.split_whitespace();
    let first = parts.next().unwrap_or_default();
    let encoding = parts.next().map(str::to_owned);
    let third = parts.next().map(str::to_owned);
    let encoding = if first == "math" && encoding.as_deref() == Some("annotation-xml") {
        third
    } else {
        None
    };
    let name = if first == "svg" || first == "math" {
        context
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    } else if first.is_empty() {
        "div".to_owned()
    } else {
        first.to_owned()
    };
    let namespace = match first {
        "svg" => Namespace::Svg,
        "math" => Namespace::MathMl,
        _ => Namespace::Html,
    };
    (namespace, name, encoding)
}

/// Returns the whole input as text for a context that is a raw text element.
///
/// The flag in the result is `true` when the content is RCDATA, which decodes
/// character references. A foreign context such as `svg title` is not a raw
/// text element: its children are parsed as markup.
fn raw_context_text(
    input: &str,
    namespace: Namespace,
    name: &str,
    scripting: bool,
) -> Option<String> {
    if namespace != Namespace::Html {
        return None;
    }
    let decode = match name {
        "title" | "textarea" => true,
        "style" | "script" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext" => false,
        "noscript" if scripting => false,
        _ => return None,
    };
    let text = input.replace('\0', "\u{fffd}");
    if decode {
        Some(crate::character_references::decode_character_references(&text).into_owned())
    } else {
        Some(text)
    }
}

impl<S: TreeSink> TreeBuilder<'_, S> {
    /// Sets up a fragment parse whose context element is a live node.
    ///
    /// The caller inserts the parsed children through its own sink, so the
    /// builder never creates or moves a context clone.
    pub(super) fn setup_stream_fragment(
        &mut self,
        namespace: Namespace,
        name: &str,
        context: S::Node,
        contents: Option<S::Node>,
    ) {
        self.pause_scripts = true;
        self.external_fragment = true;
        let html = if namespace == Namespace::Html && name == "html" {
            context
        } else {
            self.sink.create_element(Namespace::Html, "html")
        };
        self.html = Some(html);
        self.fragment = Some(context);
        if namespace == Namespace::Html && name == "template" {
            let contents = contents.unwrap_or_else(|| self.sink.create_contents());
            self.open.push(context);
            self.open.push(contents);
            self.template_modes.push(Mode::InTemplate);
            self.fragment_contents = Some(contents);
            self.mode = Mode::InTemplate;
            return;
        }
        self.open.push(context);
        self.mode = fragment_mode(namespace, name);
    }

    /// Creates the `html` root and the context clone, and picks the mode.
    fn setup_fragment(&mut self, namespace: Namespace, name: &str, encoding: Option<&str>) {
        let root = self.sink.create_element(Namespace::Html, "html");
        self.attach(self.sink.root(), root);
        self.html = Some(root);
        // An `html` context is the root itself; every other context gets a
        // clone below it, which the finished document does not keep.
        let clone = if namespace == Namespace::Html && name == "html" {
            root
        } else {
            let element = self.sink.create_element(namespace, name);
            if let Some(encoding) = encoding {
                assert!(self.sink.set_attribute(element, None, "encoding", encoding));
            }
            self.attach(root, element);
            element
        };
        self.open.push(clone);
        self.fragment = Some(clone);
        // A `template` context keeps its children in a contents node, as a
        // template in a document does, and the first token picks the mode of
        // that content: `<td>` starts the row rules, as the html5lib cases
        // expect.
        if namespace == Namespace::Html && name == "template" {
            let contents = self.sink.create_contents();
            self.attach(clone, contents);
            self.open.push(contents);
            self.template_modes.push(Mode::InTemplate);
            self.fragment_contents = Some(contents);
            self.mode = Mode::InTemplate;
            return;
        }
        self.mode = fragment_mode(namespace, name);
    }

    /// Returns the sink, whose root holds the fragment children.
    fn finish_fragment(mut self) -> S {
        self.finish_selected_contents();
        let root = self.sink.root();
        let holder = self.fragment_contents.or(self.fragment);
        let Some(clone) = holder else {
            return self.sink;
        };
        for child in self.sink.children(clone) {
            assert!(
                self.sink.remove_child(clone, child),
                "fragment children are attached to the context clone"
            );
            assert!(
                self.sink.append_child(root, child),
                "a removed fragment child attaches to the document"
            );
        }
        if let Some(html) = self.html {
            let _ = self.sink.remove_child(root, html);
        }
        self.sink
    }
}

/// Returns the insertion mode for a fragment context element.
///
/// The context clone is the last node of the stack of open elements, so a
/// `td` or `head` context starts in the body mode, as the reset rule says.
fn fragment_mode(namespace: Namespace, name: &str) -> Mode {
    if namespace != Namespace::Html {
        return Mode::InBody;
    }
    match name {
        "tr" => Mode::InRow,
        "tbody" | "thead" | "tfoot" => Mode::InTableBody,
        "caption" => Mode::InCaption,
        "colgroup" => Mode::InColumnGroup,
        "select" => Mode::InSelect,
        "table" => Mode::InTable,
        "frameset" => Mode::InFrameset,
        "html" => Mode::BeforeHead,
        _ => Mode::InBody,
    }
}
