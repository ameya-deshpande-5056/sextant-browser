//! M2 basic layout engine (`taffy 0.17.0`) and flat display-list generator.
//!
//! Pure safe Rust — zero `unsafe` blocks.

use std::collections::HashMap;

use sextant_dom_arena::NodeId;
use sextant_html::{NodeData, ParsedDocument};
use taffy::prelude::*;

/// Absolute axis-aligned rectangle in CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRect {
    /// Left coordinate relative to the viewport origin.
    pub x: f32,
    /// Top coordinate relative to the viewport origin.
    pub y: f32,
    /// Computed box width.
    pub width: f32,
    /// Computed box height.
    pub height: f32,
}

/// Flat drawing command emitted from computed layout (ready for `vello` / Skia backend).
#[derive(Debug, Clone, PartialEq)]
pub enum DisplayCommand {
    /// Solid-color filled rectangle.
    FillRect {
        /// Target rectangle.
        rect: LayoutRect,
        /// RGBA color bytes.
        color: [u8; 4],
    },
    /// Text run at a positioned rectangle.
    DrawText {
        /// Target rectangle.
        rect: LayoutRect,
        /// UTF-8 text payload.
        text: String,
        /// RGBA foreground color bytes.
        color: [u8; 4],
    },
}

/// Computed layout output and display list for a single document pass.
#[derive(Debug, Default)]
pub struct LayoutResult {
    rects: HashMap<NodeId, LayoutRect>,
    /// Ordered flat display list in paint order.
    pub display_list: Vec<DisplayCommand>,
}

impl LayoutResult {
    /// Returns the absolute layout rectangle for DOM node `id`, if it generated a box.
    #[must_use]
    pub fn rect(&self, id: NodeId) -> Option<LayoutRect> {
        self.rects.get(&id).copied()
    }
}

#[derive(Debug, Clone)]
struct ParsedInlineStyle {
    style: Style,
    background: Option<[u8; 4]>,
    color: [u8; 4],
    hidden: bool,
}

impl Default for ParsedInlineStyle {
    fn default() -> Self {
        Self {
            style: Style::default(),
            background: None,
            color: [0, 0, 0, 255],
            hidden: false,
        }
    }
}

fn parse_px(value: &str) -> Option<f32> {
    let trimmed = value.trim();
    let num = trimmed.strip_suffix("px").unwrap_or(trimmed).trim();
    num.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
}

fn parse_hex_color(value: &str) -> Option<[u8; 4]> {
    let hex = value.trim().strip_prefix('#')?;
    if hex.len() == 6 {
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some([r, g, b, 255])
    } else {
        None
    }
}

fn parse_inline_style(tag: &str, inline: Option<&str>) -> ParsedInlineStyle {
    let mut out = ParsedInlineStyle::default();
    if matches!(
        tag,
        "head" | "title" | "style" | "script" | "meta" | "link" | "template"
    ) {
        out.hidden = true;
        return out;
    }
    out.style.display = Display::Block;

    let Some(css) = inline else {
        return out;
    };
    for decl in css.split(';') {
        let Some((k, v)) = decl.split_once(':') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = v.trim();
        match key.as_str() {
            "display" => match val.to_ascii_lowercase().as_str() {
                "none" => {
                    out.hidden = true;
                    out.style.display = Display::None;
                }
                "flex" => out.style.display = Display::Flex,
                "block" => out.style.display = Display::Block,
                _ => {}
            },
            "flex-direction" => match val.to_ascii_lowercase().as_str() {
                "row" => out.style.flex_direction = FlexDirection::Row,
                "column" => out.style.flex_direction = FlexDirection::Column,
                _ => {}
            },
            "width" => {
                if let Some(px) = parse_px(val) {
                    out.style.size.width = Dimension::length(px);
                }
            }
            "height" => {
                if let Some(px) = parse_px(val) {
                    out.style.size.height = Dimension::length(px);
                }
            }
            "padding" => {
                if let Some(px) = parse_px(val) {
                    out.style.padding = Rect::length(px);
                }
            }
            "margin" => {
                if let Some(px) = parse_px(val) {
                    out.style.margin = Rect::length(px);
                }
            }
            "gap" => {
                if let Some(px) = parse_px(val) {
                    out.style.gap = Size::length(px);
                }
            }
            "background-color" | "background" => {
                if let Some(c) = parse_hex_color(val) {
                    out.background = Some(c);
                }
            }
            "color" => {
                if let Some(c) = parse_hex_color(val) {
                    out.color = c;
                }
            }
            _ => {}
        }
    }
    out
}

#[derive(Debug)]
struct BuildEntry {
    dom_id: NodeId,
    taffy_id: taffy::NodeId,
    background: Option<[u8; 4]>,
    color: [u8; 4],
    text: Option<String>,
    children: Vec<BuildEntry>,
}

fn build_taffy_tree(
    doc: &ParsedDocument,
    node_id: NodeId,
    taffy: &mut TaffyTree<()>,
) -> Option<BuildEntry> {
    let data = doc.node_data(node_id)?;
    let (tag, inline, text) = match data {
        NodeData::Document | NodeData::DocumentFragment => ("#document", None, None),
        NodeData::Element { tag, .. } => (tag.as_str(), doc.attr(node_id, "style"), None),
        NodeData::Text(t) => {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                return None;
            }
            ("#text", None, Some(trimmed.to_owned()))
        }
        NodeData::Comment(_) | NodeData::Doctype { .. } => return None,
    };

    let parsed = parse_inline_style(tag, inline);
    if parsed.hidden {
        return None;
    }

    let mut child_entries = Vec::new();
    let mut child_taffy_ids = Vec::new();
    if let Some(node) = doc.arena().get(node_id) {
        for &cid in &node.children {
            if let Some(entry) = build_taffy_tree(doc, cid, taffy) {
                child_taffy_ids.push(entry.taffy_id);
                child_entries.push(entry);
            }
        }
    }

    let taffy_id = taffy
        .new_with_children(parsed.style, &child_taffy_ids)
        .ok()?;
    Some(BuildEntry {
        dom_id: node_id,
        taffy_id,
        background: parsed.background,
        color: parsed.color,
        text,
        children: child_entries,
    })
}

fn collect_layout(
    entry: &BuildEntry,
    taffy: &TaffyTree<()>,
    offset_x: f32,
    offset_y: f32,
    out: &mut LayoutResult,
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
    out.rects.insert(entry.dom_id, rect);
    if let Some(bg) = entry.background {
        out.display_list
            .push(DisplayCommand::FillRect { rect, color: bg });
    }
    if let Some(text) = &entry.text {
        out.display_list.push(DisplayCommand::DrawText {
            rect,
            text: text.clone(),
            color: entry.color,
        });
    }
    for child in &entry.children {
        collect_layout(child, taffy, rect.x, rect.y, out);
    }
}

/// Computes block/flex layout and emits a flat [`DisplayCommand`] list for `doc`.
#[must_use]
pub fn compute_layout(
    doc: &ParsedDocument,
    viewport_width: f32,
    viewport_height: f32,
) -> LayoutResult {
    let mut taffy: TaffyTree<()> = TaffyTree::new();
    let Some(root_entry) = build_taffy_tree(doc, doc.root(), &mut taffy) else {
        return LayoutResult::default();
    };
    let available = Size {
        width: AvailableSpace::Definite(viewport_width),
        height: AvailableSpace::Definite(viewport_height),
    };
    let _ = taffy.compute_layout(root_entry.taffy_id, available);
    let mut out = LayoutResult::default();
    collect_layout(&root_entry, &taffy, 0.0, 0.0, &mut out);
    out
}
