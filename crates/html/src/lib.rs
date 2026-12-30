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
    names: HashMap<NodeId, QualName>,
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
            names: HashMap::new(),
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
}

struct ArenaSink {
    state: RefCell<ArenaSinkState>,
}

impl ArenaSink {
    fn new() -> Self {
        Self {
            state: RefCell::new(ArenaSinkState::new()),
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
        ParsedDocument {
            arena: state.arena,
            data: state.data,
            root: state.root,
            quirks_mode: state.quirks_mode,
        }
    }

    fn parse_error(&self, _msg: Cow<'static, str>) {}

    fn get_document(&self) -> Self::Handle {
        self.state.borrow().root
    }

    fn elem_name<'a>(&'a self, target: &'a Self::Handle) -> Self::ElemName<'a> {
        let name = Ref::map(self.state.borrow(), |s| {
            s.names
                .get(target)
                .expect("elem_name called on element node")
        });
        ArenaElemName(name)
    }

    fn create_element(
        &self,
        name: QualName,
        attrs: Vec<Attribute>,
        _flags: ElementFlags,
    ) -> Self::Handle {
        let mut state = self.state.borrow_mut();
        let tag = name.local.to_string();
        let attr_pairs = attrs
            .into_iter()
            .map(|a| (a.name.local.to_string(), a.value.to_string()))
            .collect();
        let id = state.alloc(
            &tag.clone(),
            NodeData::Element {
                tag,
                attrs: attr_pairs,
            },
        );
        state.names.insert(id, name);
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
        *target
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
            NodeOrText::AppendNode(n) => state.append_node(parent, n),
            NodeOrText::AppendText(t) => state.append_text(parent, &t),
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
                if !existing.iter().any(|(ek, _)| ek == &k) {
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
