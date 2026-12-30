//! Box layout engine (**Taffy `0.17.0`**) combining Stylo computed styles and Parley text
//! measurement into a flat [`RenderScene`].
//!
//! Pure safe Rust — zero `unsafe` blocks.

use std::collections::HashMap;

use sextant_dom_arena::NodeId;
use sextant_html::{NodeData, ParsedDocument};
use taffy::LayoutOutput;
use taffy::prelude::*;

use crate::style::{ComputedStyle, DisplayMode, StyledDocument, style_document};
use crate::text::{ShapedGlyphRun, TextEngine};

/// Axis-aligned rectangle in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRect {
    /// Left coordinate in CSS px.
    pub x: f32,
    /// Top coordinate in CSS px.
    pub y: f32,
    /// Width in CSS px.
    pub width: f32,
    /// Height in CSS px.
    pub height: f32,
}

/// Ordered painting command emitted by layout for `vello_cpu`.
#[derive(Debug, Clone)]
pub enum SceneItem {
    /// Solid-color filled rectangle.
    FillRect {
        /// Destination rectangle.
        rect: LayoutRect,
        /// RGBA color bytes.
        color: [u8; 4],
    },
    /// Rectangle border stroke.
    StrokeBorder {
        /// Destination rectangle.
        rect: LayoutRect,
        /// Stroke width in CSS px.
        width: f32,
        /// RGBA color bytes.
        color: [u8; 4],
    },
    /// Shaped Parley glyph run positioned at `(x, y)`.
    DrawGlyphRun {
        /// Box origin `(x, y)` in CSS px.
        origin: [f32; 2],
        /// Shaped glyph run from Parley.
        run: ShapedGlyphRun,
    },
}

/// Flat display scene ready for rasterization by Vello (`vello_cpu`).
#[derive(Debug)]
pub struct RenderScene {
    /// Viewport width in CSS px.
    pub width: f32,
    /// Viewport height in CSS px.
    pub height: f32,
    /// Number of CSS style rules parsed by Stylo.
    pub stylo_rule_count: usize,
    /// Computed box rectangles by DOM node id.
    rects: HashMap<NodeId, LayoutRect>,
    /// Paint-ordered scene commands.
    pub items: Vec<SceneItem>,
}

impl RenderScene {
    /// Returns the computed rectangle for DOM node `id`, if it generated a box.
    #[must_use]
    pub fn rect(&self, id: NodeId) -> Option<LayoutRect> {
        self.rects.get(&id).copied()
    }
}

struct NodePayload {
    text: String,
    font_size: f32,
    font_bold: bool,
    color: [u8; 4],
}

struct BuildEntry {
    dom_id: NodeId,
    taffy_id: taffy::NodeId,
    style: ComputedStyle,
    text_node: Option<NodePayload>,
    children: Vec<BuildEntry>,
}

fn build_entry(
    doc: &ParsedDocument,
    styled: &StyledDocument,
    node_id: NodeId,
    taffy: &mut TaffyTree<NodePayload>,
) -> Option<BuildEntry> {
    let style = styled.style(node_id)?.clone();
    if style.display == DisplayMode::None {
        return None;
    }

    match doc.node_data(node_id)? {
        NodeData::Text(t) => {
            let normalized: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if normalized.is_empty() {
                return None;
            }
            let payload = NodePayload {
                text: normalized.clone(),
                font_size: style.font_size,
                font_bold: style.font_bold,
                color: style.color,
            };
            let taffy_id = taffy
                .new_leaf_with_context(
                    taffy::Style::default(),
                    NodePayload {
                        text: normalized,
                        font_size: style.font_size,
                        font_bold: style.font_bold,
                        color: style.color,
                    },
                )
                .ok()?;
            Some(BuildEntry {
                dom_id: node_id,
                taffy_id,
                style,
                text_node: Some(payload),
                children: Vec::new(),
            })
        }
        NodeData::Comment(_) | NodeData::Doctype { .. } => None,
        NodeData::Document | NodeData::DocumentFragment | NodeData::Element { .. } => {
            let mut child_entries = Vec::new();
            let mut child_ids = Vec::new();
            if let Some(node) = doc.arena().get(node_id) {
                for &cid in &node.children {
                    if let Some(entry) = build_entry(doc, styled, cid, taffy) {
                        child_ids.push(entry.taffy_id);
                        child_entries.push(entry);
                    }
                }
            }
            let taffy_id = taffy
                .new_with_children(style.to_taffy_style(), &child_ids)
                .ok()?;
            Some(BuildEntry {
                dom_id: node_id,
                taffy_id,
                style,
                text_node: None,
                children: child_entries,
            })
        }
    }
}

fn collect_scene(
    entry: &BuildEntry,
    taffy: &TaffyTree<NodePayload>,
    text_engine: &mut TextEngine,
    offset_x: f32,
    offset_y: f32,
    rects: &mut HashMap<NodeId, LayoutRect>,
    items: &mut Vec<SceneItem>,
) {
    let Ok(layout) = taffy.layout(entry.taffy_id) else {
        return;
    };
    let rect = LayoutRect {
        x: offset_x + layout.location.x,
        y: offset_y + layout.location.y,
        width: layout.size.width,
        height: layout.size.height,
    };
    rects.insert(entry.dom_id, rect);

    if let Some(bg) = entry.style.background
        && bg[3] > 0
        && rect.width > 0.0
        && rect.height > 0.0
    {
        items.push(SceneItem::FillRect { rect, color: bg });
    }
    let bw = entry.style.border_width[0];
    if bw > 0.0 && rect.width > 0.0 && rect.height > 0.0 {
        items.push(SceneItem::StrokeBorder {
            rect,
            width: bw,
            color: entry.style.border_color,
        });
    }
    if let Some(ref payload) = entry.text_node {
        let max_w = if rect.width > 0.0 {
            Some(rect.width + 0.5)
        } else {
            None
        };
        let shaped = text_engine.shape_text(
            &payload.text,
            payload.font_size,
            payload.font_bold,
            payload.color,
            max_w,
        );
        for run in shaped.runs {
            items.push(SceneItem::DrawGlyphRun {
                origin: [rect.x, rect.y],
                run,
            });
        }
    }
    for child in &entry.children {
        collect_scene(child, taffy, text_engine, rect.x, rect.y, rects, items);
    }
}

/// Runs **Stylo** cascade → **Parley** text measurement → **Taffy** box layout and returns a
/// paint-ready [`RenderScene`].
#[must_use]
pub fn compute_scene(
    doc: &ParsedDocument,
    viewport_width: f32,
    viewport_height: f32,
    text_engine: &mut TextEngine,
) -> RenderScene {
    let styled = style_document(doc);
    let mut taffy: TaffyTree<NodePayload> = TaffyTree::new();
    let Some(root_entry) = build_entry(doc, &styled, doc.root(), &mut taffy) else {
        return RenderScene {
            width: viewport_width,
            height: viewport_height,
            stylo_rule_count: styled.stylo_rule_count,
            rects: HashMap::new(),
            items: Vec::new(),
        };
    };

    let available = Size {
        width: AvailableSpace::Definite(viewport_width),
        height: AvailableSpace::Definite(viewport_height),
    };
    let _ = taffy.compute_layout_with_measure(
        root_entry.taffy_id,
        available,
        |inputs, _node_id, node_context, _style| {
            let Some(payload) = node_context else {
                return LayoutOutput::from_outer_size(Size {
                    width: inputs.known_dimensions.width.unwrap_or(0.0),
                    height: inputs.known_dimensions.height.unwrap_or(0.0),
                });
            };
            let max_w = match (inputs.known_dimensions.width, inputs.available_space.width) {
                (Some(w), _) => Some(w),
                (None, AvailableSpace::Definite(w)) => Some(w),
                (None, AvailableSpace::MaxContent) => None,
                (None, AvailableSpace::MinContent) => Some(0.0),
            };
            let shaped = text_engine.shape_text(
                &payload.text,
                payload.font_size,
                payload.font_bold,
                payload.color,
                max_w,
            );
            LayoutOutput::from_outer_size(Size {
                width: inputs.known_dimensions.width.unwrap_or(shaped.width.ceil()),
                height: inputs
                    .known_dimensions
                    .height
                    .unwrap_or(shaped.height.ceil()),
            })
        },
    );

    let mut rects = HashMap::new();
    let mut items = Vec::new();
    collect_scene(
        &root_entry,
        &taffy,
        text_engine,
        0.0,
        0.0,
        &mut rects,
        &mut items,
    );
    RenderScene {
        width: viewport_width,
        height: viewport_height,
        stylo_rule_count: styled.stylo_rule_count,
        rects,
        items,
    }
}
