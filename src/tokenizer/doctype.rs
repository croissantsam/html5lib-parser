//! Doctype scanning.

use super::Tokenizer;
use super::helpers::{scan_until, skip_whitespace, starts_with_ignore_case};
use crate::token::Token;

impl<'a> Tokenizer<'a> {
    /// Scans a doctype declaration and its force-quirks flag.
    ///
    /// The flag follows the error cases of the specification: a missing name,
    /// the end of the input inside the declaration, garbage after the name, a
    /// missing or unterminated identifier. A character after the system
    /// identifier is an error but leaves the flag clear.
    pub(super) fn doctype(&mut self) -> Token<'static> {
        self.position += 9;
        let mut force_quirks = false;
        self.skip_whitespace();
        let name_start = self.position;
        let name_end = name_start
            + scan_until(
                &self.input[name_start..],
                &[' ', '\t', '\n', '\r', '\x0c', '>'],
            );
        let name = self.input[name_start..name_end].to_ascii_lowercase();
        self.position = name_end;
        if name.is_empty() {
            // A doctype with no name is malformed.
            force_quirks = true;
        }

        let mut public_id = None;
        let mut system_id = None;
        // The identifiers are read once, in order: the keyword, its public
        // identifier and an optional system identifier.
        'ids: {
            self.skip_whitespace();
            let rest = &self.input[self.position..];
            if rest.is_empty() {
                force_quirks = true;
                break 'ids;
            }
            if rest.starts_with('>') {
                self.position += 1;
                break 'ids;
            }
            let keyword = if starts_with_ignore_case(rest, "public") {
                Some(true)
            } else if starts_with_ignore_case(rest, "system") {
                Some(false)
            } else {
                None
            };
            let Some(is_public) = keyword else {
                // Garbage after the name.
                force_quirks = true;
                self.skip_to_gt();
                break 'ids;
            };
            self.position += 6;
            // The keyword may touch its quote: that is an error without the
            // force-quirks flag.
            self.skip_whitespace();
            let Some(identifier) = self.quoted_doctype_id(&mut force_quirks) else {
                force_quirks = true;
                self.skip_to_gt();
                break 'ids;
            };
            if is_public {
                public_id = Some(identifier);
                // A system identifier may follow the public one.
                self.skip_whitespace();
                let rest = &self.input[self.position..];
                if rest.starts_with('>') {
                    self.position += 1;
                    break 'ids;
                }
                if rest.is_empty() {
                    force_quirks = true;
                    break 'ids;
                }
                if !rest.starts_with('"') && !rest.starts_with('\'') {
                    // A missing quote before the system identifier.
                    force_quirks = true;
                    self.skip_to_gt();
                    break 'ids;
                }
                let Some(identifier) = self.quoted_doctype_id(&mut force_quirks) else {
                    force_quirks = true;
                    self.skip_to_gt();
                    break 'ids;
                };
                system_id = Some(identifier);
            } else {
                system_id = Some(identifier);
            }
            // Only whitespace may follow the system identifier.
            self.skip_whitespace();
            let rest = &self.input[self.position..];
            if rest.starts_with('>') {
                self.position += 1;
                break 'ids;
            }
            if rest.is_empty() {
                force_quirks = true;
                break 'ids;
            }
            // A character after the identifier is an error, but it does not
            // set the force-quirks flag.
            self.skip_to_gt();
            break 'ids;
        }

        Token::Doctype {
            name,
            public_id,
            system_id,
            force_quirks,
        }
    }

    /// Scans a quoted doctype identifier.
    ///
    /// Returns `None` when no quote starts one. An identifier cut off by `>`
    /// or the end of the input sets the force-quirks flag and is still
    /// returned, with the cursor at the `>` or at the end.
    fn quoted_doctype_id(&mut self, force_quirks: &mut bool) -> Option<String> {
        let quote = self.input[self.position..].chars().next()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        self.position += quote.len_utf8();
        let rest = &self.input[self.position..];
        let mut end = rest.len();
        let mut closed = false;
        for (index, character) in rest.char_indices() {
            if character == quote {
                end = index;
                closed = true;
                break;
            }
            if character == '>' {
                end = index;
                break;
            }
        }
        let value = rest[..end].replace('\0', "\u{fffd}");
        self.position += if closed {
            end + quote.len_utf8()
        } else {
            *force_quirks = true;
            end
        };
        Some(value)
    }

    fn skip_whitespace(&mut self) {
        skip_whitespace(&self.input, &mut self.position);
    }
}
