//! Tree dump in the `.dat` `#document` format.
//!
//! Each node is one line: a `|`, then two spaces per ancestor level, then the
//! node. The document root itself is `#document`; its children are indented by
//! one space, their children by three, and so on. Attributes follow their
//! element on their own lines, sorted by name. These are the rules of the WPT
//! harness at `html/syntax/parsing/resources/test.js`.

use html5lib_parser::Namespace;
use std::fmt::Write as _;

use super::tree::{NodeKind, TestTree};

/// Dumps a test tree in the `.dat` expected tree format.
///
/// The first line is the `#document` marker, as in the WPT harness. The
/// `#document` section of a case file holds only the lines below it, so a
/// comparison prepends the marker to the expected text.
#[must_use]
pub fn dump(tree: &TestTree) -> String {
    let mut lines = Vec::new();
    walk(tree, 0, 0, &mut lines);
    lines.join("\n")
}

fn walk(tree: &TestTree, node: usize, depth: usize, lines: &mut Vec<String>) {
    // The document root gets no padding; a direct child gets one space.
    let pad = " ".repeat(depth.saturating_sub(1) * 2 + usize::from(depth > 0));
    let inner = " ".repeat(depth * 2 + 1);

    let kind = tree.kind(node);
    if depth == 0 {
        lines.push("#document".to_owned());
        for child in tree.children_of(node) {
            walk(tree, *child, depth + 1, lines);
        }
        return;
    }

    let mut line = String::new();
    match kind {
        NodeKind::Document => {}
        NodeKind::Doctype {
            name,
            public_id,
            system_id,
        } => {
            let public = public_id.as_deref().unwrap_or("");
            let system = system_id.as_deref().unwrap_or("");
            if public.is_empty() && system.is_empty() {
                let _ = write!(line, "<!DOCTYPE {name}>");
            } else {
                let _ = write!(line, "<!DOCTYPE {name} \"{public}\" \"{system}\">");
            }
        }
        NodeKind::Element {
            namespace, name, ..
        } => {
            let prefix = match namespace {
                Namespace::Html => "",
                Namespace::Svg => "svg ",
                Namespace::MathMl => "math ",
            };
            let _ = write!(line, "<{prefix}{name}>");
        }
        NodeKind::Text(text) => {
            let _ = write!(line, "\"{text}\"");
        }
        NodeKind::Comment(text) => {
            let _ = write!(line, "<!-- {text} -->");
        }
        NodeKind::Contents => {
            let _ = write!(line, "content");
        }
        NodeKind::ProcessingInstruction { target, data } => {
            let _ = write!(line, "<?{target} {data}?>");
        }
    }
    lines.push(format!("|{pad}{line}"));

    if let NodeKind::Element { attributes, .. } = kind {
        let mut attributes: Vec<(String, &str)> = attributes
            .iter()
            .map(|(prefix, name, value)| {
                // A namespaced attribute keeps its prefix apart, and the dump
                // joins the two with a space: `xlink href`.
                let name = match prefix {
                    Some(prefix) => format!("{prefix} {name}"),
                    None => name.clone(),
                };
                (name, value.as_str())
            })
            .collect();
        attributes.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        for (name, value) in attributes {
            lines.push(format!("|{inner}{name}=\"{value}\""));
        }
    }

    for child in tree.children_of(node) {
        walk(tree, *child, depth + 1, lines);
    }
}

#[cfg(test)]
mod tests {
    use super::dump;
    use html5lib_parser::{ParseOptions, parse_fragment_into, parse_into};

    use crate::support::tree::TestTree;

    fn document(input: &str) -> String {
        dump(&parse_into(TestTree::new(), input, ParseOptions::default()))
    }

    #[test]
    fn dumps_implied_structure_and_text() {
        assert_eq!(
            document("<p>One<p>Two"),
            "#document\n| <html>\n|   <head>\n|   <body>\n|     <p>\n|       \"One\"\n\
             |     <p>\n|       \"Two\""
        );
    }

    #[test]
    fn dumps_doctype_comments_and_attributes() {
        assert_eq!(
            document("<!DOCTYPE html><!-- c --><p id=x class=y>"),
            "#document\n| <!DOCTYPE html>\n| <!--  c  -->\n| <html>\n|   <head>\n|   <body>\n\
             |     <p>\n|       class=\"y\"\n|       id=\"x\""
        );
    }

    #[test]
    fn dumps_foreign_content_with_its_namespace() {
        assert_eq!(
            document("<svg><x><foreignObject><p>"),
            "#document\n| <html>\n|   <head>\n|   <body>\n|     <svg svg>\n\
             |       <svg x>\n|         <svg foreignObject>\n|           <p>"
        );
        assert_eq!(
            document("<svg xlink:href=foo xml:lang=en>"),
            "#document\n| <html>\n|   <head>\n|   <body>\n|     <svg svg>\n\
             |       xlink href=\"foo\"\n|       xml lang=\"en\""
        );
    }

    #[test]
    fn dumps_a_fragment_under_its_own_root() {
        let tree = parse_fragment_into(TestTree::new(), "<b>x", "div", ParseOptions::default());
        assert_eq!(dump(&tree), "#document\n| <b>\n|   \"x\"");
    }

    #[test]
    fn dumps_templates_and_processing_instructions() {
        assert_eq!(
            document("<template><p></template>"),
            "#document\n| <html>\n|   <head>\n|     <template>\n|       content\n\
             |         <p>\n|   <body>"
        );
        assert_eq!(
            document("<body></body><?x>"),
            "#document\n| <html>\n|   <head>\n|   <body>\n|   <?x ?>"
        );
    }
}
