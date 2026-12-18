//! Named character reference table, generated from the WHATWG entity list.
//!
//! Source: `html/the-xhtml-syntax/parsing-xhtml-documents/support/entities.json`
//! of the pinned WPT checkout. A name without a trailing `;` is a legacy
//! reference that also decodes without its semicolon. Do not edit by hand.
//!
//! The table is split into three sorted parts, one file each, and a lookup
//! picks the part by the boundary names below.

mod a;
mod b;
mod c;

/// First name of the second part of the table.
const FIRST_B: &[u8] = b"blacktriangleleft;";
/// First name of the third part of the table.
const FIRST_C: &[u8] = b"nesim;";

/// Finds the value of the named reference that exactly equals `candidate`.
pub(super) fn lookup(candidate: &[u8]) -> Option<(&'static str, &'static str)> {
    let table: &[(&str, &str)] = if candidate < FIRST_B {
        a::NAMES
    } else if candidate < FIRST_C {
        b::NAMES
    } else {
        c::NAMES
    };
    table
        .binary_search_by(|(name, _)| name.as_bytes().cmp(candidate))
        .ok()
        .map(|index| table[index])
}
