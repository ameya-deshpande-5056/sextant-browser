//! HTML5 parser integration (`html5ever`) targeting [`sextant_dom_arena::Document`].
//!
//! Pure safe Rust — zero `unsafe` blocks.

use std::borrow::Cow;
use std::cell::{Ref, RefCell};
use std::collections::HashMap;

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElemName, ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, LocalName, Namespace, QualName, parse_document};
use sextant_dom_arena::{Document, NodeId};

/// Extra HTML5 node payload stored alongside [`sextant_dom_arena::Document`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeData {
    /// Document root node.
    Document,
    /// DocumentFragment node (used for `<template>` contents so they stay outside live DOM).
    DocumentFragment,
    /// `<!doctype ...>` node.
    Doctype {
        /// Doctype name (e.g. `"html"`).
        name: String,
    },
    /// HTML/SVG/MathML element node.
    Element {
        /// Local tag name (e.g. `"div"`).
        tag: String,
        /// Ordered `(name, value)` attributes.
        attrs: Vec<(String, String)>,
    },
    /// Text node (adjacent text nodes merged per HTML5 rules).
    Text(String),
    /// Comment node (`<!-- ... -->`).
    Comment(String),
}

/// Parsed HTML document backed by [`sextant_dom_arena::Document`].
#[derive(Debug)]
pub struct ParsedDocument {
    arena: Document,
    data: HashMap<NodeId, NodeData>,
    template_contents: HashMap<NodeId, NodeId>,
    element_namespaces: HashMap<NodeId, String>,
    attr_namespaces: HashMap<(NodeId, String), String>,
    root: NodeId,
    quirks_mode: QuirksMode,
}

impl ParsedDocument {
    /// Returns the underlying [`sextant_dom_arena::Document`] arena.
    #[must_use]
    pub const fn arena(&self) -> &Document {
        &self.arena
    }

    /// Returns the document root [`NodeId`].
    #[must_use]
    pub const fn root(&self) -> NodeId {
        self.root
    }

    /// Returns the parsed quirks mode.
    #[must_use]
    pub const fn quirks_mode(&self) -> QuirksMode {
        self.quirks_mode
    }

    /// Returns the isolated DocumentFragment [`NodeId`] holding a `<template>`'s contents.
    #[must_use]
    pub fn template_contents(&self, template_id: NodeId) -> Option<NodeId> {
        self.template_contents.get(&template_id).copied()
    }

    /// Returns the XML/HTML namespace URI for element `id` (e.g. HTML, SVG, or MathML).
    #[must_use]
    pub fn element_namespace(&self, id: NodeId) -> Option<&str> {
        self.element_namespaces.get(&id).map(String::as_str)
    }

    /// Returns the namespace URI for attribute `name` on element `id`, if non-empty.
    #[must_use]
    pub fn attr_namespace(&self, id: NodeId, name: &str) -> Option<&str> {
        self.attr_namespaces
            .get(&(id, name.to_ascii_lowercase()))
            .map(String::as_str)
    }

    /// Returns the [`NodeData`] for `id`.
    #[must_use]
    pub fn node_data(&self, id: NodeId) -> Option<&NodeData> {
        self.data.get(&id)
    }

    /// Iterates over all `(NodeId, &NodeData)` pairs in the document.
    pub fn all_nodes(&self) -> impl Iterator<Item = (NodeId, &NodeData)> {
        self.data.iter().map(|(&id, data)| (id, data))
    }

    /// Returns the value of attribute `name` on element `id`.
    #[must_use]
    pub fn attr(&self, id: NodeId, name: &str) -> Option<&str> {
        match self.data.get(&id)? {
            NodeData::Element { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str()),
            _ => None,
        }
    }

    /// Finds the first element with matching local tag name (DFS preorder from root).
    #[must_use]
    pub fn find_by_tag(&self, tag: &str) -> Option<NodeId> {
        self.find_all_by_tag(tag).into_iter().next()
    }

    /// Finds all elements with matching local tag name (DFS preorder from root).
    #[must_use]
    pub fn find_all_by_tag(&self, tag: &str) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![self.root];
        while let Some(id) = stack.pop() {
            if let Some(NodeData::Element { tag: t, .. }) = self.data.get(&id)
                && t.eq_ignore_ascii_case(tag)
            {
                out.push(id);
            }
            if let Some(node) = self.arena.get(id) {
                for &child in node.children.iter().rev() {
                    stack.push(child);
                }
            }
        }
        out
    }

    /// Concatenates all descendant text node contents under `id` in document order.
    #[must_use]
    pub fn text_content(&self, id: NodeId) -> String {
        let mut out = String::new();
        let mut stack = vec![id];
        while let Some(cur) = stack.pop() {
            if let Some(NodeData::Text(t)) = self.data.get(&cur) {
                out.push_str(t);
            }
            if let Some(node) = self.arena.get(cur) {
                for &child in node.children.iter().rev() {
                    stack.push(child);
                }
            }
        }
        out
    }
}

struct ArenaSinkState {
    arena: Document,
    data: HashMap<NodeId, NodeData>,
    template_contents: HashMap<NodeId, NodeId>,
    attr_namespaces: HashMap<(NodeId, String), String>,
    root: NodeId,
    quirks_mode: QuirksMode,
}

impl ArenaSinkState {
    fn new() -> Self {
        let mut arena = Document::new();
        let root = arena.create_node("#document");
        arena.set_root(Some(root));
        let mut data = HashMap::new();
        data.insert(root, NodeData::Document);
        Self {
            arena,
            data,
            template_contents: HashMap::new(),
            attr_namespaces: HashMap::new(),
            root,
            quirks_mode: QuirksMode::NoQuirks,
        }
    }

    fn alloc(&mut self, label: &str, node_data: NodeData) -> NodeId {
        let id = self.arena.create_node(label);
        self.data.insert(id, node_data);
        id
    }

    fn append_node(&mut self, parent: NodeId, child: NodeId) {
        self.arena.append_child(parent, child);
    }

    fn append_text(&mut self, parent: NodeId, text: &str) {
        if let Some(last_child) = self
            .arena
            .get(parent)
            .and_then(|n| n.children.last().copied())
            && let Some(NodeData::Text(existing)) = self.data.get_mut(&last_child)
        {
            existing.push_str(text);
            return;
        }
        let text_id = self.alloc("#text", NodeData::Text(text.to_owned()));
        self.append_node(parent, text_id);
    }

    fn insert_text_before(&mut self, parent: NodeId, sibling: NodeId, text: &str) {
        let prev = self.arena.get(parent).and_then(|p| {
            let idx = p.children.iter().position(|&id| id == sibling)?;
            idx.checked_sub(1).map(|i| p.children[i])
        });
        if let Some(prev_id) = prev
            && let Some(NodeData::Text(existing)) = self.data.get_mut(&prev_id)
        {
            existing.push_str(text);
            return;
        }
        let text_id = self.alloc("#text", NodeData::Text(text.to_owned()));
        self.arena.insert_before(parent, text_id, sibling);
    }
}

struct ArenaSink {
    state: RefCell<ArenaSinkState>,
    /// Stored in its own `RefCell` so borrowing an `ElemName` never collides with `state` borrows.
    names: RefCell<HashMap<NodeId, QualName>>,
}

impl ArenaSink {
    fn new() -> Self {
        Self {
            state: RefCell::new(ArenaSinkState::new()),
            names: RefCell::new(HashMap::new()),
        }
    }
}

#[derive(Debug)]
struct ArenaElemName<'a>(Ref<'a, QualName>);

impl ElemName for ArenaElemName<'_> {
    fn ns(&self) -> &Namespace {
        &self.0.ns
    }

    fn local_name(&self) -> &LocalName {
        &self.0.local
    }
}

impl TreeSink for ArenaSink {
    type Handle = NodeId;
    type Output = ParsedDocument;
    type ElemName<'a> = ArenaElemName<'a>;

    fn finish(self) -> Self::Output {
        let state = self.state.into_inner();
        let element_namespaces = self
            .names
            .into_inner()
            .into_iter()
            .map(|(id, qn)| (id, qn.ns.to_string()))
            .collect();
        ParsedDocument {
            arena: state.arena,
            data: state.data,
            template_contents: state.template_contents,
            element_namespaces,
            attr_namespaces: state.attr_namespaces,
            root: state.root,
            quirks_mode: state.quirks_mode,
        }
    }

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> Self::Handle {
        self.state.borrow().root
    }

    fn elem_name<'a>(&'a self, target: &'a Self::Handle) -> Self::ElemName<'a> {
        let name = Ref::map(self.names.borrow(), |m| {
            m.get(target).expect("elem_name called on element node")
        });
        ArenaElemName(name)
    }

    fn create_element(
        &self,
        name: QualName,
        attrs: Vec<Attribute>,
        flags: ElementFlags,
    ) -> Self::Handle {
        let mut state = self.state.borrow_mut();
        let tag = name.local.to_string();
        let mut attr_pairs = Vec::with_capacity(attrs.len());
        let mut ns_entries = Vec::new();
        for a in attrs {
            let local = a.name.local.to_string();
            let ns = a.name.ns.to_string();
            if !ns.is_empty() {
                ns_entries.push((local.to_ascii_lowercase(), ns));
            }
            attr_pairs.push((local, a.value.to_string()));
        }
        let id = state.alloc(
            &tag.clone(),
            NodeData::Element {
                tag,
                attrs: attr_pairs,
            },
        );
        for (k, ns) in ns_entries {
            state.attr_namespaces.insert((id, k), ns);
        }
        if flags.template {
            let frag = state.alloc("#document-fragment", NodeData::DocumentFragment);
            state.template_contents.insert(id, frag);
        }
        drop(state);
        self.names.borrow_mut().insert(id, name);
        id
    }

    fn create_comment(&self, text: StrTendril) -> Self::Handle {
        self.state
            .borrow_mut()
            .alloc("#comment", NodeData::Comment(text.to_string()))
    }

    fn create_pi(&self, target: StrTendril, data: StrTendril) -> Self::Handle {
        self.state
            .borrow_mut()
            .alloc("#pi", NodeData::Comment(format!("{target} {data}")))
    }

    fn append(&self, parent: &Self::Handle, child: NodeOrText<Self::Handle>) {
        let mut state = self.state.borrow_mut();
        match child {
            NodeOrText::AppendNode(node) => state.append_node(*parent, node),
            NodeOrText::AppendText(text) => state.append_text(*parent, &text),
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &Self::Handle,
        prev_element: &Self::Handle,
        child: NodeOrText<Self::Handle>,
    ) {
        let has_parent = self
            .state
            .borrow()
            .arena
            .get(*element)
            .and_then(|n| n.parent)
            .is_some();
        if has_parent {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(
        &self,
        name: StrTendril,
        _public_id: StrTendril,
        _system_id: StrTendril,
    ) {
        let mut state = self.state.borrow_mut();
        let dt = state.alloc(
            "#doctype",
            NodeData::Doctype {
                name: name.to_string(),
            },
        );
        let root = state.root;
        state.append_node(root, dt);
    }

    fn get_template_contents(&self, target: &Self::Handle) -> Self::Handle {
        let state = self.state.borrow();
        state
            .template_contents
            .get(target)
            .copied()
            .unwrap_or(*target)
    }

    fn same_node(&self, x: &Self::Handle, y: &Self::Handle) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, mode: QuirksMode) {
        self.state.borrow_mut().quirks_mode = mode;
    }

    fn append_before_sibling(&self, sibling: &Self::Handle, new_node: NodeOrText<Self::Handle>) {
        let mut state = self.state.borrow_mut();
        let Some(parent) = state.arena.get(*sibling).and_then(|n| n.parent) else {
            return;
        };
        match new_node {
            NodeOrText::AppendNode(n) => {
                state.arena.insert_before(parent, n, *sibling);
            }
            NodeOrText::AppendText(t) => state.insert_text_before(parent, *sibling, &t),
        }
    }

    fn add_attrs_if_missing(&self, target: &Self::Handle, attrs: Vec<Attribute>) {
        let mut state = self.state.borrow_mut();
        if let Some(NodeData::Element {
            attrs: existing, ..
        }) = state.data.get_mut(target)
        {
            for attr in attrs {
                let k = attr.name.local.to_string();
                if !existing.iter().any(|(ek, _)| ek.eq_ignore_ascii_case(&k)) {
                    existing.push((k, attr.value.to_string()));
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &Self::Handle) {
        let mut state = self.state.borrow_mut();
        if let Some(parent) = state.arena.get(*target).and_then(|n| n.parent) {
            state.arena.remove_child(parent, *target);
        }
    }

    fn reparent_children(&self, node: &Self::Handle, new_parent: &Self::Handle) {
        let mut state = self.state.borrow_mut();
        let children: Vec<NodeId> = state
            .arena
            .get(*node)
            .map(|n| n.children.clone())
            .unwrap_or_default();
        for child in children {
            state.arena.append_child(*new_parent, child);
        }
    }
}

/// Parses an HTML5 document string into a [`ParsedDocument`] backed by `sextant-dom-arena`.
#[must_use]
pub fn parse_html(input: &str) -> ParsedDocument {
    parse_document(ArenaSink::new(), Default::default()).one(input)
}

/// Incremental streaming HTML5 parser backed by `html5ever` and `sextant-dom-arena`.
pub struct StreamingHtmlParser {
    inner: html5ever::Parser<ArenaSink>,
}

impl Default for StreamingHtmlParser {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamingHtmlParser {
    /// Creates a new streaming HTML5 document parser.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: parse_document(ArenaSink::new(), Default::default()),
        }
    }

    /// Feeds the next UTF-8 HTML chunk into the parser.
    pub fn push_str(&mut self, chunk: &str) {
        self.inner.process(StrTendril::from(chunk));
    }

    /// Completes parsing and returns the resulting [`ParsedDocument`].
    #[must_use]
    pub fn finish(self) -> ParsedDocument {
        self.inner.finish()
    }
}

/// Parses an HTML5 document from an iterator/slice of UTF-8 chunks.
#[must_use]
pub fn parse_html_chunks(chunks: &[&str]) -> ParsedDocument {
    let mut parser = StreamingHtmlParser::new();
    for chunk in chunks {
        parser.push_str(chunk);
    }
    parser.finish()
}
