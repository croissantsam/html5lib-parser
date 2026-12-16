//! HTML tokenizer and tree builder.
//!
//! [`parse_into`] turns HTML text into any tree that implements [`TreeSink`].
//! The parser is error-tolerant: malformed markup still produces a tree.
//! [`parse_fragment_into`] parses the content of one context element, as an
//! `innerHTML` setter does.
//!
//! This crate has no dependencies. For the arena document of `zip-dom`, use the
//! `zip-dom` crate, which supplies that sink and the parse entry points.
//!
//! # Supported subset (milestone M1)
//!
//! - Doctype, comments, start and end tags, quoted and unquoted attributes.
//! - Named character references (the full WHATWG table), numeric references
//!   and the raw text elements
//!   `script`, `style`, `xmp`, `iframe`, `noembed`, `noframes` and `plaintext`,
//!   plus RCDATA `title` and `textarea`.
//! - Implied `html`, `head` and `body` elements.
//! - Common optional end tags for `p`, `li`, `dt`, `dd`, headings and `option`.
//! - Active formatting elements with reconstruction, so formatting continues
//!   after an implicit close.
//! - The adoption agency algorithm for formatting end tags, including the
//!   furthest-block step.
//! - Trees, tables, templates, foreign content and fragment parsing for the
//!   cases of the html5lib corpus.
//!
//! The tree builder covers the `select` insertion modes, the template rules for
//! table markup, the `selectedcontent` copy of the selected option and the
//! active formatting markers of cells, captions, `object`, `marquee` and
//! templates. The parser does not sanitize its output: a caller that takes
//! hostile markup must sanitize the tree itself.

#![forbid(unsafe_code)]

mod character_references;
mod raw_text;
mod sink;
mod token;
mod token_stream;
mod tokenizer;
mod tree_builder;

pub use sink::{Namespace, TreeSink};
pub use token_stream::{Token, TokenizerOptions, TokenizerState, tokenize};
pub use tree_builder::{
    FragmentContext, FragmentStream, ParseOptions, ScriptRunner, StreamEvent, parse_fragment_into,
    parse_into, parse_into_with_scripts,
};
