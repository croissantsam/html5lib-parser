use std::borrow::Cow;

use super::Tokenizer;
use crate::token::Token;

/// Returns every token of `input`, owning what the tokenizer would borrow.
fn tokenize(input: &str) -> Vec<Token<'static>> {
    let mut tokenizer = Tokenizer::new(input);
    let mut tokens = Vec::new();
    loop {
        let token = owned(tokenizer.next_token());
        if token == Token::Eof {
            return tokens;
        }
        tokens.push(token);
    }
}

/// Copies the borrowed parts of a token, so it outlives the tokenizer.
fn owned(token: Token<'_>) -> Token<'static> {
    match token {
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
        } => Token::Doctype {
            name,
            public_id,
            system_id,
        },
        Token::Eof => Token::Eof,
    }
}

#[test]
fn keeps_the_bytes_of_a_non_ascii_tag_name() {
    // The scan works on bytes and must not split a character or stop early.
    let tokens = tokenize("<pété xé>");
    assert_eq!(
        tokens[0],
        Token::StartTag {
            name: Cow::Owned("pété".to_owned()),
            attributes: vec![(Cow::Owned("xé".to_owned()), Cow::Owned(String::new()))],
            self_closing: false,
        }
    );
}

#[test]
fn tokenizes_tags_attributes_and_text() {
    let tokens = tokenize("<DIV id=main class='big small' disabled>Hello</div>");
    assert_eq!(
        tokens,
        vec![
            Token::StartTag {
                name: Cow::Owned("div".to_owned()),
                attributes: vec![
                    (Cow::Owned("id".to_owned()), Cow::Owned("main".to_owned())),
                    (
                        Cow::Owned("class".to_owned()),
                        Cow::Owned("big small".to_owned())
                    ),
                    (Cow::Owned("disabled".to_owned()), Cow::Owned(String::new())),
                ],
                self_closing: false,
            },
            Token::Text(Cow::Owned("Hello".to_owned())),
            Token::EndTag {
                name: Cow::Owned("div".to_owned()),
            },
        ]
    );
}

#[test]
fn decodes_an_unquoted_attribute_value() {
    let tokens = tokenize("<a href=/p?a=1&amp;b=2>x</a>");
    let Token::StartTag { attributes, .. } = &tokens[0] else {
        panic!("expected a start tag");
    };
    assert_eq!(
        attributes,
        &[(
            Cow::Owned("href".to_owned()),
            Cow::Owned("/p?a=1&b=2".to_owned())
        )]
    );
}

#[test]
fn skips_whitespace_around_an_attribute_value() {
    let tokens = tokenize("<p\n  id \t = \r\n x  >");
    let Token::StartTag { attributes, .. } = &tokens[0] else {
        panic!("expected a start tag");
    };
    assert_eq!(
        attributes,
        &[(Cow::Owned("id".to_owned()), Cow::Owned("x".to_owned()))]
    );
}

#[test]
fn keeps_first_duplicate_attribute() {
    let tokens = tokenize("<p a=1 A=2>");
    let Token::StartTag { attributes, .. } = &tokens[0] else {
        panic!("expected a start tag");
    };
    assert_eq!(
        attributes,
        &[(Cow::Owned("a".to_owned()), Cow::Owned("1".to_owned()))]
    );
}

#[test]
fn decodes_character_references() {
    let tokens = tokenize("A &amp; B &#65; &#x1F600; &unknown;");
    assert_eq!(
        tokens,
        vec![Token::Text(Cow::Owned("A & B A 😀 &unknown;".to_owned()))]
    );
    assert_eq!(
        tokenize("<p title=\"a&amp;b\">"),
        vec![Token::StartTag {
            name: Cow::Owned("p".to_owned()),
            attributes: vec![(Cow::Owned("title".to_owned()), Cow::Owned("a&b".to_owned()))],
            self_closing: false,
        }]
    );
}

#[test]
fn tokenizes_comments_and_doctype() {
    let tokens = tokenize("<!-- hello --><!doctype HTML><p>x");
    assert_eq!(
        tokens,
        vec![
            Token::Comment(" hello ".to_owned()),
            Token::Doctype {
                name: "html".to_owned(),
                public_id: None,
                system_id: None,
            },
            Token::StartTag {
                name: Cow::Owned("p".to_owned()),
                attributes: Vec::new(),
                self_closing: false,
            },
            Token::Text(Cow::Owned("x".to_owned())),
        ]
    );
}

#[test]
fn parses_doctype_identifiers() {
    let tokens = tokenize(
        "<!DOCTYPE html PUBLIC \"-//W3C//DTD HTML 4.01//EN\" \"http://www.w3.org/TR/html4/strict.dtd\">",
    );
    let Token::Doctype {
        public_id,
        system_id,
        ..
    } = &tokens[0]
    else {
        panic!("expected a doctype");
    };
    assert_eq!(public_id.as_deref(), Some("-//W3C//DTD HTML 4.01//EN"));
    assert_eq!(
        system_id.as_deref(),
        Some("http://www.w3.org/TR/html4/strict.dtd")
    );
}

#[test]
fn raw_text_and_rcdata() {
    let tokens = tokenize("<script>if (a < b) {}</script><title>A &amp; B</title>");
    assert_eq!(
        tokens,
        vec![
            Token::StartTag {
                name: Cow::Owned("script".to_owned()),
                attributes: Vec::new(),
                self_closing: false,
            },
            Token::Text(Cow::Owned("if (a < b) {}".to_owned())),
            Token::EndTag {
                name: Cow::Owned("script".to_owned()),
            },
            Token::StartTag {
                name: Cow::Owned("title".to_owned()),
                attributes: Vec::new(),
                self_closing: false,
            },
            Token::Text(Cow::Owned("A & B".to_owned())),
            Token::EndTag {
                name: Cow::Owned("title".to_owned()),
            },
        ]
    );
}

#[test]
fn drops_the_first_textarea_newline() {
    assert_eq!(
        tokenize("<textarea>\nHello</textarea>"),
        vec![
            Token::StartTag {
                name: Cow::Owned("textarea".to_owned()),
                attributes: Vec::new(),
                self_closing: false,
            },
            Token::Text(Cow::Owned("Hello".to_owned())),
            Token::EndTag {
                name: Cow::Owned("textarea".to_owned()),
            },
        ]
    );
}

#[test]
fn ends_a_comment_with_the_bang_form() {
    assert_eq!(
        tokenize("FOO<!-- BAR --!>BAZ"),
        vec![
            Token::Text(Cow::Owned("FOO".to_owned())),
            Token::Comment(" BAR ".to_owned()),
            Token::Text(Cow::Owned("BAZ".to_owned()))
        ]
    );
}

#[test]
fn closes_an_empty_comment_abruptly() {
    assert_eq!(tokenize("<!-->"), vec![Token::Comment(String::new())]);
    assert_eq!(tokenize("<!--->"), vec![Token::Comment(String::new())]);
}

#[test]
fn reads_a_quoted_doctype_identifier_without_a_space() {
    assert_eq!(
        tokenize("<!DOCTYPE HTML PUBLIC\"-//W3C//DTD HTML 4.01//EN\"'x'>"),
        vec![Token::Doctype {
            name: "html".to_owned(),
            public_id: Some("-//W3C//DTD HTML 4.01//EN".to_owned()),
            system_id: Some("x".to_owned()),
        }]
    );
}

#[test]
fn a_slash_and_a_non_letter_start_a_bogus_comment() {
    assert_eq!(tokenize("</#"), vec![Token::Comment("#".to_owned())]);
    assert_eq!(
        tokenize("</ COMMENT >"),
        vec![Token::Comment(" COMMENT ".to_owned())]
    );
    // `</` at end of input stays text, and `</>` names no element.
    assert_eq!(
        tokenize("</"),
        vec![
            Token::Text(Cow::Owned("<".to_owned())),
            Token::Text(Cow::Owned("/".to_owned()))
        ]
    );
    assert_eq!(tokenize("</>"), vec![]);
}

#[test]
fn drops_a_tag_that_never_closes() {
    assert_eq!(tokenize("<di"), vec![]);
    assert_eq!(tokenize("</div"), vec![]);
    assert_eq!(tokenize("<p class=x"), vec![]);
}

#[test]
fn ends_an_end_tag_at_the_quote_aware_mark() {
    assert_eq!(
        tokenize("</script foo=\">\" dd>BAR"),
        vec![
            Token::EndTag {
                name: Cow::Owned("script".to_owned()),
            },
            Token::Text(Cow::Owned("BAR".to_owned())),
        ]
    );
}

#[test]
fn keeps_a_run_of_text_in_one_token() {
    assert_eq!(
        tokenize(" --> x"),
        vec![Token::Text(Cow::Owned(" --> x".to_owned()))]
    );
}

#[test]
fn handles_bogus_markup() {
    assert_eq!(
        tokenize("a < b"),
        vec![
            Token::Text(Cow::Owned("a ".to_owned())),
            Token::Text(Cow::Owned("<".to_owned())),
            Token::Text(Cow::Owned(" b".to_owned()))
        ]
    );
    assert_eq!(
        tokenize("<!bogus>"),
        vec![Token::Comment("bogus".to_owned())]
    );
    assert_eq!(
        tokenize("<br/>"),
        vec![Token::StartTag {
            name: Cow::Owned("br".to_owned()),
            attributes: Vec::new(),
            self_closing: true,
        }]
    );
}
