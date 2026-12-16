//! Tokens produced by the HTML tokenizer.

use std::borrow::Cow;

/// One attribute of a token: its name and its value.
pub(crate) type Attribute<'a> = (Cow<'a, str>, Cow<'a, str>);

/// The attributes of a token, in source order.
pub(crate) type Attributes<'a> = Vec<Attribute<'a>>;

/// One token produced by the tokenizer.
///
/// Text, tag names and attribute names and values borrow from the input when
/// they need no change, so a common token allocates nothing. A name that is not
/// in ASCII lowercase, or a value with a character reference, is owned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Token<'a> {
    Text(Cow<'a, str>),
    StartTag {
        name: Cow<'a, str>,
        attributes: Attributes<'a>,
        self_closing: bool,
    },
    EndTag {
        name: Cow<'a, str>,
    },
    /// A comment.
    ///
    /// A leading NUL marks a `<![CDATA[ ... ]]>` section, which no real
    /// comment can hold: the tokenizer keeps the section whole, and the tree
    /// builder decides between text and a bogus comment.
    Comment(String),
    ProcessingInstruction {
        target: String,
        data: String,
    },
    Doctype {
        name: String,
        public_id: Option<String>,
        system_id: Option<String>,
        /// The force-quirks flag: the doctype is malformed, so the document is
        /// in quirks mode.
        force_quirks: bool,
    },
    Eof,
}

impl Token<'_> {
    /// Returns the token with owned strings, for a replay after a pause.
    pub(crate) fn into_owned(self) -> Token<'static> {
        match self {
            Token::Text(text) => Token::Text(Cow::Owned(text.into_owned())),
            Token::StartTag {
                name,
                attributes,
                self_closing,
            } => Token::StartTag {
                name: Cow::Owned(name.into_owned()),
                attributes: attributes
                    .into_iter()
                    .map(|(name, value)| {
                        (
                            Cow::Owned(name.into_owned()),
                            Cow::Owned(value.into_owned()),
                        )
                    })
                    .collect(),
                self_closing,
            },
            Token::EndTag { name } => Token::EndTag {
                name: Cow::Owned(name.into_owned()),
            },
            Token::Comment(text) => Token::Comment(text),
            Token::ProcessingInstruction { target, data } => {
                Token::ProcessingInstruction { target, data }
            }
            Token::Doctype {
                name,
                public_id,
                system_id,
                force_quirks,
            } => Token::Doctype {
                name,
                public_id,
                system_id,
                force_quirks,
            },
            Token::Eof => Token::Eof,
        }
    }
}
