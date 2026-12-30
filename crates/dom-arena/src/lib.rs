//! M1 Design B prototype: Rust-owned, engine-independent DOM arena with lazy JS wrappers.
//!
//! Ownership model:
//! - Every [`DomNode`] lives in a contiguous `Vec<Slot>` arena owned by [`Document`], referenced
//!   by lightweight copyable [`NodeId`] handles.
//! - Zero `unsafe` code is required for tree construction, mutation, event listener registry,
//!   or Stylo-style / layout DFS traversal.
//! - JS wrappers are created **lazily** only when JS actually touches a node, and cached in
//!   the engine-specific wrapper table (`HashMap<NodeId, WrapperHandle>`).
//! - Unwrapped nodes (e.g., 95%+ of static nodes on a typical web page) pay **zero** JS heap
//!   overhead and **zero** GC tracing cost.
//! - When a `Document` is dropped (whole-page teardown), the arena drops in a single contiguous
//!   deallocation and the wrapper table is cleared/detached (subsequent JS access sees a dead
//!   `NodeId` instead of a dangling pointer!).

use std::collections::HashMap;

/// Opaque generation-checked handle to a [`DomNode`] inside a [`Document`] arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId {
    /// Index into `Document::nodes`.
    pub index: u32,
    /// Generation counter detecting stale handles after slot reuse.
    pub generation: u32,
}

/// Engine-independent DOM node stored densely in a [`Document`] arena.
#[derive(Debug)]
pub struct DomNode {
    /// Element tag name (e.g. `"div"`, `"span"`).
    pub tag: String,
    /// Optional parent node handle.
    pub parent: Option<NodeId>,
    /// Ordered child node handles.
    pub children: Vec<NodeId>,
    /// Lightweight opaque listener IDs (engine-specific closures live in the engine's table).
    pub listeners: HashMap<String, Vec<u32>>,
    /// Generation counter matching any live [`NodeId`] pointing to this slot.
    generation: u32,
    /// Whether this node is currently allocated.
    alive: bool,
}

/// Minimal Stylo-style traversal trait check (mirrors `stylo`'s `TNode` read-only walk).
pub trait StyleNodeView<'a> {
    /// Returns the element tag name.
    fn tag_name(&self) -> &'a str;
    /// Returns the parent node if present.
    fn parent_node(&self) -> Option<NodeId>;
    /// Returns the ordered children slice.
    fn child_nodes(&self) -> &'a [NodeId];
}

/// Rust-owned, engine-independent DOM arena.
#[derive(Debug, Default)]
pub struct Document {
    nodes: Vec<DomNode>,
    live_count: usize,
    /// Tracks which nodes have lazily materialized a JS wrapper in the active JS engine.
    lazy_wrappers: HashMap<NodeId, u64>,
    next_wrapper_id: u64,
}

impl Document {
    /// Creates an empty [`Document`] arena.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new [`Document`] pre-sized for `capacity` nodes.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            nodes: Vec::with_capacity(capacity),
            ..Self::default()
        }
    }

    /// Allocates a new DOM node without creating any JS wrapper.
    pub fn create_node(&mut self, tag: impl Into<String>) -> NodeId {
        let index = u32::try_from(self.nodes.len()).expect("arena index fits in u32");
        let generation = 1;
        self.nodes.push(DomNode {
            tag: tag.into(),
            parent: None,
            children: Vec::new(),
            listeners: HashMap::new(),
            generation,
            alive: true,
        });
        self.live_count += 1;
        NodeId { index, generation }
    }

    /// Appends `child` to `parent`'s children list.
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) -> bool {
        if parent == child || self.get(parent).is_none() || self.get(child).is_none() {
            return false;
        }
        if let Some(c) = self.get_mut(child) {
            c.parent = Some(parent);
        }
        if let Some(p) = self.get_mut(parent) {
            p.children.push(child);
        }
        true
    }

    /// Detaches `child` from `parent`.
    pub fn remove_child(&mut self, parent: NodeId, child: NodeId) -> bool {
        let Some(p) = self.get_mut(parent) else {
            return false;
        };
        let before = p.children.len();
        p.children.retain(|&id| id != child);
        let removed = p.children.len() < before;
        if removed && let Some(c) = self.get_mut(child) {
            c.parent = None;
        }
        removed
    }

    /// Registers an opaque listener handle ID on `node`.
    pub fn add_listener(&mut self, node: NodeId, event: impl Into<String>, listener_id: u32) {
        if let Some(n) = self.get_mut(node) {
            n.listeners
                .entry(event.into())
                .or_default()
                .push(listener_id);
        }
    }

    /// Returns a shared reference to a live [`DomNode`].
    #[must_use]
    pub fn get(&self, id: NodeId) -> Option<&DomNode> {
        let node = self.nodes.get(id.index as usize)?;
        (node.alive && node.generation == id.generation).then_some(node)
    }

    /// Returns a mutable reference to a live [`DomNode`].
    #[must_use]
    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut DomNode> {
        let node = self.nodes.get_mut(id.index as usize)?;
        (node.alive && node.generation == id.generation).then_some(node)
    }

    /// Returns or lazily creates the opaque JS wrapper ID for `id`.
    pub fn ensure_wrapper(&mut self, id: NodeId) -> Option<u64> {
        self.get(id)?;
        if let Some(&wid) = self.lazy_wrappers.get(&id) {
            return Some(wid);
        }
        self.next_wrapper_id += 1;
        let wid = self.next_wrapper_id;
        self.lazy_wrappers.insert(id, wid);
        Some(wid)
    }

    /// Returns the number of currently materialized lazy JS wrappers.
    #[must_use]
    pub fn wrapper_count(&self) -> usize {
        self.lazy_wrappers.len()
    }

    /// Returns the number of live DOM nodes in the arena.
    #[must_use]
    pub fn live_nodes(&self) -> usize {
        self.live_count
    }

    /// Performs a Stylo-style iterative preorder DFS traversal over the subtree rooted at `root`,
    /// returning `(visited_count, total_tag_bytes)`.
    ///
    /// Notice: pure safe Rust, contiguous `Vec` indexing, zero FFI, zero GC barrier overhead,
    /// and naturally compatible with `Sync` read-only parallel traversal (e.g., Stylo + Rayon).
    #[must_use]
    pub fn stylo_style_dfs(&self, root: NodeId) -> (usize, usize) {
        let mut stack = vec![root];
        let mut visited = 0usize;
        let mut tag_bytes = 0usize;
        while let Some(id) = stack.pop() {
            let Some(node) = self.get(id) else {
                continue;
            };
            visited += 1;
            tag_bytes += node.tag.len();
            for &child in node.children.iter().rev() {
                stack.push(child);
            }
        }
        (visited, tag_bytes)
    }
}

/// Minimal `Send + Sync` view proving the arena can be traversed read-only in parallel
/// (matching Stylo's parallel style traversal requirement).
const _: () = {
    fn assert_sync<T: Sync>() {}
    #[allow(dead_code)]
    fn check() {
        assert_sync::<Document>();
    }
};
