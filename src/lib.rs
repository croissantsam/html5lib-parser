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
//! - Common character references, numeric references and the raw text elements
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
//! Full HTML tree construction is not implemented yet: the `select` insertion
//! mode, the template insertion mode for table markup and the full named
//! character reference table are missing. Do not use this parser for hostile or
//! full-web content without those protections.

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
    ParseOptions, ScriptRunner, parse_fragment_into, parse_into, parse_into_with_scripts,
};
