//! A compact arena tree for the benchmark.
//!
//! The parser writes only through `TreeSink`, so a benchmark can measure it
//! with any tree. This one has the shape a browser document has: nodes in a
//! vector, short names in `Box<str>`, attributes behind one box, and children in
//! a vector. It is small on purpose, because the memory number of a parse is
//! mostly the tree.

use html5lib_parser::{Namespace, TreeSink};

/// Prefix, local name and value of one attribute.
#[derive(Clone)]
struct Attribute {
    prefix: Option<Box<str>>,
    name: Box<str>,
    value: Box<str>,
}

impl Attribute {
    fn matches(&self, prefix: Option<&str>, name: &str) -> bool {
        // An HTML attribute name is almost always already lowercase, so one
        // compare of the bytes answers it; the fold is the slow path.
        let same_name =
            self.name.as_bytes() == name.as_bytes() || self.name.eq_ignore_ascii_case(name);
        same_name && self.prefix.as_deref() == prefix
    }
}

/// An element and its attributes.
struct Element {
    name: Box<str>,
    namespace: Namespace,
    attributes: Option<Box<[Attribute]>>,
}

/// What a node holds.
///
/// The parser reads elements and text back through `TreeSink`; a doctype, a
/// comment and an instruction are only carried, so the bench never reads them.
#[allow(dead_code)]
enum Data {
    Document,
    Element(Element),
    Text(String),
    Comment(String),
    Doctype,
    Instruction(Box<str>, Box<str>),
    Contents,
}

/// One node of the arena.
struct Node {
    data: Data,
    parent: Option<u32>,
    children: Vec<u32>,
}

/// A tree that keeps its nodes in a vector.
#[derive(Default)]
pub struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    /// Returns an empty tree with a document root.
    pub fn new() -> Self {
        let mut tree = Tree::default();
        tree.push(Data::Document);
        tree
    }

    /// Returns the number of nodes, the document root included.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Returns the children of one node, in tree order.
    pub fn children_of(&self, node: u32) -> &[u32] {
        match self.node(node) {
            Some(node) => &node.children,
            None => &[],
        }
    }

    /// Returns the local name of the first attribute of an element.
    pub fn first_attribute_name(&self, node: u32) -> Option<&str> {
        match self.node(node).map(|node| &node.data) {
            Some(Data::Element(element)) => element
                .attributes
                .as_deref()
                .and_then(|attributes| attributes.first())
                .map(|attribute| attribute.name.as_ref()),
            _ => None,
        }
    }

    fn push(&mut self, data: Data) -> u32 {
        self.nodes.push(Node {
            data,
            parent: None,
            children: Vec::new(),
        });
        (self.nodes.len() - 1) as u32
    }

    fn node(&self, node: u32) -> Option<&Node> {
        self.nodes.get(node as usize)
    }

    fn node_mut(&mut self, node: u32) -> Option<&mut Node> {
        self.nodes.get_mut(node as usize)
    }
}

impl TreeSink for Tree {
    type Node = u32;

    fn root(&self) -> Self::Node {
        0
    }

    fn create_element(&mut self, namespace: Namespace, name: &str) -> Self::Node {
        self.push(Data::Element(Element {
            name: name.into(),
            namespace,
            attributes: None,
        }))
    }

    fn create_text(&mut self, text: &str) -> Self::Node {
        // A `String` lets a later append grow the node in place, which is the
        // most common operation on a text node.
        self.push(Data::Text(text.to_owned()))
    }

    fn create_comment(&mut self, text: &str) -> Self::Node {
        self.push(Data::Comment(text.into()))
    }

    fn create_doctype(
        &mut self,
        name: &str,
        public_id: Option<&str>,
        system_id: Option<&str>,
    ) -> Self::Node {
        let _ = (name, public_id, system_id);
        self.push(Data::Doctype)
    }

    fn create_processing_instruction(&mut self, target: &str, data: &str) -> Self::Node {
        self.push(Data::Instruction(target.into(), data.into()))
    }

    fn create_contents(&mut self) -> Self::Node {
        self.push(Data::Contents)
    }

    fn append_child(&mut self, parent: Self::Node, child: Self::Node) -> bool {
        if child == 0 || child == parent {
            return false;
        }
        match self.node(child) {
            Some(node) if node.parent.is_none() => {}
            _ => return false,
        }
        let Some(parent_node) = self.node_mut(parent) else {
            return false;
        };
        parent_node.children.push(child);
        if let Some(child_node) = self.node_mut(child) {
            child_node.parent = Some(parent);
        }
        true
    }

    fn append_text(&mut self, parent: Self::Node, text: &str) -> Option<Self::Node> {
        let last = self
            .node(parent)
            .and_then(|node| node.children.last().copied());
        if let Some(last) = last {
            if let Some(Node {
                data: Data::Text(existing),
                ..
            }) = self.node_mut(last)
            {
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
        match self.node(child) {
            Some(node) if child != 0 && node.parent.is_none() => {}
            _ => return false,
        }
        let Some(parent_node) = self.node_mut(parent) else {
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
        if let Some(child_node) = self.node_mut(child) {
            child_node.parent = Some(parent);
        }
        true
    }

    fn remove_child(&mut self, parent: Self::Node, child: Self::Node) -> bool {
        let Some(parent_node) = self.node_mut(parent) else {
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
        if let Some(child_node) = self.node_mut(child) {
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
        let attribute = Attribute {
            prefix: prefix.map(Into::into),
            name: name.into(),
            value: value.into(),
        };
        let Some(Node {
            data: Data::Element(element),
            ..
        }) = self.node_mut(node)
        else {
            return false;
        };
        let attributes = element.attributes.get_or_insert_with(|| Vec::new().into());
        match attributes
            .iter_mut()
            .find(|existing| existing.matches(prefix, name))
        {
            Some(existing) => *existing = attribute,
            None => {
                let mut owned: Vec<Attribute> = Vec::with_capacity(attributes.len() + 1);
                owned.extend_from_slice(attributes);
                owned.push(attribute);
                *attributes = owned.into_boxed_slice();
            }
        }
        true
    }

    fn parent(&self, node: Self::Node) -> Option<Self::Node> {
        self.node(node).and_then(|node| node.parent)
    }

    fn children(&self, node: Self::Node) -> Vec<Self::Node> {
        self.node(node)
            .map(|node| node.children.clone())
            .unwrap_or_default()
    }

    fn element_name(&self, node: Self::Node) -> Option<&str> {
        match self.node(node).map(|node| &node.data) {
            Some(Data::Element(element)) => Some(&element.name),
            _ => None,
        }
    }

    fn element_namespace(&self, node: Self::Node) -> Option<Namespace> {
        match self.node(node).map(|node| &node.data) {
            Some(Data::Element(element)) => Some(element.namespace),
            _ => None,
        }
    }

    fn attribute(&self, node: Self::Node, name: &str) -> Option<&str> {
        let Some(Node {
            data: Data::Element(element),
            ..
        }) = self.node(node)
        else {
            return None;
        };
        let attributes = element.attributes.as_deref().unwrap_or_default();
        // A page asks for a name it spells the same way, so the compare of the
        // bytes answers it and the fold is the fallback.
        if let Some(exact) = attributes
            .iter()
            .find(|attribute| attribute.name.as_bytes() == name.as_bytes())
        {
            return Some(&exact.value);
        }
        attributes
            .iter()
            .find(|attribute| attribute.name.eq_ignore_ascii_case(name))
            .map(|attribute| attribute.value.as_ref())
    }

    fn attributes(&self, node: Self::Node) -> Vec<(Option<&str>, &str, &str)> {
        match self.node(node).map(|node| &node.data) {
            Some(Data::Element(element)) => element
                .attributes
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|attribute| {
                    (
                        attribute.prefix.as_deref(),
                        attribute.name.as_ref(),
                        attribute.value.as_ref(),
                    )
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn text(&self, node: Self::Node) -> Option<&str> {
        match self.node(node).map(|node| &node.data) {
            Some(Data::Text(text)) => Some(text),
            _ => None,
        }
    }

    fn is_doctype(&self, node: Self::Node) -> bool {
        matches!(self.node(node).map(|node| &node.data), Some(Data::Doctype))
    }

    fn is_contents(&self, node: Self::Node) -> bool {
        matches!(self.node(node).map(|node| &node.data), Some(Data::Contents))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The memory table reads best with a node this small, so a field that
    /// grows the node has to be a measured decision.
    #[test]
    fn node_stays_small() {
        assert_eq!(std::mem::size_of::<Node>(), 72);
        assert_eq!(std::mem::size_of::<Element>(), 40);
    }
}
