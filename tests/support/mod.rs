//! Helpers of the WPT tree construction test.
//!
//! The test reads the html5lib `.dat` case files, parses each input into a tree
//! that is not the DOM, and compares the dump of that tree with the expected
//! dump of the case.

pub mod dat;
pub mod dump;
pub mod tree;
