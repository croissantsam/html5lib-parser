//! The document tree that the parser writes into.
//!
//! The parser keeps no tree of its own. It creates nodes through a
//! [`TreeSink`], attaches them, and reads back the names and the text it needs.
//! `zip-dom` provides one sink, its `Document`; a project with its own tree
//! implements the trait too, and the parser fills any tree.
//!
//! The trait is the interface between the parser and a tree. It grows only
//! when the tree builder needs a new operation.

/// The namespace of an element.
///
/// The parser has its own copy of this type, so that it does not depend on the
/// node types of the tree it fills. A sink converts it to its own namespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Namespace {
    /// The HTML namespace.
    Html,
    /// The SVG namespace.
    Svg,
    /// The MathML namespace.
    MathMl,
}

/// A document tree that the parser writes into.
///
/// A sink owns its nodes. The parser only holds [`TreeSink::Node`] handles,
/// which must stay valid while the tree lives and must compare by identity.
/// A sink that refuses an operation returns `false`, and the parser drops that
/// operation: HTML parsing is error tolerant.
pub trait TreeSink {
    /// The handle of one node in the tree.
    type Node: Copy + Eq;

    /// Returns the node that receives the children of the document.
    fn root(&self) -> Self::Node;

    /// Creates an element in `namespace`.
    fn create_element(&mut self, namespace: Namespace, name: &str) -> Self::Node;

    /// Creates a text node.
    fn create_text(&mut self, text: &str) -> Self::Node;

    /// Creates a comment node.
    fn create_comment(&mut self, text: &str) -> Self::Node;

    /// Creates a doctype node.
    fn create_doctype(
        &mut self,
        name: &str,
        public_id: Option<&str>,
        system_id: Option<&str>,
    ) -> Self::Node;

    /// Creates a processing instruction node.
    fn create_processing_instruction(&mut self, target: &str, data: &str) -> Self::Node;

    /// Creates the contents container of a `template` element.
    ///
    /// A fragment parse uses the same container kind for its context clone.
    fn create_contents(&mut self) -> Self::Node;

    /// Appends `child` to `parent`.
    fn append_child(&mut self, parent: Self::Node, child: Self::Node) -> bool;

    /// Appends text to `parent` and returns the node that holds it.
    ///
    /// A sink may merge the text with a trailing text node, so the returned
    /// node is not always a new one.
    fn append_text(&mut self, parent: Self::Node, text: &str) -> Option<Self::Node>;

    /// Inserts `child` into `parent` before `reference`; `None` appends.
    fn insert_before(
        &mut self,
        parent: Self::Node,
        child: Self::Node,
        reference: Option<Self::Node>,
    ) -> bool;

    /// Unlinks `child` from `parent` and keeps the node, so it can attach
    /// again.
    fn remove_child(&mut self, parent: Self::Node, child: Self::Node) -> bool;

    /// Sets an attribute and keeps the case of `name`.
    ///
    /// The parser gives the case that the element kind needs, so an SVG
    /// `viewBox` and an HTML `viewbox` both arrive as the caller wrote them.
    fn set_attribute(
        &mut self,
        node: Self::Node,
        prefix: Option<&str>,
        name: &str,
        value: &str,
    ) -> bool;

    /// Returns the parent of a node.
    fn parent(&self, node: Self::Node) -> Option<Self::Node>;

    /// Returns the children of a node, in tree order.
    fn children(&self, node: Self::Node) -> Vec<Self::Node>;

    /// Returns the element name of a node, when it is an element.
    fn element_name(&self, node: Self::Node) -> Option<&str>;

    /// Returns the namespace of an element, when the node is an element.
    fn element_namespace(&self, node: Self::Node) -> Option<Namespace>;

    /// Returns the value of an attribute of an element.
    ///
    /// The lookup ignores ASCII case and matches the local name.
    fn attribute(&self, node: Self::Node, name: &str) -> Option<&str>;

    /// Returns the attributes of an element, in insertion order.
    ///
    /// Each entry is the namespace prefix, the local name and the value. The
    /// parser copies them when it clones an element.
    fn attributes(&self, node: Self::Node) -> Vec<(Option<&str>, &str, &str)>;

    /// Returns the text of a text node, when the node is a text node.
    fn text(&self, node: Self::Node) -> Option<&str>;

    /// Returns `true` when the node is a doctype.
    fn is_doctype(&self, node: Self::Node) -> bool;

    /// Returns `true` when the node is a template contents container.
    fn is_contents(&self, node: Self::Node) -> bool;

    /// Notes whether the parsed document is in quirks mode.
    fn set_quirks(&mut self, _quirks: bool) {}

    /// Returns `true` when the sink stopped the parse, such as after the
    /// insertion point of a streaming parse became invalid.
    fn stream_halted(&self) -> bool {
        false
    }

    /// Returns `true` when a streaming parser must yield after a DOM write so
    /// the caller can run custom element reactions before the next step.
    fn stream_checkpoint(&self) -> bool {
        false
    }

    /// Finishes a streaming template element after its end tag.
    ///
    /// A sink that patches or redirects the content of a template cleans its
    /// bookkeeping here. The default does nothing.
    fn stream_finish_template(&mut self, _template: Self::Node) {}

    /// Returns the parser namespace for the contents of `template`.
    ///
    /// A `<template for>` element gets the namespace of its patch target. A
    /// sink that does not patch templates keeps the HTML namespace.
    fn template_content_namespace(&mut self, _template: Self::Node) -> Namespace {
        Namespace::Html
    }

    /// Records the parser namespace of a template contents node.
    fn set_template_namespace(&mut self, _contents: Self::Node, _namespace: Namespace) {}

    /// Returns the parser namespace recorded for a template contents node.
    fn template_namespace(&self, _contents: Self::Node) -> Option<Namespace> {
        None
    }

    /// Notes a form-associated element that the parser associated with a form.
    ///
    /// The parser calls this after it creates an element while a `form` start
    /// tag is the document form, even when the form is not an ancestor of the
    /// element. The default does nothing.
    fn associate_form_control(&mut self, _control: Self::Node, _form: Self::Node) {}

    /// Notes a script element that the input left open at the end of a parse.
    ///
    /// The standard marks such a script as already started, so it never runs.
    /// The default does nothing.
    fn script_unclosed(&mut self, _script: Self::Node) {}
}

/// A mutable reference to a sink is a sink, so a parser can write into a tree
/// that the caller owns.
impl<T: TreeSink> TreeSink for &mut T {
    type Node = T::Node;

    fn root(&self) -> Self::Node {
        T::root(&**self)
    }

    fn create_element(&mut self, namespace: Namespace, name: &str) -> Self::Node {
        T::create_element(&mut **self, namespace, name)
    }

    fn create_text(&mut self, text: &str) -> Self::Node {
        T::create_text(&mut **self, text)
    }

    fn create_comment(&mut self, text: &str) -> Self::Node {
        T::create_comment(&mut **self, text)
    }

    fn create_doctype(
        &mut self,
        name: &str,
        public_id: Option<&str>,
        system_id: Option<&str>,
    ) -> Self::Node {
        T::create_doctype(&mut **self, name, public_id, system_id)
    }

    fn create_processing_instruction(&mut self, target: &str, data: &str) -> Self::Node {
        T::create_processing_instruction(&mut **self, target, data)
    }

    fn create_contents(&mut self) -> Self::Node {
        T::create_contents(&mut **self)
    }

    fn append_child(&mut self, parent: Self::Node, child: Self::Node) -> bool {
        T::append_child(&mut **self, parent, child)
    }

    fn append_text(&mut self, parent: Self::Node, text: &str) -> Option<Self::Node> {
        T::append_text(&mut **self, parent, text)
    }

    fn insert_before(
        &mut self,
        parent: Self::Node,
        child: Self::Node,
        reference: Option<Self::Node>,
    ) -> bool {
        T::insert_before(&mut **self, parent, child, reference)
    }

    fn remove_child(&mut self, parent: Self::Node, child: Self::Node) -> bool {
        T::remove_child(&mut **self, parent, child)
    }

    fn set_attribute(
        &mut self,
        node: Self::Node,
        prefix: Option<&str>,
        name: &str,
        value: &str,
    ) -> bool {
        T::set_attribute(&mut **self, node, prefix, name, value)
    }

    fn parent(&self, node: Self::Node) -> Option<Self::Node> {
        T::parent(&**self, node)
    }

    fn children(&self, node: Self::Node) -> Vec<Self::Node> {
        T::children(&**self, node)
    }

    fn element_name(&self, node: Self::Node) -> Option<&str> {
        T::element_name(&**self, node)
    }

    fn element_namespace(&self, node: Self::Node) -> Option<Namespace> {
        T::element_namespace(&**self, node)
    }

    fn attribute(&self, node: Self::Node, name: &str) -> Option<&str> {
        T::attribute(&**self, node, name)
    }

    fn attributes(&self, node: Self::Node) -> Vec<(Option<&str>, &str, &str)> {
        T::attributes(&**self, node)
    }

    fn text(&self, node: Self::Node) -> Option<&str> {
        T::text(&**self, node)
    }

    fn is_doctype(&self, node: Self::Node) -> bool {
        T::is_doctype(&**self, node)
    }

    fn is_contents(&self, node: Self::Node) -> bool {
        T::is_contents(&**self, node)
    }

    fn associate_form_control(&mut self, control: Self::Node, form: Self::Node) {
        T::associate_form_control(&mut **self, control, form)
    }

    fn stream_halted(&self) -> bool {
        T::stream_halted(&**self)
    }

    fn stream_checkpoint(&self) -> bool {
        T::stream_checkpoint(&**self)
    }

    fn stream_finish_template(&mut self, template: Self::Node) {
        T::stream_finish_template(&mut **self, template);
    }

    fn template_content_namespace(&mut self, template: Self::Node) -> Namespace {
        T::template_content_namespace(&mut **self, template)
    }

    fn set_template_namespace(&mut self, contents: Self::Node, namespace: Namespace) {
        T::set_template_namespace(&mut **self, contents, namespace);
    }

    fn template_namespace(&self, contents: Self::Node) -> Option<Namespace> {
        T::template_namespace(&**self, contents)
    }

    fn script_unclosed(&mut self, script: Self::Node) {
        T::script_unclosed(&mut **self, script);
    }
}
