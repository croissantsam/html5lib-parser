//! A compact arena tree for the benchmark.
//!
//! The parser writes only through `TreeSink`, so a benchmark can measure it
//! with any tree. This one has the shape a browser document has: nodes in a
//! vector, names shared through one table of the thread, attributes behind one
//! box, and children in a vector. It is small on purpose, because the memory
//! number of a parse is mostly the tree.

use std::cell::RefCell;
use std::rc::Rc;

use html5lib_parser::Namespace;

mod sink;

/// How many names the shared table keeps. It is a power of two, because the
/// hash picks a slot with a mask.
const NAME_CAPACITY: usize = 1024;

thread_local! {
    /// The element and attribute names of the current thread.
    static NAMES: RefCell<NameTable> = RefCell::new(NameTable::default());
}

/// Returns a hash of `name`, mixing one byte at a time (FNV-1a).
fn name_hash(name: &str) -> usize {
    let mut hash: usize = 0xcbf2_9ce4_8422_2325;
    for byte in name.bytes() {
        hash ^= usize::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// The shared names of one thread.
///
/// A page repeats a few names many times and a name is the same text in every
/// tree, so one table serves them all: a new element then pays a hash and a
/// compare instead of an allocation.
#[derive(Default)]
struct NameTable {
    slots: Vec<Option<Rc<str>>>,
    filled: usize,
}

impl NameTable {
    /// Returns the shared name for `text`, and adds it when it is new.
    ///
    /// The slots are open addressing with one step of linear probing: a page
    /// has a few dozen names, so a name usually sits in the first slot the hash
    /// picks. A table that fills up starts again empty, so a program that walks
    /// through many pages keeps sharing and keeps the table bounded: the names
    /// already handed out stay alive through their nodes.
    fn shared(&mut self, text: &str) -> Rc<str> {
        if self.slots.is_empty() {
            self.slots = vec![None; NAME_CAPACITY];
        }
        if self.filled == NAME_CAPACITY {
            self.slots.fill(None);
            self.filled = 0;
        }
        let mask = NAME_CAPACITY - 1;
        let mut index = name_hash(text) & mask;
        for _ in 0..NAME_CAPACITY {
            match &self.slots[index] {
                Some(existing) if existing.len() == text.len() && &**existing == text => {
                    return Rc::clone(existing);
                }
                Some(_) => index = (index + 1) & mask,
                None => {
                    let name: Rc<str> = Rc::from(text);
                    self.slots[index] = Some(Rc::clone(&name));
                    self.filled += 1;
                    return name;
                }
            }
        }
        Rc::from(text)
    }
}

/// Returns the shared name for `text`.
fn shared_name(text: &str) -> Rc<str> {
    NAMES.with(|names| names.borrow_mut().shared(text))
}

/// Prefix, local name and value of one attribute.
#[derive(Clone)]
struct Attribute {
    prefix: Option<Rc<str>>,
    name: Rc<str>,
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
    name: Rc<str>,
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
                .map(|attribute| &*attribute.name),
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
