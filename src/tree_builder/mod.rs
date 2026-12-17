//! Tree construction for the supported HTML subset.
//!
//! [`parse_document`] drives the tokenizer and sends every token to the active
//! insertion mode. The mode handlers live in [`modes`] and [`body`]; element
//! classification lives in [`rules`]; formatting recovery lives in
//! [`formatting`] and [`adoption`]. This module owns the open element stack,
//! the list of active formatting elements, the document and the implied `html`,
//! `head` and `body` elements.

mod adoption;
mod after_body;
mod body;
mod foreign;
mod formatting;
mod fragment;
mod frameset;
mod modes;
mod rules;
mod select;
mod stream;
mod table;
mod template;

use std::borrow::Cow;

use crate::sink::{Namespace, TreeSink};
use crate::token::{Attributes, Token};
use crate::tokenizer::Tokenizer;
use formatting::ActiveFormatting;
pub use fragment::parse_fragment_into;
use rules::is_scope_boundary;
pub use stream::{FragmentContext, FragmentStream, StreamEvent};

/// Settings for one parse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParseOptions {
    /// Scripting is enabled.
    ///
    /// With scripting on, a `noscript` element holds raw text instead of
    /// markup. With scripting off, its children are parsed as markup.
    pub scripting: bool,
    /// The context document is in quirks mode.
    pub quirks: bool,
}

/// Runs one script while the tree builder works.
///
/// The parser never runs a script itself: it calls the hook that the caller
/// supplies when it reaches the end tag of a `script` element. The hook gets
/// the document and the script text, and returns the text that the script
/// wrote with `document.write`. The parser then tokenizes that text where the
/// script ended, so the tree shows it in that place.
///
/// The hook is a separate argument, not a field of [`ParseOptions`], because
/// the parser owns the document: a borrow of it cannot sit in a `Copy` value.
pub trait ScriptRunner<S: TreeSink> {
    /// Runs `source` against `sink` and returns the written text.
    fn run_script(&mut self, sink: &mut S, source: &str) -> Option<String>;
}

impl<S: TreeSink, F> ScriptRunner<S> for F
where
    F: FnMut(&mut S, &str) -> Option<String>,
{
    fn run_script(&mut self, sink: &mut S, source: &str) -> Option<String> {
        self(sink, source)
    }
}

/// Parses HTML text into `sink`, and returns it.
///
/// The parser starts at [`TreeSink::root`], so the sink must be empty. It runs
/// no script: use [`parse_into_with_scripts`] to run the scripts of the
/// document.
pub fn parse_into<S: TreeSink>(sink: S, input: &str, options: ParseOptions) -> S {
    parse_into_with_runner(sink, input, options, None)
}

/// Parses HTML text into `sink`, and runs its scripts through `runner`.
///
/// The parser calls `runner` at the end tag of a `script` element with the
/// sink and the script text, and tokenizes the text the runner returns
/// (`document.write` output) where the script ended.
pub fn parse_into_with_scripts<S: TreeSink>(
    sink: S,
    input: &str,
    options: ParseOptions,
    runner: &mut dyn ScriptRunner<S>,
) -> S {
    parse_into_with_runner(sink, input, options, Some(runner))
}

fn parse_into_with_runner<S: TreeSink>(
    sink: S,
    input: &str,
    options: ParseOptions,
    scripts: Option<&mut dyn ScriptRunner<S>>,
) -> S {
    let mut builder = TreeBuilder::new(sink, options, scripts);
    let mut tokenizer = Tokenizer::with_scripting(input, options.scripting);
    builder.drive(&mut tokenizer);
    builder.finish()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    BeforeHead,
    InHead,
    InHeadNoscript,
    InTemplate,
    AfterHead,
    InBody,
    InFrameset,
    InTable,
    InTableBody,
    InRow,
    InCell,
    InColumnGroup,
    InCaption,
    InSelect,
    InSelectInTable,
    AfterBody,
    AfterAfterBody,
    AfterFrameset,
    AfterAfterFrameset,
}

/// The open `script` element and the text it holds.
struct ScriptFrame<N> {
    node: N,
    source: String,
}

struct TreeBuilder<'a, S: TreeSink> {
    sink: S,
    open: Vec<S::Node>,
    active: ActiveFormatting<S::Node>,
    html: Option<S::Node>,
    head: Option<S::Node>,
    body: Option<S::Node>,
    mode: Mode,
    frameset_ok: bool,
    frameset: Option<S::Node>,
    quirks: bool,
    foster: bool,
    /// The insertion mode to return to for each open template element.
    template_modes: Vec<Mode>,
    /// The one `form` element of the document, when it has one.
    form: Option<S::Node>,
    /// Whether `noscript` holds raw text instead of markup.
    scripting: bool,
    /// The context clone of a fragment parse.
    fragment: Option<S::Node>,
    /// The contents node a `template` context clone holds its children in.
    fragment_contents: Option<S::Node>,
    /// Counts the mode resets, so a temporary mode can tell that the rules
    /// inside it picked a new mode.
    mode_reset: u32,
    /// Whether the document holds a `selectedcontent` element, so the select
    /// contents are only copied when they can be visible.
    has_selectedcontent: bool,
    /// Runs the script of a `script` element, when the caller supplies one.
    scripts: Option<&'a mut dyn ScriptRunner<S>>,
    /// The open `script` element, which is waiting for its end tag.
    script: Option<ScriptFrame<S::Node>>,
    /// Text that a script wrote, which the tokenizer reads next.
    script_output: String,
    /// The streaming parser stops at each script so the caller can run it.
    pause_scripts: bool,
    /// The script of the last end tag, waiting for the caller to run it.
    deferred_script: Option<ScriptFrame<S::Node>>,
    /// The fragment context is a live element of the caller, not a clone.
    external_fragment: bool,
    /// A streaming token paused before its DOM writes finished.
    stream_paused: bool,
    /// The next entry that streaming formatting reconstruction resumes at.
    reconstruct_resume: Option<usize>,
    /// The token to replay after a streaming pause.
    pending_token: Option<Token<'static>>,
}

impl<'a, S: TreeSink> TreeBuilder<'a, S> {
    fn new(sink: S, options: ParseOptions, scripts: Option<&'a mut dyn ScriptRunner<S>>) -> Self {
        Self {
            sink,
            open: Vec::new(),
            active: ActiveFormatting::default(),
            html: None,
            head: None,
            body: None,
            mode: Mode::BeforeHead,
            frameset_ok: true,
            frameset: None,
            quirks: options.quirks,
            foster: false,
            template_modes: Vec::new(),
            form: None,
            scripting: options.scripting,
            fragment: None,
            fragment_contents: None,
            mode_reset: 0,
            has_selectedcontent: false,
            scripts,
            script: None,
            script_output: String::new(),
            pause_scripts: false,
            deferred_script: None,
            external_fragment: false,
            stream_paused: false,
            reconstruct_resume: None,
            pending_token: None,
        }
    }

    /// Returns the token that a streaming pause left for replay.
    pub(super) fn take_pending_token(&mut self) -> Option<Token<'static>> {
        self.pending_token.take()
    }

    /// Stores the token that a streaming pause left for replay.
    pub(super) fn set_pending_token(&mut self, token: Token<'static>) {
        self.pending_token = Some(token);
    }

    /// Takes the pause flag of the token that just ran.
    pub(super) fn take_stream_paused(&mut self) -> bool {
        std::mem::take(&mut self.stream_paused)
    }

    /// Sends every token of `tokenizer` through the tree builder.
    fn drive(&mut self, tokenizer: &mut Tokenizer<'_>) {
        loop {
            let token = tokenizer.next_token();
            let eof = matches!(token, Token::Eof);
            self.process(token);
            // Raw text belongs to HTML elements only: an `svg` `title` keeps
            // its markup, so the state that the tokenizer set is dropped.
            if self.current_namespace() != Namespace::Html {
                tokenizer.cancel_raw_text();
            }
            // Text that a script wrote is read here, where the script ended,
            // so the tree shows it in that place and not at the end.
            let written = std::mem::take(&mut self.script_output);
            if !written.is_empty() {
                tokenizer.inject(&written);
                continue;
            }
            if eof {
                break;
            }
        }
    }

    fn process(&mut self, token: Token) {
        // A `script` end tag and the end of the input are the points where a
        // script runs: a script that the input never closed still runs.
        let eof = matches!(&token, Token::Eof);
        let runs_script = match &token {
            Token::EndTag { name } => name == "script",
            Token::Eof => true,
            _ => false,
        };
        // A `selectedcontent` element holds a copy of the selected option from
        // the end of its select, so a script after the select sees it.
        let closes_select = matches!(&token, Token::EndTag { name } if name == "select");
        // Foreign content takes its own tokens before any insertion mode runs.
        let Some(token) = self.foreign_token(token) else {
            if runs_script {
                self.note_unclosed_script(eof);
                self.finish_script();
            }
            return;
        };
        match self.mode {
            Mode::BeforeHead => self.process_before_head(token),
            Mode::InHead => self.process_in_head(token),
            Mode::InHeadNoscript => self.process_in_head_noscript(token),
            Mode::InTemplate => self.process_in_template(token),
            Mode::AfterHead => self.process_after_head(token),
            Mode::InBody => self.process_in_body(token),
            Mode::InFrameset => self.process_in_frameset(token),
            Mode::InTable => self.process_in_table(token),
            Mode::InTableBody => self.process_in_table_body(token),
            Mode::InRow => self.process_in_row(token),
            Mode::InCell => self.process_in_cell(token),
            Mode::InColumnGroup => self.process_in_column_group(token),
            Mode::InCaption => self.process_in_caption(token),
            Mode::InSelect => self.process_in_select(token),
            Mode::InSelectInTable => self.process_in_select_in_table(token),
            Mode::AfterBody => self.process_after_body(token),
            Mode::AfterAfterBody => self.process_after_after_body(token),
            Mode::AfterFrameset => self.process_after_frameset(token),
            Mode::AfterAfterFrameset => self.process_after_after_frameset(token),
        }
        if self.stream_paused {
            return;
        }
        if runs_script {
            self.note_unclosed_script(eof);
            self.finish_script();
        }
        if closes_select && self.has_selectedcontent {
            self.finish_selected_contents();
        }
    }

    fn ensure_html(&mut self) -> S::Node {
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

    fn ensure_head(&mut self) -> S::Node {
        if let Some(head) = self.head {
            return head;
        }
        let html = self.ensure_html();
        let head = self.sink.create_element(Namespace::Html, "head");
        self.attach(html, head);
        self.head = Some(head);
        head
    }

    fn ensure_body(&mut self) -> S::Node {
        if let Some(body) = self.body {
            return body;
        }
        let html = self.ensure_html();
        let body = self.sink.create_element(Namespace::Html, "body");
        self.attach(html, body);
        self.body = Some(body);
        body
    }

    fn open_head(&mut self) {
        let html = self.ensure_html();
        let head = self.ensure_head();
        self.open = vec![html, head];
        self.mode = Mode::InHead;
    }

    /// Picks the mode that matches the current open element.
    fn reset_insertion_mode(&mut self) {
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

    fn leave_head(&mut self) {
        self.open.truncate(1);
        self.mode = Mode::AfterHead;
    }

    fn enter_body(&mut self) {
        let html = self.ensure_html();
        self.ensure_head();
        let body = self.ensure_body();
        self.open = vec![html, body];
        self.mode = Mode::InBody;
        // An implied body makes the document suitable for frames again, so a
        // template in the head does not rule out a frameset.
        self.frameset_ok = true;
    }

    fn finish(mut self) -> S {
        self.ensure_html();
        self.ensure_head();
        // A document with a frameset has no body.
        if self.frameset.is_none() {
            self.ensure_body();
        }
        self.finish_selected_contents();
        self.sink
    }

    fn current(&self) -> S::Node {
        *self.open.last().expect("open element stack is never empty")
    }

    /// Pops the current open element, but never the last one.
    ///
    /// A fragment's stack bottom is the context clone, so a mode that pops the
    /// current node must keep that clone in place.
    fn pop_open(&mut self) {
        if self.open.len() > 1 {
            self.open.pop();
        }
    }

    /// Returns the HTML element name of `node`.
    ///
    /// A foreign element has no HTML name: it is not an HTML scope boundary, a
    /// table part or an implied end tag, so the scope checks skip it.
    fn element_name(&self, node: S::Node) -> Option<&str> {
        if self.sink.element_namespace(node)? != Namespace::Html {
            return None;
        }
        self.sink.element_name(node)
    }

    /// Returns the element name of `node`, in any namespace.
    fn any_name(&self, node: S::Node) -> Option<&str> {
        self.sink.element_name(node)
    }

    /// Returns the name of the current open element, in any namespace.
    fn current_name(&self) -> Option<&str> {
        self.any_name(self.current())
    }

    /// Returns `true` when children of `node` are HTML again, because `node` is
    /// a foreign integration point.
    fn is_integration_point(&self, node: S::Node) -> bool {
        let Some(namespace) = self.sink.element_namespace(node) else {
            return false;
        };
        let Some(name) = self.sink.element_name(node) else {
            return false;
        };
        foreign::is_integration_point(namespace, name, self.sink.attribute(node, "encoding"))
    }

    /// Returns `true` when children of the current element are HTML again.
    fn current_is_integration_point(&self) -> bool {
        self.is_integration_point(self.current())
    }

    fn on_stack(&self, node: S::Node) -> bool {
        self.open.contains(&node)
    }

    fn stack_index(&self, node: S::Node) -> Option<usize> {
        self.open.iter().position(|&candidate| candidate == node)
    }

    fn remove_from_stack(&mut self, node: S::Node) {
        self.open.retain(|&candidate| candidate != node);
    }

    /// Returns `true` when `node` is in scope: no scope boundary sits above it.
    fn in_scope(&self, node: S::Node) -> bool {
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
    fn paragraph_in_button_scope(&self) -> bool {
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
    fn scope_boundary(&self, node: S::Node) -> bool {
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
    fn current_namespace(&self) -> Namespace {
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
    fn in_foreign_template(&self) -> bool {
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
    fn takes_foreign_token(&self, token: &Token) -> bool {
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
    fn is_special_node(&self, node: S::Node) -> bool {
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
    fn pop_foreign(&mut self) {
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
    fn named_in_scope(&self, name: &str) -> bool {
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
    fn close_implied_end_tags(&mut self, except: Option<&str>) {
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

    /// Copies the name and attributes of `node` for a replacement element.
    fn attributes_of(&self, node: S::Node) -> Attributes<'static> {
        self.sink
            .attributes(node)
            .into_iter()
            .map(|(_, name, value)| (Cow::Owned(name.to_owned()), Cow::Owned(value.to_owned())))
            .collect()
    }

    fn create_element(&mut self, name: &str, attributes: Attributes<'_>) -> S::Node {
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

    fn apply_attributes(&mut self, node: S::Node, attributes: Attributes<'_>) {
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
    fn merge_attributes(&mut self, node: S::Node, attributes: Attributes<'_>) {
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

    fn append_element(&mut self, name: &str, attributes: Attributes<'_>) -> S::Node {
        let element = self.create_element(name, attributes);
        self.attach_open(element);
        self.open.push(element);
        element
    }

    /// Attaches a node to the current element, or before the open table when
    /// foster parenting is on.
    fn attach_open(&mut self, child: S::Node) {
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
    fn foster_location(&self) -> Option<(S::Node, Option<S::Node>)> {
        // Foster parenting moves content out of a table part only. Inside a
        // block that was already fostered, content belongs to that block.
        if !self.is_table_part(self.current()) {
            return None;
        }
        self.foster_target_for(self.current())
    }

    /// Returns `true` for the elements that hold table content.
    fn is_table_part(&self, node: S::Node) -> bool {
        self.element_name(node)
            .is_some_and(|name| matches!(name, "table" | "tbody" | "tfoot" | "thead" | "tr"))
    }

    /// Returns the innermost open `table` element.
    fn open_table(&self) -> Option<S::Node> {
        self.open
            .iter()
            .rev()
            .copied()
            .find(|&node| self.element_name(node) == Some("table"))
    }

    fn append_text(&mut self, text: &str) {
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
    fn insert_fostered_text(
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
    fn start_script(&mut self, node: S::Node) {
        self.script = Some(ScriptFrame {
            node,
            source: String::new(),
        });
    }

    /// Tells the sink that a script is still open at the end of the input.
    fn note_unclosed_script(&mut self, eof: bool) {
        if !eof {
            return;
        }
        if let Some(frame) = self.script.as_ref() {
            self.sink.script_unclosed(frame.node);
        }
    }

    /// Runs the script that just closed and keeps the text that it wrote.
    fn finish_script(&mut self) {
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
    fn push_marker(&mut self) {
        self.active.push_marker();
    }

    /// Drops the active formatting elements above the last marker.
    fn clear_to_marker(&mut self) {
        self.active.clear_to_marker();
    }

    fn attach(&mut self, parent: S::Node, child: S::Node) {
        assert!(
            self.sink.append_child(parent, child),
            "tree builder creates valid parent and child links"
        );
    }

    /// Closes the nearest open element named `name`, without a special check.
    fn close_element(&mut self, name: &str) -> bool {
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
    fn close_list_item(&mut self, names: &[&str]) {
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
