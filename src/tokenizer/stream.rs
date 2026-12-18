//! Streaming token production for the tokenizer.

use std::borrow::Cow;

use super::helpers::{data_markup_complete, own_token, raw_hold_suffix, reference_safe_cut};
use super::{StreamToken, Tokenizer};
use crate::character_references::decode_character_references;
use crate::raw_text::{RawTextEnd, find_raw_end};
use crate::token::Token;

impl<'a> Tokenizer<'a> {
    /// Reads the next complete token, or reports that more input is needed.
    pub(crate) fn next_stream_token(&mut self, eof: bool) -> StreamToken {
        loop {
            if self.cdata_state {
                let rest = &self.input[self.position..];
                if rest.is_empty() {
                    if eof {
                        return self.owned_next();
                    }
                    return StreamToken::NeedMore;
                }
                if rest.contains("]]>") {
                    return self.owned_next();
                }
                let hold = if rest.ends_with("]]") {
                    2
                } else if rest.ends_with(']') {
                    1
                } else {
                    0
                };
                let cut = rest.len() - hold;
                if cut == 0 {
                    if eof {
                        return self.owned_next();
                    }
                    return StreamToken::NeedMore;
                }
                let text = rest[..cut].replace('\0', "\u{fffd}");
                self.position += cut;
                return StreamToken::Token(Token::Text(Cow::Owned(text)));
            }
            if self.raw.is_some() {
                let Some(raw) = self.raw.clone() else {
                    unreachable!()
                };
                let content = &self.input[self.position..];
                if content.is_empty() {
                    if eof {
                        self.raw = None;
                        return self.owned_next();
                    }
                    return StreamToken::NeedMore;
                }
                if raw.drop_newline {
                    if content.starts_with('\n') {
                        self.position += 1;
                        if let Some(entry) = self.raw.as_mut() {
                            entry.drop_newline = false;
                        }
                        continue;
                    }
                    if let Some(entry) = self.raw.as_mut() {
                        entry.drop_newline = false;
                    }
                }
                let content = &self.input[self.position..];
                if content.is_empty() {
                    if eof {
                        self.raw = None;
                        return self.owned_next();
                    }
                    return StreamToken::NeedMore;
                }
                let found = if raw.to_end {
                    Some(RawTextEnd {
                        offset: content.len(),
                        cut_off: false,
                    })
                } else {
                    find_raw_end(content, &raw.name, raw.name == "script")
                };
                match found {
                    Some(end) if end.cut_off && !eof => {
                        if end.offset > 0 {
                            let text = &content[..end.offset];
                            let text = if raw.decode_references {
                                let text = text.replace('\0', "\u{fffd}");
                                decode_character_references(&text).into_owned()
                            } else {
                                text.replace('\0', "\u{fffd}")
                            };
                            self.position += end.offset;
                            return StreamToken::Token(Token::Text(Cow::Owned(text)));
                        }
                        return StreamToken::NeedMore;
                    }
                    Some(end) => {
                        let mut stop = end.offset;
                        let mut text_start = self.position;
                        if end.cut_off {
                            stop = content.len();
                        }
                        let cut = stop;
                        let segment = &self.input[text_start..text_start + cut];
                        if raw.to_end {
                            let cut = if raw.decode_references && !eof {
                                reference_safe_cut(content)
                            } else {
                                content.len()
                            };
                            if cut == 0 {
                                if eof {
                                    self.raw = None;
                                    return self.owned_next();
                                }
                                return StreamToken::NeedMore;
                            }
                            let segment = &self.input[text_start..text_start + cut];
                            self.position += cut;
                            let text = if raw.decode_references {
                                let segment = segment.replace('\0', "\u{fffd}");
                                decode_character_references(&segment).into_owned()
                            } else {
                                segment.replace('\0', "\u{fffd}")
                            };
                            return StreamToken::Token(Token::Text(Cow::Owned(text)));
                        }
                        self.position += if end.cut_off {
                            content.len()
                        } else {
                            end.offset
                        };
                        self.raw = None;
                        if end.cut_off {
                            if cut == 0 {
                                if eof {
                                    return self.owned_next();
                                }
                                return StreamToken::NeedMore;
                            }
                        } else if cut == 0 {
                            continue;
                        }
                        let text = if raw.decode_references {
                            let segment = segment.replace('\0', "\u{fffd}");
                            decode_character_references(&segment).into_owned()
                        } else {
                            segment.replace('\0', "\u{fffd}")
                        };
                        let _ = &mut text_start;
                        return StreamToken::Token(Token::Text(Cow::Owned(text)));
                    }
                    None => {
                        let hold = raw_hold_suffix(content, &raw.name);
                        let mut cut = content.len() - hold;
                        if raw.decode_references {
                            cut = reference_safe_cut(&content[..cut]);
                        }
                        if cut == 0 {
                            return StreamToken::NeedMore;
                        }
                        let segment = &content[..cut];
                        let text = if raw.decode_references {
                            let segment = segment.replace('\0', "\u{fffd}");
                            decode_character_references(&segment).into_owned()
                        } else {
                            segment.replace('\0', "\u{fffd}")
                        };
                        self.position += cut;
                        return StreamToken::Token(Token::Text(Cow::Owned(text)));
                    }
                }
            }
            let rest = &self.input[self.position..];
            if rest.is_empty() {
                if eof {
                    return self.owned_next();
                }
                return StreamToken::NeedMore;
            }
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                if end == rest.len() && !eof {
                    let cut = reference_safe_cut(rest);
                    if cut == 0 {
                        return StreamToken::NeedMore;
                    }
                    let text = decode_character_references(&rest[..cut]).into_owned();
                    self.position += cut;
                    return StreamToken::Token(Token::Text(Cow::Owned(text)));
                }
                return self.owned_next();
            }
            if !eof && !data_markup_complete(rest) {
                return StreamToken::NeedMore;
            }
            return self.owned_next();
        }
    }

    /// Converts the next token of the whole-input tokenizer to an owned token.
    fn owned_next(&mut self) -> StreamToken {
        let token = self.next_token();
        StreamToken::Token(own_token(token))
    }
}
