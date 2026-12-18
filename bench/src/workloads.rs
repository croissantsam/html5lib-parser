//! Workloads of the benchmark and their input readers.

use std::path::{Path, PathBuf};

use super::dat;

/// One input of the benchmark.
pub(super) struct Workload {
    pub(super) name: String,
    pub(super) inputs: Vec<String>,
}

impl Workload {
    pub(super) fn bytes(&self) -> usize {
        self.inputs.iter().map(String::len).sum()
    }
}

/// Reads every case of the WPT html5lib tree construction suite.
///
/// The inputs are the `#data` of the cases. A fragment case is parsed as a
/// document here: the context element would change the tree, not the work, and
/// every parser of the bench gets the same text.
pub(super) fn wpt_cases() -> Vec<String> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/tree-construction");
    let entries = match std::fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("warning: cannot read {}: {error}", directory.display());
            return Vec::new();
        }
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "dat"))
        .collect();
    paths.sort();
    let mut inputs = Vec::new();
    for path in paths {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for case in dat::parse_dat(&text) {
            inputs.push(case.data);
        }
    }
    inputs
}

/// Reads every `.html` file below `dir` into memory.
pub(super) fn read_corpus(dir: &Path) -> Vec<String> {
    let mut inputs = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "html") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if !text.is_empty() {
                        inputs.push(text);
                    }
                }
            }
        }
    }
    inputs.sort();
    inputs
}

/// A page shaped like a news article: text, links, lists, images, tables.
pub(super) fn article() -> String {
    let mut html = String::from("<!DOCTYPE html>\n<html><head><meta charset=utf-8>");
    html.push_str("<title>A long article</title></head><body><div class=page>");
    for section in 0..40 {
        html.push_str(&format!(
            "<section id=s{section}><h2>Section {section}</h2><p>"
        ));
        for sentence in 0..12 {
            html.push_str(&format!(
                "Text {sentence} with <a href=\"/p/{section}/{sentence}\">a link</a>, \
                 <em>emphasis</em>, <strong>weight</strong> and <code>code</code>. "
            ));
        }
        html.push_str("</p><ul>");
        for item in 0..10 {
            html.push_str(&format!("<li>Item {item} with <b>bold</b> text</li>"));
        }
        html.push_str("</ul></section>");
    }
    html.push_str("</div></body></html>\n");
    html
}

/// Misnested formatting elements: the adoption agency runs on every close.
pub(super) fn adoption_agency() -> String {
    let mut html = String::from("<div>");
    for _ in 0..2000 {
        html.push_str("<b><i><u><s>text</b></i></u></s>");
    }
    html.push_str("</div>");
    html
}

/// A table with many rows and cells.
pub(super) fn table() -> String {
    let mut html = String::from("<table><tbody>");
    for row in 0..2000 {
        html.push_str("<tr>");
        for cell in 0..10 {
            html.push_str(&format!("<td>r{row}c{cell}</td>"));
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table>");
    html
}

/// Deeply nested elements. The depth comes from `BENCH_DEPTH`, so the scaling
/// of the parser can be measured.
pub(super) fn nested() -> String {
    let depth: usize = std::env::var("BENCH_DEPTH")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(500);
    let mut html = String::new();
    for _ in 0..depth {
        html.push_str("<div><span><em>");
    }
    html.push_str("deep");
    for _ in 0..depth {
        html.push_str("</em></span></div>");
    }
    html
}

pub(super) fn corpus_directory() -> PathBuf {
    if let Some(directory) = std::env::var_os("BENCH_CORPUS") {
        return PathBuf::from(directory);
    }
    let candidates = [
        "../../../../tests/wpt/dom",
        "../../../tests/wpt/dom",
        "../../tests/wpt/dom",
    ];
    candidates
        .iter()
        .map(PathBuf::from)
        .find(|directory| directory.is_dir())
        .unwrap_or_else(|| PathBuf::from("tests/wpt/dom"))
}
