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
mod insert;
mod modes;
mod rules;
mod scope;
mod select;
mod stream;
mod structure;
mod table;
mod template;

use crate::sink::{Namespace, TreeSink};
use crate::token::Token;
use crate::tokenizer::Tokenizer;
use formatting::ActiveFormatting;
pub use fragment::parse_fragment_into;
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

    fn finish(mut self) -> S {
        self.ensure_html();
        self.ensure_head();
        // A document with a frameset has no body.
        if self.frameset.is_none() {
            self.ensure_body();
        }
        self.finish_selected_contents();
        self.sink.set_quirks(self.quirks);
        self.sink
    }
}
