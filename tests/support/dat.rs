//! Parser of the html5lib `.dat` tree construction files.
//!
//! A file holds cases separated by a blank line. Each case is a list of
//! sections: `#description`, `#data`, `#errors`, `#new-errors`,
//! `#document-fragment`, `#script-on`, `#script-off` and `#document`. Section
//! text keeps every line of the section, and the blank separator line is
//! removed when a case ends. The rules follow the WPT harness in
//! `html/syntax/parsing/resources/test.js` and the html5lib test data reader.

use std::collections::HashMap;

/// The scripting mode a case expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scripting {
    /// The file gives no scripting requirement.
    Either,
    /// The case expects scripting disabled.
    Off,
    /// The case expects scripting enabled.
    On,
}

/// One parser test case from a `.dat` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    /// Optional `#description` text.
    pub description: Option<String>,
    /// Input HTML from `#data`.
    pub data: String,
    /// Expected tree dump from `#document`.
    pub document: String,
    /// Context element from `#document-fragment`, when the case parses a
    /// fragment.
    pub fragment: Option<String>,
    /// Scripting requirement of the case.
    pub scripting: Scripting,
}

/// Parses one `.dat` file into cases.
#[must_use]
pub fn parse_dat(text: &str) -> Vec<Case> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let last_index = lines.len().saturating_sub(1);

    let mut cases = Vec::new();
    let mut sections: HashMap<String, String> = HashMap::new();
    let mut key: Option<String> = None;
    let mut in_case = false;

    for (index, line) in lines.iter().enumerate() {
        if let Some(heading) = section_heading(line) {
            let starts_case = in_case
                && (heading == "description"
                    || (heading == "data" && key.as_deref() != Some("description")));
            if starts_case {
                if let Some(current) = key.as_deref() {
                    if let Some(section) = sections.get_mut(current) {
                        // Drop the newline that the blank separator line added.
                        if !section.is_empty() {
                            section.pop();
                        }
                    }
                }
                cases.push(build_case(&mut sections));
            }
            in_case = true;
            key = Some(heading.to_owned());
            sections.insert(heading.to_owned(), String::new());
        } else if let Some(current) = key.as_deref() {
            if let Some(section) = sections.get_mut(current) {
                section.push_str(line);
                if index != last_index {
                    section.push('\n');
                }
            }
        }
    }

    if in_case {
        cases.push(build_case(&mut sections));
    }
    cases
}

fn section_heading(line: &str) -> Option<&str> {
    let heading = line.strip_prefix('#')?.trim();
    if heading.is_empty() {
        None
    } else {
        Some(heading)
    }
}

fn build_case(sections: &mut HashMap<String, String>) -> Case {
    let mut take = |name: &str| -> Option<String> {
        sections.remove(name).map(|mut text| {
            if text.ends_with('\n') {
                text.pop();
            }
            text
        })
    };

    let description = take("description");
    let data = take("data").unwrap_or_default();
    let document = take("document").unwrap_or_default();
    let fragment = take("document-fragment");
    // The markers belong to one case, so they are taken like the sections: a
    // `#script-on` case must not make the next case script-on as well.
    let script_off = sections.remove("script-off").is_some();
    let script_on = sections.remove("script-on").is_some();
    let scripting = match (script_off, script_on) {
        (true, _) => Scripting::Off,
        (false, true) => Scripting::On,
        (false, false) => Scripting::Either,
    };
    Case {
        description,
        data,
        document,
        fragment,
        scripting,
    }
}
