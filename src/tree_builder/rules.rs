//! Element classification for the supported HTML subset.
//!
//! These tables are deliberately small. They cover only the names the current
//! insertion modes treat specially.

/// Returns `true` when `text` is ASCII whitespace only.
pub(super) fn is_whitespace(text: &str) -> bool {
    text.chars()
        .all(|character| character.is_ascii_whitespace())
}

/// Splits the leading run of ASCII whitespace from `text`.
///
/// The tokenizer produces one token per run of characters, so a mode that keeps
/// the whitespace where it is and moves the rest of the run elsewhere splits
/// the run first.
pub(super) fn split_leading_whitespace(text: &str) -> (&str, &str) {
    let rest = text.trim_start_matches(|character: char| character.is_ascii_whitespace());
    text.split_at(text.len() - rest.len())
}

/// Returns `true` for start tags that belong in the head element.
pub(super) fn is_head_content(name: &str) -> bool {
    matches!(
        name,
        "base"
            | "basefont"
            | "bgsound"
            | "link"
            | "meta"
            | "title"
            | "noscript"
            | "noframes"
            | "style"
            | "script"
    )
}

/// Returns `true` for void elements: they never get an end tag.
pub(super) fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "basefont"
            | "bgsound"
            | "br"
            | "col"
            | "embed"
            | "frame"
            | "hr"
            | "img"
            | "input"
            | "keygen"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Returns `true` for the elements tracked by the active formatting list.
pub(super) fn is_formatting(name: &str) -> bool {
    matches!(
        name,
        "a" | "b"
            | "big"
            | "code"
            | "em"
            | "font"
            | "i"
            | "nobr"
            | "s"
            | "small"
            | "strike"
            | "strong"
            | "tt"
            | "u"
    )
}

/// Returns `true` for elements where an element scope ends.
///
/// A `select` ends the default scope, so a formatting element outside it is not
/// in scope while the select is open.
pub(super) fn is_scope_boundary(name: &str) -> bool {
    matches!(
        name,
        "applet"
            | "caption"
            | "html"
            | "marquee"
            | "object"
            | "select"
            | "table"
            | "td"
            | "th"
            | "template"
    )
}

/// Returns `true` for start tags that begin a block-level element.
pub(super) fn is_block_start(name: &str) -> bool {
    closes_paragraph(name)
        || is_heading(name)
        || matches!(
            name,
            "caption"
                | "colgroup"
                | "dd"
                | "dt"
                | "li"
                | "tbody"
                | "td"
                | "tfoot"
                | "th"
                | "thead"
                | "tr"
        )
}

/// Returns `true` for elements in the specification's special category.
///
/// The adoption agency algorithm looks for the first special element below a
/// formatting element; that element becomes the furthest block.
pub(super) fn is_special(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "applet"
            | "area"
            | "article"
            | "aside"
            | "base"
            | "basefont"
            | "bgsound"
            | "blockquote"
            | "body"
            | "br"
            | "button"
            | "caption"
            | "center"
            | "col"
            | "colgroup"
            | "dd"
            | "details"
            | "dir"
            | "div"
            | "dl"
            | "dt"
            | "embed"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "frame"
            | "frameset"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "head"
            | "header"
            | "hgroup"
            | "hr"
            | "html"
            | "iframe"
            | "img"
            | "input"
            | "keygen"
            | "li"
            | "link"
            | "listing"
            | "main"
            | "marquee"
            | "menu"
            | "meta"
            | "nav"
            | "noembed"
            | "noframes"
            | "noscript"
            | "object"
            | "ol"
            | "p"
            | "param"
            | "plaintext"
            | "pre"
            | "script"
            | "search"
            | "section"
            | "select"
            | "source"
            | "style"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "template"
            | "textarea"
            | "tfoot"
            | "th"
            | "thead"
            | "title"
            | "tr"
            | "track"
            | "ul"
            | "wbr"
            | "xmp"
    )
}

/// Returns `true` for a doctype that puts the document in quirks mode.
///
/// Only the legacy doctypes of the current cases are covered; a missing doctype
/// does not set quirks mode yet.
pub(super) fn doctype_is_quirks(public_id: Option<&str>, system_id: Option<&str>) -> bool {
    if system_id.is_some_and(|id| {
        id.trim()
            .eq_ignore_ascii_case("http://www.ibm.com/data/dtd/v11/ibmxhtml1-transitional.dtd")
    }) {
        return true;
    }
    let Some(public) = public_id else {
        return false;
    };
    let public = public.trim().to_ascii_lowercase();
    public == "html"
        || public.starts_with("-//w3c//dtd html 3.2")
        || public.starts_with("-//w3c//dtd html 4.0 frameset//")
        || public.starts_with("-//w3c//dtd html 4.0 transitional//")
}

/// Returns `true` for elements that an implied end tag closes.
pub(super) fn is_implied_end(name: &str) -> bool {
    matches!(
        name,
        "dd" | "dt" | "li" | "optgroup" | "option" | "p" | "rb" | "rp" | "rt" | "rtc"
    )
}

/// Returns `true` for the heading elements `h1` to `h6`.
pub(super) fn is_heading(name: &str) -> bool {
    matches!(name, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

/// Returns `true` for start tags that close an open `p` element.
pub(super) fn closes_paragraph(name: &str) -> bool {
    is_heading(name)
        || matches!(
            name,
            "address"
                | "article"
                | "aside"
                | "blockquote"
                | "center"
                | "details"
                | "dialog"
                | "dir"
                | "div"
                | "dl"
                | "fieldset"
                | "figcaption"
                | "figure"
                | "footer"
                | "form"
                | "header"
                | "hgroup"
                | "hr"
                | "listing"
                | "main"
                | "menu"
                | "nav"
                | "ol"
                | "p"
                | "plaintext"
                | "pre"
                | "search"
                | "section"
                | "summary"
                | "table"
                | "ul"
        )
}
