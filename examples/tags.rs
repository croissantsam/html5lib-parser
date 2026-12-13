//! Parse a page into a tree of its own, and print its elements.
//!
//! The parser writes into any type that implements `TreeSink`, so this example
//! keeps the nodes in a vector and reads nothing else back. Run it with:
//!
//! ```sh
//! cargo run --example tags
//! ```

use html5lib_parser::{Namespace, ParseOptions, TreeSink, parse_fragment_into, parse_into};

/// One node of the example tree.
///
/// A comment, a doctype, an instruction and a contents node carry nothing the
/// parser reads back, so their fields stay empty.
#[derive(Debug, Default)]
struct Node {
    name: Option<String>,
    namespace: Option<Namespace>,
    text: Option<String>,
    attributes: Vec<(Option<String>, String, String)>,
    doctype: bool,
    contents: bool,
    parent: Option<usize>,
    children: Vec<usize>,
}

/// The tree: nodes in a vector, the document at index 0.
#[derive(Debug, Default)]
struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    fn new() -> Self {
        Tree {
            nodes: vec![Node::default()],
        }
    }

    fn push(&mut self, node: Node) -> usize {
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    /// Prints the element names, indented by depth.
    fn print(&self, node: usize, depth: usize) {
        let current = &self.nodes[node];
        if let Some(name) = &current.name {
            println!("{}{name}", "  ".repeat(depth));
        }
        for &child in &current.children {
            self.print(child, depth + 1);
        }
    }
}

impl TreeSink for Tree {
    type Node = usize;

    fn root(&self) -> Self::Node {
        0
    }

    fn create_element(&mut self, namespace: Namespace, name: &str) -> Self::Node {
        self.push(Node {
            name: Some(name.to_owned()),
            namespace: Some(namespace),
            ..Node::default()
        })
    }

    fn create_text(&mut self, text: &str) -> Self::Node {
        self.push(Node {
            text: Some(text.to_owned()),
            ..Node::default()
        })
    }

    fn create_comment(&mut self, _text: &str) -> Self::Node {
        self.push(Node::default())
    }

    fn create_doctype(
        &mut self,
        _name: &str,
        _public_id: Option<&str>,
        _system_id: Option<&str>,
    ) -> Self::Node {
        self.push(Node {
            doctype: true,
            ..Node::default()
        })
    }

    fn create_processing_instruction(&mut self, _target: &str, _data: &str) -> Self::Node {
        self.push(Node::default())
    }

    fn create_contents(&mut self) -> Self::Node {
        self.push(Node {
            contents: true,
            ..Node::default()
        })
    }

    fn append_child(&mut self, parent: Self::Node, child: Self::Node) -> bool {
        if self.nodes[child].parent.is_some() {
            return false;
        }
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
        true
    }

    fn append_text(&mut self, parent: Self::Node, text: &str) -> Option<Self::Node> {
        let last = self.nodes[parent].children.last().copied();
        if let Some(last) = last {
            if let Some(existing) = &mut self.nodes[last].text {
                existing.push_str(text);
                return Some(last);
            }
        }
        let child = self.create_text(text);
        self.append_child(parent, child).then_some(child)
    }

    fn insert_before(
        &mut self,
        parent: Self::Node,
        child: Self::Node,
        reference: Option<Self::Node>,
    ) -> bool {
        let Some(reference) = reference else {
            return self.append_child(parent, child);
        };
        let Some(position) = self.nodes[parent]
            .children
            .iter()
            .position(|&candidate| candidate == reference)
        else {
            return false;
        };
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.insert(position, child);
        true
    }

    fn remove_child(&mut self, parent: Self::Node, child: Self::Node) -> bool {
        let Some(position) = self.nodes[parent]
            .children
            .iter()
            .position(|&candidate| candidate == child)
        else {
            return false;
        };
        self.nodes[parent].children.remove(position);
        self.nodes[child].parent = None;
        true
    }

    fn set_attribute(
        &mut self,
        node: Self::Node,
        prefix: Option<&str>,
        name: &str,
        value: &str,
    ) -> bool {
        let attributes = &mut self.nodes[node].attributes;
        let attribute = (prefix.map(str::to_owned), name.to_owned(), value.to_owned());
        match attributes
            .iter_mut()
            .find(|existing| existing.1 == name && existing.0.as_deref() == prefix)
        {
            Some(existing) => *existing = attribute,
            None => attributes.push(attribute),
        }
        true
    }

    fn parent(&self, node: Self::Node) -> Option<Self::Node> {
        self.nodes[node].parent
    }

    fn children(&self, node: Self::Node) -> Vec<Self::Node> {
        self.nodes[node].children.clone()
    }

    fn element_name(&self, node: Self::Node) -> Option<&str> {
        self.nodes[node].name.as_deref()
    }

    fn element_namespace(&self, node: Self::Node) -> Option<Namespace> {
        self.nodes[node].namespace
    }

    fn attribute(&self, node: Self::Node, name: &str) -> Option<&str> {
        self.nodes[node]
            .attributes
            .iter()
            .find(|attribute| attribute.1.eq_ignore_ascii_case(name))
            .map(|attribute| attribute.2.as_str())
    }

    fn attributes(&self, node: Self::Node) -> Vec<(Option<&str>, &str, &str)> {
        self.nodes[node]
            .attributes
            .iter()
            .map(|attribute| {
                (
                    attribute.0.as_deref(),
                    attribute.1.as_str(),
                    attribute.2.as_str(),
                )
            })
            .collect()
    }

    fn text(&self, node: Self::Node) -> Option<&str> {
        self.nodes[node].text.as_deref()
    }

    fn is_doctype(&self, node: Self::Node) -> bool {
        self.nodes[node].doctype
    }

    fn is_contents(&self, node: Self::Node) -> bool {
        self.nodes[node].contents
    }
}

fn main() {
    let page = "<!DOCTYPE html><h1 id=title>Hi</h1><p>One <b>bold</b> word</p>";
    let tree = parse_into(Tree::new(), page, ParseOptions::default());
    println!("a whole page:");
    tree.print(0, 0);

    // A fragment is the content of one element, as the `innerHTML` setter reads
    // it. The context is the element around the text, here a `ul`.
    let tree = parse_fragment_into(Tree::new(), "<li>one<li>two", "ul", ParseOptions::default());
    println!("the content of a ul:");
    tree.print(0, 0);
}
