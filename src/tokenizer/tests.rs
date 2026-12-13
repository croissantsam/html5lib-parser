use super::Tokenizer;
use crate::token::Token;

fn tokenize(input: &str) -> Vec<Token> {
    let mut tokenizer = Tokenizer::new(input);
    std::iter::from_fn(|| {
        let token = tokenizer.next_token();
        if token == Token::Eof {
            None
        } else {
            Some(token)
        }
    })
    .collect()
}

#[test]
fn keeps_the_bytes_of_a_non_ascii_tag_name() {
    // The scan works on bytes and must not split a character or stop early.
    let tokens = tokenize("<pété xé>");
    assert_eq!(
        tokens[0],
        Token::StartTag {
            name: "pété".to_owned(),
            attributes: vec![("xé".to_owned(), String::new())],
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
                name: "div".to_owned(),
                attributes: vec![
                    ("id".to_owned(), "main".to_owned()),
                    ("class".to_owned(), "big small".to_owned()),
                    ("disabled".to_owned(), String::new()),
                ],
                self_closing: false,
            },
            Token::Text("Hello".to_owned()),
            Token::EndTag {
                name: "div".to_owned(),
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
    assert_eq!(attributes, &[("href".to_owned(), "/p?a=1&b=2".to_owned())]);
}

#[test]
fn skips_whitespace_around_an_attribute_value() {
    let tokens = tokenize("<p\n  id \t = \r\n x  >");
    let Token::StartTag { attributes, .. } = &tokens[0] else {
        panic!("expected a start tag");
    };
    assert_eq!(attributes, &[("id".to_owned(), "x".to_owned())]);
}

#[test]
fn keeps_first_duplicate_attribute() {
    let tokens = tokenize("<p a=1 A=2>");
    let Token::StartTag { attributes, .. } = &tokens[0] else {
        panic!("expected a start tag");
    };
    assert_eq!(attributes, &[("a".to_owned(), "1".to_owned())]);
}

#[test]
fn decodes_character_references() {
    let tokens = tokenize("A &amp; B &#65; &#x1F600; &unknown;");
    assert_eq!(tokens, vec![Token::Text("A & B A 😀 &unknown;".to_owned())]);
    assert_eq!(
        tokenize("<p title=\"a&amp;b\">"),
        vec![Token::StartTag {
            name: "p".to_owned(),
            attributes: vec![("title".to_owned(), "a&b".to_owned())],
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
                name: "p".to_owned(),
                attributes: Vec::new(),
                self_closing: false,
            },
            Token::Text("x".to_owned()),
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
                name: "script".to_owned(),
                attributes: Vec::new(),
                self_closing: false,
            },
            Token::Text("if (a < b) {}".to_owned()),
            Token::EndTag {
                name: "script".to_owned(),
            },
            Token::StartTag {
                name: "title".to_owned(),
                attributes: Vec::new(),
                self_closing: false,
            },
            Token::Text("A & B".to_owned()),
            Token::EndTag {
                name: "title".to_owned(),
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
                name: "textarea".to_owned(),
                attributes: Vec::new(),
                self_closing: false,
            },
            Token::Text("Hello".to_owned()),
            Token::EndTag {
                name: "textarea".to_owned(),
            },
        ]
    );
}

#[test]
fn ends_a_comment_with_the_bang_form() {
    assert_eq!(
        tokenize("FOO<!-- BAR --!>BAZ"),
        vec![
            Token::Text("FOO".to_owned()),
            Token::Comment(" BAR ".to_owned()),
            Token::Text("BAZ".to_owned())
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
        vec![Token::Text("<".to_owned()), Token::Text("/".to_owned())]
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
                name: "script".to_owned(),
            },
            Token::Text("BAR".to_owned()),
        ]
    );
}

#[test]
fn keeps_a_run_of_text_in_one_token() {
    assert_eq!(tokenize(" --> x"), vec![Token::Text(" --> x".to_owned())]);
}

#[test]
fn handles_bogus_markup() {
    assert_eq!(
        tokenize("a < b"),
        vec![
            Token::Text("a ".to_owned()),
            Token::Text("<".to_owned()),
            Token::Text(" b".to_owned())
        ]
    );
    assert_eq!(
        tokenize("<!bogus>"),
        vec![Token::Comment("bogus".to_owned())]
    );
    assert_eq!(
        tokenize("<br/>"),
        vec![Token::StartTag {
            name: "br".to_owned(),
            attributes: Vec::new(),
            self_closing: true,
        }]
    );
}
