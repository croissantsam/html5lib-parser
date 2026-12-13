//! A token stream entry point.
//!
//! [`tokenize`] runs the tokenizer alone and returns its tokens. It is the
//! entry point of the html5lib tokenizer suite: the tree builder is not built.
//! Most callers want [`parse_into`](crate::parse_into) instead, which builds a
//! tree from the same stream.

use crate::token::Token as InternalToken;
use crate::tokenizer::Tokenizer;

/// The tokenizer state to start in.
///
/// A document starts in [`Data`](Self::Data). The other states are the raw
/// text states that the tree builder enters after a start tag, plus the CDATA
/// section state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum TokenizerState {
    /// The data state, where markup is tokenized.
    #[default]
    Data,
    /// The RCDATA state: text with character references, closed only by the
    /// appropriate end tag.
    Rcdata,
    /// The RAWTEXT state: text with no character references.
    RawText,
    /// The script data state, with its escaped and double escaped rules.
    ScriptData,
    /// The PLAINTEXT state, which reads the rest of the input as text.
    PlainText,
    /// The CDATA section state, which reads text up to `]]>`.
    CdataSection,
}

/// Options for [`tokenize`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenizerOptions {
    /// The state to start in.
    pub state: TokenizerState,
    /// The tag name of the last start tag, which is the appropriate end tag of
    /// a raw text state. `None` means that no start tag has been emitted, so a
    /// raw text state holds all of the input.
    pub last_start_tag: Option<String>,
}

/// One token produced by [`tokenize`].
///
/// Adjacent character tokens are merged, so a run of text is one token. The
/// end of the input produces no token: the stream ends.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Token {
    /// A run of characters.
    Character(String),
    /// A start tag and its attributes in source order.
    StartTag {
        /// The tag name, in ASCII lowercase.
        name: String,
        /// The attributes that the tag set first, in source order.
        attributes: Vec<(String, String)>,
        /// Whether the tag ended with `/>`.
        self_closing: bool,
    },
    /// An end tag.
    EndTag {
        /// The tag name, in ASCII lowercase.
        name: String,
    },
    /// A comment, with its data.
    Comment(String),
    /// A processing instruction: the target and the data after it.
    ProcessingInstruction {
        /// The target, such as `php`.
        target: String,
        /// The data after the target, without the leading whitespace.
        data: String,
    },
    /// A doctype declaration.
    Doctype {
        /// The doctype name, in ASCII lowercase; empty when it has none.
        name: String,
        /// The public identifier, when it has one.
        public_id: Option<String>,
        /// The system identifier, when it has one.
        system_id: Option<String>,
        /// Whether the parser set the force-quirks flag, because the doctype
        /// is malformed.
        force_quirks: bool,
    },
}

/// Tokenizes `input` from the state and last start tag of `options`.
///
/// Input stream preprocessing applies: CR and CRLF become LF. Parse errors are
/// not reported, because this crate has no error type.
#[must_use]
pub fn tokenize(input: &str, options: &TokenizerOptions) -> Vec<Token> {
    let mut tokenizer =
        Tokenizer::with_state(input, options.state, options.last_start_tag.as_deref());
    let mut tokens = Vec::new();
    loop {
        match tokenizer.next_token() {
            InternalToken::Eof => break,
            token => {
                if let Some(token) = convert(token) {
                    push(&mut tokens, token);
                }
            }
        }
    }
    tokens
}

/// Adds a token, merging a character token into the run before it.
fn push(tokens: &mut Vec<Token>, token: Token) {
    if let (Some(Token::Character(previous)), Token::Character(text)) = (tokens.last_mut(), &token)
    {
        previous.push_str(text);
        return;
    }
    tokens.push(token);
}

/// Converts an internal token into the public one.
fn convert(token: InternalToken<'_>) -> Option<Token> {
    match token {
        InternalToken::Eof => None,
        InternalToken::Text(text) => Some(Token::Character(text.into_owned())),
        InternalToken::StartTag {
            name,
            attributes,
            self_closing,
        } => Some(Token::StartTag {
            name: name.into_owned(),
            attributes: attributes
                .into_iter()
                .map(|(name, value)| (name.into_owned(), value.into_owned()))
                .collect(),
            self_closing,
        }),
        InternalToken::EndTag { name } => Some(Token::EndTag {
            name: name.into_owned(),
        }),
        // A leading NUL marks a `<![CDATA[ ... ]]>` section, which the tree
        // builder reads. The token stream reports its data.
        InternalToken::Comment(data) => Some(Token::Comment(
            data.strip_prefix('\0').unwrap_or(&data).to_owned(),
        )),
        InternalToken::ProcessingInstruction { target, data } => {
            Some(Token::ProcessingInstruction { target, data })
        }
        InternalToken::Doctype {
            name,
            public_id,
            system_id,
            force_quirks,
        } => Some(Token::Doctype {
            name,
            public_id,
            system_id,
            force_quirks,
        }),
    }
}
