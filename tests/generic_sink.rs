//! The parser writes into a tree that is not the DOM.
//!
//! A caller can provide its own `TreeSink`, so the parser does not force a
//! document type on the project that uses it.

use html5lib_parser::{Namespace, ParseOptions, TreeSink, parse_into};

/// One node of a small tree that is not the DOM.
#[derive(Debug)]
struct Node {
    name: Option<String>,
    namespace: Option<Namespace>,
    text: Option<String>,
    doctype: bool,
    contents: bool,
    attributes: Vec<(Option<String>, String, String)>,
    parent: Option<usize>,
    children: Vec<usize>,
}

/// A tree that keeps its nodes in a vector.
#[derive(Debug, Default)]
struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    fn new() -> Self {
        let mut tree = Tree::default();
        tree.nodes.push(Node {
            name: None,
            namespace: None,
            text: None,
            doctype: false,
            contents: false,
            attributes: Vec::new(),
            parent: None,
            children: Vec::new(),
        });
        tree
    }

    fn push(&mut self, node: Node) -> usize {
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    /// Returns the first element named `name` below `node`.
    fn find(&self, node: usize, name: &str) -> Option<usize> {
        self.nodes[node]
            .children
            .iter()
            .find(|&&child| self.nodes[child].name.as_deref() == Some(name))
            .copied()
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
            text: None,
            doctype: false,
            contents: false,
            attributes: Vec::new(),
            parent: None,
            children: Vec::new(),
        })
    }

    fn create_text(&mut self, text: &str) -> Self::Node {
        self.push(Node {
            name: None,
            namespace: None,
            text: Some(text.to_owned()),
            doctype: false,
            contents: false,
            attributes: Vec::new(),
            parent: None,
            children: Vec::new(),
        })
    }

    fn create_comment(&mut self, text: &str) -> Self::Node {
        self.create_text(text)
    }

    fn create_doctype(
        &mut self,
        _name: &str,
        _public_id: Option<&str>,
        _system_id: Option<&str>,
    ) -> Self::Node {
        self.push(Node {
            name: None,
            namespace: None,
            text: None,
            doctype: true,
            contents: false,
            attributes: Vec::new(),
            parent: None,
            children: Vec::new(),
        })
    }

    fn create_processing_instruction(&mut self, _target: &str, _data: &str) -> Self::Node {
        self.create_text("")
    }

    fn create_contents(&mut self) -> Self::Node {
        self.push(Node {
            name: None,
            namespace: None,
            text: None,
            doctype: false,
            contents: true,
            attributes: Vec::new(),
            parent: None,
            children: Vec::new(),
        })
    }

    fn append_child(&mut self, parent: Self::Node, child: Self::Node) -> bool {
        if child == 0 || self.nodes[child].parent.is_some() {
            return false;
        }
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
        true
    }

    fn append_text(&mut self, parent: Self::Node, text: &str) -> Option<Self::Node> {
        if let Some(&last) = self.nodes[parent].children.last() {
            if let Some(existing) = self.nodes[last].text.as_mut() {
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
        if child == 0 || self.nodes[child].parent.is_some() {
            return false;
        }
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
        if self.nodes[node].name.is_none() {
            return false;
        }
        let prefix = prefix.map(str::to_owned);
        let entry = (prefix, name.to_owned(), value.to_owned());
        match self.nodes[node]
            .attributes
            .iter_mut()
            .find(|existing| existing.1 == name)
        {
            Some(existing) => *existing = entry,
            None => self.nodes[node].attributes.push(entry),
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
            .find(|attribute| attribute.1 == name)
            .map(|attribute| attribute.2.as_str())
    }

    fn attributes(&self, node: Self::Node) -> Vec<(Option<&str>, &str, &str)> {
        self.nodes[node]
            .attributes
            .iter()
            .map(|(prefix, name, value)| (prefix.as_deref(), name.as_str(), value.as_str()))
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

#[test]
fn parses_into_a_tree_that_is_not_the_dom() {
    let mut tree = Tree::new();
    parse_into(&mut tree, "<p id=x>hi", ParseOptions::default());

    let html = tree.find(0, "html").expect("html element");
    let body = tree.find(html, "body").expect("body element");
    let p = tree.find(body, "p").expect("p element");
    assert_eq!(tree.attribute(p, "id"), Some("x"));
    let text = tree.children(p);
    assert_eq!(text.len(), 1);
    assert_eq!(tree.text(text[0]), Some("hi"));
    assert_eq!(tree.element_namespace(html), Some(Namespace::Html));
}

#[test]
fn a_table_goes_into_the_sink() {
    let mut tree = Tree::new();
    parse_into(
        &mut tree,
        "<table><tr><td>a</td></tr></table>",
        ParseOptions::default(),
    );

    let html = tree.find(0, "html").expect("html element");
    let body = tree.find(html, "body").expect("body element");
    let table = tree.find(body, "table").expect("table element");
    let tbody = tree.find(table, "tbody").expect("implied tbody");
    let row = tree.find(tbody, "tr").expect("row");
    let cell = tree.find(row, "td").expect("cell");
    assert_eq!(tree.children(cell).len(), 1);
}
