//! M1 Design B: Rust-owned, engine-independent DOM arena with lazy JS wrappers
//! and generation-checked slot recycling.
//!
//! Ownership & reclamation invariants:
//! - Every [`DomNode`] lives in `Document::nodes` (a contiguous `Vec`), addressed by a
//!   copyable, generation-checked [`NodeId`].
//! - Unwrapped static nodes pay **zero** JS heap overhead and **zero** GC tracing cost.
//! - When a node is detached and **no** node in its connected component has a live JS wrapper,
//!   [`Document::reclaim_component_if_unreferenced`] frees the entire component onto `free_list`
//!   and bumps each slot's `generation` so repeated create/discard cycles do **not** grow arena
//!   memory without bound, and stale [`NodeId`]s fail safely (`Option::None`).
//! - Zero `unsafe` code is required inside this crate.

use std::collections::{HashMap, HashSet, VecDeque};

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

/// Rust-owned, engine-independent DOM arena with slot recycling.
#[derive(Debug, Default)]
pub struct Document {
    nodes: Vec<DomNode>,
    free_list: Vec<u32>,
    live_count: usize,
    root: Option<NodeId>,
    /// Optional opaque wrapper bookkeeping used by simple/non-engine tests.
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

    /// Sets the document root node (attached subtree roots stay alive while connected here).
    pub fn set_root(&mut self, root: Option<NodeId>) {
        self.root = root;
    }

    /// Returns the current document root node, if set.
    #[must_use]
    pub const fn root(&self) -> Option<NodeId> {
        self.root
    }

    /// Allocates a new DOM node without creating any JS wrapper, reusing a freed slot if possible.
    pub fn create_node(&mut self, tag: impl Into<String>) -> NodeId {
        if let Some(index) = self.free_list.pop() {
            let slot = &mut self.nodes[index as usize];
            debug_assert!(!slot.alive);
            slot.tag = tag.into();
            slot.parent = None;
            slot.children.clear();
            slot.listeners.clear();
            slot.generation = slot.generation.wrapping_add(1).max(1);
            slot.alive = true;
            self.live_count += 1;
            return NodeId {
                index,
                generation: slot.generation,
            };
        }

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
        let old_parent = self.get(child).and_then(|n| n.parent);
        if old_parent == Some(parent) {
            return true;
        }
        // Detach from previous parent if present (O(siblings) only on actual reparenting).
        if let Some(op_id) = old_parent
            && let Some(op) = self.get_mut(op_id)
        {
            op.children.retain(|&id| id != child);
        }
        if let Some(c) = self.get_mut(child) {
            c.parent = Some(parent);
        }
        if let Some(p) = self.get_mut(parent) {
            p.children.push(child);
        }
        true
    }

    /// Inserts `child` immediately before `before` inside `parent`'s children list.
    ///
    /// If `before` is not currently a child of `parent`, appends `child` to the end.
    pub fn insert_before(&mut self, parent: NodeId, child: NodeId, before: NodeId) -> bool {
        if parent == child || self.get(parent).is_none() || self.get(child).is_none() {
            return false;
        }
        if child == before {
            return true;
        }
        if let Some(old_parent) = self.get(child).and_then(|n| n.parent)
            && let Some(op) = self.get_mut(old_parent)
        {
            op.children.retain(|&id| id != child);
        }
        if let Some(c) = self.get_mut(child) {
            c.parent = Some(parent);
        }
        if let Some(p) = self.get_mut(parent) {
            if let Some(idx) = p.children.iter().position(|&id| id == before) {
                p.children.insert(idx, child);
            } else {
                p.children.push(child);
            }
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

    /// Walks up `parent` pointers to find the root of `id`'s connected tree.
    #[must_use]
    pub fn tree_root(&self, mut id: NodeId) -> Option<NodeId> {
        let mut steps = 0usize;
        while let Some(node) = self.get(id) {
            match node.parent {
                Some(parent) => {
                    id = parent;
                    steps += 1;
                    if steps > self.nodes.len() {
                        return Some(id);
                    }
                }
                None => return Some(id),
            }
        }
        None
    }

    /// Returns all live nodes in the connected component containing `start`.
    #[must_use]
    pub fn connected_component(&self, start: NodeId) -> Vec<NodeId> {
        if self.get(start).is_none() {
            return Vec::new();
        }
        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        let mut out = Vec::new();
        visited.insert(start);
        queue.push_back(start);

        while let Some(id) = queue.pop_front() {
            let Some(node) = self.get(id) else {
                continue;
            };
            out.push(id);
            if let Some(parent) = node.parent
                && visited.insert(parent)
            {
                queue.push_back(parent);
            }
            for &child in &node.children {
                if visited.insert(child) {
                    queue.push_back(child);
                }
            }
        }
        out
    }

    /// Frees every node in `start`'s connected component onto `free_list` if the component is
    /// detached (not containing `self.root`) AND `has_live_wrapper` returns `false` for all nodes
    /// in the component.
    ///
    /// Returns the number of reclaimed DOM nodes.
    pub fn reclaim_component_if_unreferenced<F>(
        &mut self,
        start: NodeId,
        has_live_wrapper: F,
    ) -> usize
    where
        F: Fn(NodeId) -> bool,
    {
        let component = self.connected_component(start);
        if component.is_empty() {
            return 0;
        }
        if let Some(doc_root) = self.root
            && component.contains(&doc_root)
        {
            return 0;
        }
        if component.iter().any(|&id| has_live_wrapper(id)) {
            return 0;
        }

        let mut reclaimed = 0usize;
        for id in component {
            let slot = &mut self.nodes[id.index as usize];
            if slot.alive && slot.generation == id.generation {
                slot.alive = false;
                slot.tag.clear();
                slot.parent = None;
                slot.children.clear();
                slot.listeners.clear();
                self.free_list.push(id.index);
                self.live_count -= 1;
                self.lazy_wrappers.remove(&id);
                reclaimed += 1;
            }
        }
        reclaimed
    }

    /// Returns or lazily creates an opaque wrapper ID for `id`.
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

    /// Returns the total allocated slot count (live + reusable free-list slots).
    #[must_use]
    pub fn arena_slots(&self) -> usize {
        self.nodes.len()
    }

    /// Returns the number of freed slots waiting for reuse.
    #[must_use]
    pub fn free_count(&self) -> usize {
        self.free_list.len()
    }

    /// Performs a Stylo-style iterative preorder DFS traversal over the subtree rooted at `root`,
    /// returning `(visited_count, total_tag_bytes)`.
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

/// Compile-time check proving the arena can be traversed read-only in parallel
/// (matching Stylo's parallel style traversal requirement).
const _: () = {
    fn assert_sync<T: Sync>() {}
    #[allow(dead_code)]
    fn check() {
        assert_sync::<Document>();
    }
};
