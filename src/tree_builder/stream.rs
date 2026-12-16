//! Incremental fragment parsing for the HTML streaming methods.
//!
//! A [`FragmentStream`] keeps the tokenizer and the tree builder alive across
//! input chunks. It stops at every script element so the caller can run the
//! script, and then resumes with the text the script wrote.

use super::{ParseOptions, TreeBuilder};
use crate::sink::{Namespace, TreeSink};
use crate::token::Token;
use crate::tokenizer::{StreamToken, Tokenizer};

/// The live context element of a streaming fragment parse.
pub struct FragmentContext<S: TreeSink> {
    /// The namespace of the context element.
    pub namespace: Namespace,
    /// The HTML name of the context element, in ASCII lowercase.
    pub name: String,
    /// The context element itself.
    pub node: S::Node,
    /// The template contents of a template context.
    pub contents: Option<S::Node>,
}

/// What one parser step stopped on.
pub enum StreamEvent<S: TreeSink> {
    /// The input needs more characters before the next token is complete.
    NeedMore,
    /// The parser reached the end tag of a script element (or the end of input
    /// with an open script), and waits for the caller to run it.
    Script {
        /// The script element node.
        node: S::Node,
        /// The text of the script element.
        source: String,
        /// Whether the script was still open at the end of the input.
        at_eof: bool,
    },
    /// The parser processed the end of its input.
    Finished,
    /// The parser stopped so the caller can run reactions and drain events.
    Checkpoint,
    /// The sink stopped the parse.
    Halted,
}

/// The running state of one streaming fragment parse.
pub struct FragmentStream<S: TreeSink + 'static> {
    builder: TreeBuilder<'static, S>,
    tokenizer: Tokenizer<'static>,
    eof: bool,
    eof_handled: bool,
    finished: bool,
}

impl<S: TreeSink + 'static> FragmentStream<S> {
    /// Creates a parser for the fragment context and sink.
    pub fn new(sink: S, context: FragmentContext<S>, options: ParseOptions) -> Self {
        let mut builder = TreeBuilder::new(sink, options, None);
        builder.setup_stream_fragment(
            context.namespace,
            &context.name,
            context.node,
            context.contents,
        );
        let mut tokenizer = Tokenizer::new_streaming(options.scripting);
        if context.namespace == Namespace::Html {
            let decode = match context.name.as_str() {
                "title" | "textarea" => Some(true),
                "style" | "script" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext" => {
                    Some(false)
                }
                "noscript" if options.scripting => Some(false),
                _ => None,
            };
            if let Some(decode) = decode {
                tokenizer.set_raw_state(&context.name, decode, true);
            }
        }
        Self {
            builder,
            tokenizer,
            eof: false,
            eof_handled: false,
            finished: false,
        }
    }

    /// Returns the nodes that are still open in the tree builder.
    pub fn open_nodes(&self) -> Vec<S::Node> {
        self.builder.open.clone()
    }

    /// Returns the sink.
    pub fn sink(&self) -> &S {
        &self.builder.sink
    }

    /// Returns the sink mutably.
    pub fn sink_mut(&mut self) -> &mut S {
        &mut self.builder.sink
    }

    /// Appends one chunk and parses as far as the input allows.
    pub fn feed(&mut self, chunk: &str) -> StreamEvent<S> {
        if self.finished {
            return StreamEvent::Finished;
        }
        self.tokenizer.append_streaming(chunk);
        self.run(false)
    }

    /// Finishes the input and parses its end.
    pub fn finish(&mut self) -> StreamEvent<S> {
        if self.finished {
            return StreamEvent::Finished;
        }
        self.tokenizer.finish_streaming();
        self.eof = true;
        self.run(true)
    }

    /// Resumes after the caller ran a script.
    pub fn resume(&mut self, written: Option<&str>) -> StreamEvent<S> {
        if self.finished {
            return StreamEvent::Finished;
        }
        if let Some(written) = written
            && !written.is_empty()
        {
            self.tokenizer.inject(written);
        }
        if self.eof_handled {
            self.finished = true;
            return StreamEvent::Finished;
        }
        self.run(self.eof)
    }

    /// Consumes the parser and returns its sink after the end of input.
    pub fn finish_fragment(mut self) -> S {
        self.builder.finish_selected_contents();
        self.builder.sink
    }

    fn run(&mut self, eof: bool) -> StreamEvent<S> {
        loop {
            if self.builder.sink.stream_halted() {
                return StreamEvent::Halted;
            }
            let is_eof = if let Some(token) = self.builder.take_pending_token() {
                let is_eof = matches!(token, Token::Eof);
                self.builder.process(token.clone());
                if self.builder.take_stream_paused() {
                    self.builder.set_pending_token(token);
                    return StreamEvent::Checkpoint;
                }
                is_eof
            } else {
                let token = match self.tokenizer.next_stream_token(eof) {
                    StreamToken::NeedMore => return StreamEvent::NeedMore,
                    StreamToken::Token(token) => token,
                };
                let is_eof = matches!(token, Token::Eof);
                if self.builder.sink.stream_checkpoint() {
                    let owned = token.into_owned();
                    self.builder.process(owned.clone());
                    if self.builder.take_stream_paused() {
                        self.builder.set_pending_token(owned);
                        return StreamEvent::Checkpoint;
                    }
                } else {
                    self.builder.process(token);
                }
                is_eof
            };
            if self.builder.current_namespace() != Namespace::Html {
                self.tokenizer.cancel_raw_text();
            }
            if let Some(frame) = self.builder.deferred_script.take() {
                if is_eof {
                    self.eof_handled = true;
                }
                return StreamEvent::Script {
                    node: frame.node,
                    source: frame.source,
                    at_eof: is_eof,
                };
            }
            if self.builder.sink.stream_halted() {
                return StreamEvent::Halted;
            }
            if !is_eof && self.builder.sink.stream_checkpoint() {
                return StreamEvent::Checkpoint;
            }
            if is_eof {
                self.eof_handled = true;
                self.finished = true;
                return StreamEvent::Finished;
            }
        }
    }
}
