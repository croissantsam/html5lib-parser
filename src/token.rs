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
