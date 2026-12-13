//! A tree that keeps its nodes in a vector.
//!
//! The parser writes only through `TreeSink`, so the cases need no document
//! type: this tree is enough, and it is not the DOM of any browser engine.

use html5lib_parser::{Namespace, TreeSink};

/// What one node of the test tree holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// The root of the tree, where the document children go.
    Document,
    /// An element with its namespace, its name and its attributes.
    Element {
        /// The namespace the parser asked for.
        namespace: Namespace,
        /// The element name, in the case the parser gave.
        name: String,
        /// Prefix, local name and value of each attribute.
        attributes: Vec<(Option<String>, String, String)>,
    },
    /// A text node.
    Text(String),
    /// A comment node.
    Comment(String),
    /// A doctype node.
    Doctype {
        /// The doctype name.
        name: String,
        /// The public identifier, when the input gives one.
        public_id: Option<String>,
        /// The system identifier, when the input gives one.
        system_id: Option<String>,
    },
    /// A processing instruction node.
    ProcessingInstruction {
        /// The target of the instruction.
        target: String,
        /// The data after the target.
        data: String,
    },
    /// The contents container of a `template` element.
    Contents,
}

#[derive(Debug)]
struct Node {
    kind: NodeKind,
    parent: Option<usize>,
    children: Vec<usize>,
}

/// A tree that keeps its nodes in a vector, for the WPT cases.
#[derive(Debug, Default)]
pub struct TestTree {
    nodes: Vec<Node>,
}

impl TestTree {
    /// Returns an empty tree with a document root.
    #[must_use]
    pub fn new() -> Self {
        let mut tree = Self::default();
        tree.push(NodeKind::Document);
        tree
    }

    /// Returns the kind of one node.
    ///
    /// A handle that is not in the tree reads as an empty document, because a
    /// missing node has nothing to show.
    #[must_use]
    pub fn kind(&self, node: usize) -> &NodeKind {
        match self.nodes.get(node) {
            Some(node) => &node.kind,
            None => &NodeKind::Document,
        }
    }

    /// Returns the children of one node.
    #[must_use]
    pub fn children_of(&self, node: usize) -> &[usize] {
        match self.nodes.get(node) {
            Some(node) => &node.children,
            None => &[],
        }
    }

    fn push(&mut self, kind: NodeKind) -> usize {
        self.nodes.push(Node {
            kind,
            parent: None,
            children: Vec::new(),
        });
        self.nodes.len() - 1
    }

    /// Returns the attributes of an element, to change them in place.
    fn attributes_mut(
        &mut self,
        node: usize,
    ) -> Option<&mut Vec<(Option<String>, String, String)>> {
        match self.nodes.get_mut(node) {
            Some(Node {
                kind: NodeKind::Element { attributes, .. },
                ..
            }) => Some(attributes),
            _ => None,
        }
    }
}

impl TreeSink for TestTree {
    type Node = usize;

    fn root(&self) -> Self::Node {
        0
    }

    fn create_element(&mut self, namespace: Namespace, name: &str) -> Self::Node {
        self.push(NodeKind::Element {
            namespace,
            name: name.to_owned(),
            attributes: Vec::new(),
        })
    }

    fn create_text(&mut self, text: &str) -> Self::Node {
        self.push(NodeKind::Text(text.to_owned()))
    }

    fn create_comment(&mut self, text: &str) -> Self::Node {
        self.push(NodeKind::Comment(text.to_owned()))
    }

    fn create_doctype(
        &mut self,
        name: &str,
        public_id: Option<&str>,
        system_id: Option<&str>,
    ) -> Self::Node {
        self.push(NodeKind::Doctype {
            name: name.to_owned(),
            public_id: public_id.map(str::to_owned),
            system_id: system_id.map(str::to_owned),
        })
    }

    fn create_processing_instruction(&mut self, target: &str, data: &str) -> Self::Node {
        self.push(NodeKind::ProcessingInstruction {
            target: target.to_owned(),
            data: data.to_owned(),
        })
    }

    fn create_contents(&mut self) -> Self::Node {
        self.push(NodeKind::Contents)
    }

    fn append_child(&mut self, parent: Self::Node, child: Self::Node) -> bool {
        let Some(child_node) = self.nodes.get(child) else {
            return false;
        };
        if child == 0 || child == parent || child_node.parent.is_some() {
            return false;
        }
        let Some(parent_node) = self.nodes.get_mut(parent) else {
            return false;
        };
        parent_node.children.push(child);
        self.nodes[child].parent = Some(parent);
        true
    }

    fn append_text(&mut self, parent: Self::Node, text: &str) -> Option<Self::Node> {
        let last = self.nodes.get(parent).and_then(|node| node.children.last());
        if let Some(&last) = last {
            if let NodeKind::Text(existing) = &mut self.nodes[last].kind {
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
        let Some(child_node) = self.nodes.get(child) else {
            return false;
        };
        if child == 0 || child == parent || child_node.parent.is_some() {
            return false;
        }
        let Some(parent_node) = self.nodes.get_mut(parent) else {
            return false;
        };
        let Some(position) = parent_node
            .children
            .iter()
            .position(|&candidate| candidate == reference)
        else {
            return false;
        };
        parent_node.children.insert(position, child);
        self.nodes[child].parent = Some(parent);
        true
    }

    fn remove_child(&mut self, parent: Self::Node, child: Self::Node) -> bool {
        let Some(parent_node) = self.nodes.get_mut(parent) else {
            return false;
        };
        let Some(position) = parent_node
            .children
            .iter()
            .position(|&candidate| candidate == child)
        else {
            return false;
        };
        parent_node.children.remove(position);
        if let Some(child_node) = self.nodes.get_mut(child) {
            child_node.parent = None;
        }
        true
    }

    fn set_attribute(
        &mut self,
        node: Self::Node,
        prefix: Option<&str>,
        name: &str,
        value: &str,
    ) -> bool {
        let Some(attributes) = self.attributes_mut(node) else {
            return false;
        };
        let prefix = prefix.map(str::to_owned);
        let entry = (prefix, name.to_owned(), value.to_owned());
        match attributes
            .iter_mut()
            .find(|existing| existing.1 == name && existing.0 == entry.0)
        {
            Some(existing) => *existing = entry,
            None => attributes.push(entry),
        }
        true
    }

    fn parent(&self, node: Self::Node) -> Option<Self::Node> {
        self.nodes.get(node).and_then(|node| node.parent)
    }

    fn children(&self, node: Self::Node) -> Vec<Self::Node> {
        self.children_of(node).to_vec()
    }

    fn element_name(&self, node: Self::Node) -> Option<&str> {
        match self.nodes.get(node).map(|node| &node.kind) {
            Some(NodeKind::Element { name, .. }) => Some(name),
            _ => None,
        }
    }

    fn element_namespace(&self, node: Self::Node) -> Option<Namespace> {
        match self.nodes.get(node).map(|node| &node.kind) {
            Some(NodeKind::Element { namespace, .. }) => Some(*namespace),
            _ => None,
        }
    }

    fn attribute(&self, node: Self::Node, name: &str) -> Option<&str> {
        match self.nodes.get(node).map(|node| &node.kind) {
            Some(NodeKind::Element { attributes, .. }) => attributes
                .iter()
                .find(|(_, local, _)| local.eq_ignore_ascii_case(name))
                .map(|(_, _, value)| value.as_str()),
            _ => None,
        }
    }

    fn attributes(&self, node: Self::Node) -> Vec<(Option<&str>, &str, &str)> {
        match self.nodes.get(node).map(|node| &node.kind) {
            Some(NodeKind::Element { attributes, .. }) => attributes
                .iter()
                .map(|(prefix, name, value)| (prefix.as_deref(), name.as_str(), value.as_str()))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn text(&self, node: Self::Node) -> Option<&str> {
        match self.nodes.get(node).map(|node| &node.kind) {
            Some(NodeKind::Text(text)) => Some(text),
            _ => None,
        }
    }

    fn is_doctype(&self, node: Self::Node) -> bool {
        matches!(
            self.nodes.get(node).map(|node| &node.kind),
            Some(NodeKind::Doctype { .. })
        )
    }

    fn is_contents(&self, node: Self::Node) -> bool {
        matches!(
            self.nodes.get(node).map(|node| &node.kind),
            Some(NodeKind::Contents)
        )
    }
}
