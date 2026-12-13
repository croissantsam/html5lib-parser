//! Tokens produced by the HTML tokenizer.

/// One token produced by the tokenizer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Token {
    Text(String),
    StartTag {
        name: String,
        attributes: Vec<(String, String)>,
        self_closing: bool,
    },
    EndTag {
        name: String,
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
    },
    Eof,
}
