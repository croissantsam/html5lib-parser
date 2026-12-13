//! The html5lib tree construction cases of the Web Platform Tests.
//!
//! The cases live in `tests/tree-construction`, copied unchanged from the WPT
//! revision in `tests/tree-construction/WPT-REVISION`. Each file holds cases;
//! a case gives its input with `#data` and its expected tree with `#document`.
//! The test parses the input into a tree that is not the DOM and compares the
//! dump.
//!
//! A case marked `#script-on` needs the scripting flag and a JavaScript engine
//! to run the script of its input. This crate has the flag but no engine, so
//! the test skips those cases and counts them.

mod support;

use std::path::{Path, PathBuf};

use html5lib_parser::{ParseOptions, parse_fragment_into, parse_into};
use support::dat::{Case, Scripting, parse_dat};
use support::dump::dump;
use support::tree::TestTree;

/// Number of case files. The suite is pinned, so this changes only on purpose.
const FILES: usize = 62;

/// Number of cases in the suite, skipped ones included.
const CASES: usize = 1973;

/// Number of cases that need a JavaScript engine.
const SCRIPTED_CASES: usize = 14;

/// Directory that holds the case files.
fn case_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tree-construction")
}

/// Returns the sorted `.dat` files of the case directory.
fn case_files() -> Vec<PathBuf> {
    let directory = case_directory();
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) => panic!("cannot read {}: {error}", directory.display()),
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "dat"))
        .collect();
    paths.sort();
    paths
}

/// Parses one case and returns the dump of its tree.
fn run_case(case: &Case) -> String {
    // A case either runs with scripting off, or it is skipped as scripted.
    let options = ParseOptions::default();
    let tree = match &case.fragment {
        Some(context) => parse_fragment_into(TestTree::new(), &case.data, context, options),
        None => parse_into(TestTree::new(), &case.data, options),
    };
    dump(&tree)
}

#[test]
fn every_case_of_the_pinned_suite_passes() {
    let paths = case_files();
    assert_eq!(
        paths.len(),
        FILES,
        "the case directory holds {} files instead of {FILES}",
        paths.len()
    );

    let mut cases = 0;
    let mut scripted = 0;
    let mut failures = Vec::new();
    for path in &paths {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => panic!("cannot read {}: {error}", path.display()),
        };
        let file = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("case.dat");
        for (index, case) in parse_dat(&text).iter().enumerate() {
            cases += 1;
            if case.scripting == Scripting::On {
                scripted += 1;
                continue;
            }
            let expected = format!("#document\n{}", case.document);
            let actual = run_case(case);
            if actual != expected {
                failures.push(format!(
                    "{file} case {} (input {:?})\n  expected:\n  {}\n  actual:\n  {}",
                    index + 1,
                    case.data,
                    expected.replace('\n', "\n  "),
                    actual.replace('\n', "\n  ")
                ));
            }
        }
    }

    assert_eq!(
        cases, CASES,
        "the suite holds {cases} cases instead of {CASES}"
    );
    assert_eq!(
        scripted, SCRIPTED_CASES,
        "the suite holds {scripted} scripted cases instead of {SCRIPTED_CASES}"
    );
    assert!(
        failures.is_empty(),
        "{} of {cases} cases failed:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

#[test]
fn the_suite_is_the_pinned_revision() {
    let text = std::fs::read_to_string(case_directory().join("WPT-REVISION"))
        .expect("the case directory names its WPT revision");
    let revision = text.trim();
    assert_eq!(
        revision.len(),
        40,
        "a WPT revision is 40 hex digits: {revision}"
    );
    assert!(
        revision.chars().all(|digit| digit.is_ascii_hexdigit()),
        "a WPT revision is 40 hex digits: {revision}"
    );
}
