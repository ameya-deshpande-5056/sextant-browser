//! Box layout engine combining Stylo computed styles and Parley text measurement into a flat
//! [`RenderScene`]. Supports block flow, flexbox, inline formatting with line wrapping,
//! relative/absolute/fixed positioning, left/right floats with `clear`, and tables.
//!
//! Pure safe Rust — zero `unsafe` blocks.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use sextant_dom_arena::NodeId;
use sextant_html::{NodeData, ParsedDocument};
use taffy::prelude::FlexDirection;
use vello_cpu::Pixmap;

use crate::image::{MAX_DOC_IMAGE_PIXELS, decode_image_src};

use crate::style::{
    BackgroundClipMode, BorderCollapseMode, BorderStyleMode, CaptionSideMode, ClearMode,
    ComputedStyle, DirectionMode, DisplayMode, FloatMode, GridTrack, PositionMode, StyledDocument,
    style_document_with_viewport,
};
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
    /// Rectangle border with independent per-side widths and colors.
    BorderSides {
        /// Destination border-box rectangle.
        rect: LayoutRect,
        /// Border widths (`top, right, bottom, left`) in CSS px.
        widths: [f32; 4],
        /// Border colors (`top, right, bottom, left`, RGBA).
        colors: [[u8; 4]; 4],
    },
    /// Shaped Parley glyph run positioned at `(x, y)`.
    DrawGlyphRun {
        /// Box origin `(x, y)` in CSS px.
        origin: [f32; 2],
        /// Shaped glyph run from Parley.
        run: ShapedGlyphRun,
    },
    /// Pushes an axis-aligned clip rectangle onto the rasterizer clip stack.
    PushClip {
        /// Clip rectangle in CSS px.
        rect: LayoutRect,
    },
    /// Pops the most recent clip rectangle from the rasterizer clip stack.
    PopClip,
    /// Draws a decoded raster image scaled into `rect`.
    DrawImage {
        /// Destination rectangle in CSS px.
        rect: LayoutRect,
        /// Premultiplied RGBA8 image pixmap.
        pixmap: Arc<Pixmap>,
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

#[derive(Clone, Copy, Debug)]
struct FloatBox {
    side: FloatMode,
    top: f32,
    bottom: f32,
    left: f32,
    right: f32,
}

#[derive(Default)]
struct Fragment {
    rects: HashMap<NodeId, LayoutRect>,
    items: Vec<SceneItem>,
}

impl Fragment {
    fn append(&mut self, other: Fragment) {
        self.rects.extend(other.rects);
        self.items.extend(other.items);
    }
}

struct LaidOut {
    rect: LayoutRect,
    fragment: Fragment,
}

#[derive(Clone)]
enum RawInline {
    Text { text: String, style: ComputedStyle },
    Element { id: NodeId, style: ComputedStyle },
}

enum FlowChild {
    Node(NodeId),
    AnonymousTable(Vec<(NodeId, ComputedStyle)>),
}

enum InlineAtom {
    Word { text: String, style: ComputedStyle },
    Space { font_size: f32 },
    Box { id: NodeId, style: ComputedStyle },
}

struct InlineResult {
    height: f32,
    fragment: Fragment,
}

struct Engine<'a> {
    doc: &'a ParsedDocument,
    styled: &'a StyledDocument,
    text: &'a mut TextEngine,
    viewport: LayoutRect,
    base_dir: Option<&'a Path>,
    decoded_image_pixels: u64,
}

fn rect_right(r: LayoutRect) -> f32 {
    r.x + r.width
}
fn rect_bottom(r: LayoutRect) -> f32 {
    r.y + r.height
}

#[derive(Clone)]
struct TableRowInfo {
    node: Option<NodeId>,
    group: Option<NodeId>,
    group_style: Option<ComputedStyle>,
    style: Option<ComputedStyle>,
    cells: Vec<(NodeId, ComputedStyle)>,
}

struct PlacedCell {
    row: usize,
    col: usize,
    rowspan: usize,
    colspan: usize,
    id: NodeId,
    style: ComputedStyle,
}

fn is_table_internal(display: DisplayMode) -> bool {
    matches!(
        display,
        DisplayMode::TableRowGroup | DisplayMode::TableRow | DisplayMode::TableCell
    )
}

#[derive(Clone)]
struct ColumnSlot {
    width: Option<f32>,
    left: (f32, [u8; 4]),
    right: (f32, [u8; 4]),
}

impl ColumnSlot {
    fn empty() -> Self {
        Self {
            width: None,
            left: (0.0, [0, 0, 0, 0]),
            right: (0.0, [0, 0, 0, 0]),
        }
    }
}

fn span_attr(engine: &Engine<'_>, id: NodeId) -> usize {
    engine
        .doc
        .attr(id, "span")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(1)
}

/// Collects `<colgroup>`/`<col>` column widths and vertical borders for a table.
fn collect_table_columns(engine: &Engine<'_>, parent: NodeId, ncols: usize) -> Vec<ColumnSlot> {
    let mut slots = vec![ColumnSlot::empty(); ncols];
    let mut cursor = 0usize;
    let apply = |slots: &mut Vec<ColumnSlot>, start: usize, span: usize, cs: &ComputedStyle| {
        if start >= slots.len() {
            return;
        }
        let end = (start + span).min(slots.len());
        if let Some(w) = cs.width {
            let per = w / span.max(1) as f32;
            for slot in &mut slots[start..end] {
                slot.width = Some(slot.width.map_or(per, |old| old.max(per)));
            }
        }
        if cs.border_width[3] > 0.0 {
            let (cur, _) = slots[start].left;
            if cs.border_width[3] >= cur {
                slots[start].left = (cs.border_width[3], cs.border_colors[3]);
            }
        }
        if cs.border_width[1] > 0.0 {
            let (cur, _) = slots[end - 1].right;
            if cs.border_width[1] >= cur {
                slots[end - 1].right = (cs.border_width[1], cs.border_colors[1]);
            }
        }
    };
    for cid in engine.children(parent) {
        let Some(cs) = engine.style_of(cid).cloned() else {
            continue;
        };
        if cs.display == DisplayMode::None {
            continue;
        }
        match cs.display {
            DisplayMode::TableColumn => {
                let span = span_attr(engine, cid);
                apply(&mut slots, cursor, span, &cs);
                cursor += span;
            }
            DisplayMode::TableColumnGroup => {
                let group_start = cursor;
                let mut col_children: Vec<NodeId> = Vec::new();
                for col_id in engine.children(cid) {
                    let Some(col_cs) = engine.style_of(col_id).cloned() else {
                        continue;
                    };
                    if col_cs.display == DisplayMode::None {
                        continue;
                    }
                    if col_cs.display == DisplayMode::TableColumn {
                        col_children.push(col_id);
                    }
                }
                if col_children.is_empty() {
                    let span = span_attr(engine, cid);
                    apply(&mut slots, cursor, span, &cs);
                    cursor += span;
                } else {
                    let total_span: usize =
                        col_children.iter().map(|id| span_attr(engine, *id)).sum();
                    let group_end = (group_start + total_span).min(ncols);
                    // Column-group borders have lower priority than column borders: seed them
                    // first so the columns processed below win equal-width ties.
                    if group_start < group_end {
                        if cs.border_width[3] > 0.0 {
                            let (cur, _) = slots[group_start].left;
                            if cs.border_width[3] >= cur {
                                slots[group_start].left = (cs.border_width[3], cs.border_colors[3]);
                            }
                        }
                        if cs.border_width[1] > 0.0 {
                            let (cur, _) = slots[group_end - 1].right;
                            if cs.border_width[1] >= cur {
                                slots[group_end - 1].right =
                                    (cs.border_width[1], cs.border_colors[1]);
                            }
                        }
                    }
                    for col_id in col_children {
                        let Some(col_cs) = engine.style_of(col_id).cloned() else {
                            continue;
                        };
                        let span = span_attr(engine, col_id);
                        apply(&mut slots, cursor, span, &col_cs);
                        cursor += span;
                    }
                }
            }
            _ => {}
        }
    }
    slots
}

fn collect_table_rows(engine: &Engine<'_>, parent: NodeId) -> Vec<TableRowInfo> {
    fn flush_cells(
        rows: &mut Vec<TableRowInfo>,
        cells: &mut Vec<(NodeId, ComputedStyle)>,
        group: &Option<(NodeId, ComputedStyle)>,
    ) {
        if cells.is_empty() {
            return;
        }
        rows.push(TableRowInfo {
            node: None,
            group: group.as_ref().map(|(gid, _)| *gid),
            group_style: group.as_ref().map(|(_, gs)| gs.clone()),
            style: None,
            cells: std::mem::take(cells),
        });
    }
    fn collect_rows(
        engine: &Engine<'_>,
        parent: NodeId,
        group: Option<(NodeId, ComputedStyle)>,
        rows: &mut Vec<TableRowInfo>,
    ) {
        let mut pending_cells: Vec<(NodeId, ComputedStyle)> = Vec::new();
        for cid in engine.children(parent) {
            let Some(cs) = engine.style_of(cid).cloned() else {
                continue;
            };
            if cs.display == DisplayMode::None {
                continue;
            }
            if cs.display == DisplayMode::TableCell {
                pending_cells.push((cid, cs));
                continue;
            }
            flush_cells(rows, &mut pending_cells, &group);
            match cs.display {
                DisplayMode::TableRow => {
                    let mut cells = Vec::new();
                    for ccid in engine.children(cid) {
                        let Some(ccs) = engine.style_of(ccid).cloned() else {
                            continue;
                        };
                        if ccs.display == DisplayMode::TableCell {
                            cells.push((ccid, ccs));
                        }
                    }
                    rows.push(TableRowInfo {
                        node: Some(cid),
                        group: group.as_ref().map(|(gid, _)| *gid),
                        group_style: group.as_ref().map(|(_, gs)| gs.clone()),
                        style: Some(cs),
                        cells,
                    });
                }
                DisplayMode::TableRowGroup => {
                    let group = Some((cid, cs));
                    collect_rows(engine, cid, group, rows);
                }
                _ => {}
            }
        }
        flush_cells(rows, &mut pending_cells, &group);
    }
    let mut rows = Vec::new();
    collect_rows(engine, parent, None, &mut rows);
    rows
}

fn place_table_cells(engine: &Engine<'_>, rows: &[TableRowInfo]) -> (usize, Vec<PlacedCell>) {
    let row_count = rows.len();
    let mut occupied: Vec<Vec<bool>> = vec![Vec::new(); row_count];
    let mut placed: Vec<PlacedCell> = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let mut col = 0usize;
        for (cell_id, cell_style) in &row.cells {
            while occupied[r].get(col).copied().unwrap_or(false) {
                col += 1;
            }
            let colspan = engine
                .doc
                .attr(*cell_id, "colspan")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|v| *v > 0)
                .unwrap_or(1);
            let rowspan = engine
                .doc
                .attr(*cell_id, "rowspan")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .map(|v| if v == 0 { row_count - r } else { v })
                .unwrap_or(1)
                .clamp(1, row_count - r);
            let end_col = col + colspan;
            for row_occ in occupied.iter_mut().skip(r).take(rowspan) {
                if row_occ.len() < end_col {
                    row_occ.resize(end_col, false);
                }
                for slot in &mut row_occ[col..end_col] {
                    *slot = true;
                }
            }
            placed.push(PlacedCell {
                row: r,
                col,
                rowspan,
                colspan,
                id: *cell_id,
                style: cell_style.clone(),
            });
            col = end_col;
        }
    }
    let ncols = occupied.iter().map(Vec::len).max().unwrap_or(0);
    (ncols, placed)
}

/// Resolved edge state for CSS 2.1 §17.6.2.1 collapsed-border conflict resolution.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
struct CollapsedEdge {
    width: f32,
    color: [u8; 4],
    style: BorderStyleMode,
}

#[cfg_attr(not(test), allow(dead_code))]
impl CollapsedEdge {
    const NONE: Self = Self {
        width: 0.0,
        color: [0, 0, 0, 0],
        style: BorderStyleMode::None,
    };

    fn merge(&mut self, width: f32, color: [u8; 4], style: BorderStyleMode) {
        if self.style == BorderStyleMode::Hidden {
            return;
        }
        if style == BorderStyleMode::Hidden {
            *self = Self {
                width: 0.0,
                color: [0, 0, 0, 0],
                style: BorderStyleMode::Hidden,
            };
            return;
        }
        if width <= 0.0 || style == BorderStyleMode::None {
            return;
        }
        if width > self.width
            || ((width - self.width).abs() < f32::EPSILON
                && style.conflict_rank() > self.style.conflict_rank())
        {
            *self = Self {
                width,
                color,
                style,
            };
        }
    }
}

fn merge_collapsed_border(slot: &mut (f32, [u8; 4]), width: f32, color: [u8; 4]) {
    if width > 0.0 && width >= slot.0 {
        *slot = (width, color);
    }
}

fn merge_outer_border(
    widths: &mut [f32; 4],
    colors: &mut [[u8; 4]; 4],
    side: usize,
    width: f32,
    color: [u8; 4],
) {
    if width > 0.0 && width >= widths[side] {
        widths[side] = width;
        colors[side] = color;
    }
}

fn row_group_edge_flags(rows: &[TableRowInfo], r: usize) -> (bool, bool) {
    let Some(gid) = rows[r].group else {
        return (false, false);
    };
    let first = r == 0 || rows[r - 1].group != Some(gid);
    let last = r + 1 == rows.len() || rows[r + 1].group != Some(gid);
    (first, last)
}
impl<'a> Engine<'a> {
    fn children(&self, id: NodeId) -> Vec<NodeId> {
        self.doc
            .arena()
            .get(id)
            .map(|n| n.children.clone())
            .unwrap_or_default()
    }

    fn style_of(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.styled.style(id)
    }

    fn push_background_and_border(
        fragment: &mut Fragment,
        rect: LayoutRect,
        style: &ComputedStyle,
    ) {
        if let Some(bg) = style.background
            && bg[3] > 0
            && rect.width > 0.0
            && rect.height > 0.0
        {
            let bg_rect = match style.background_clip {
                BackgroundClipMode::BorderBox => rect,
                BackgroundClipMode::PaddingBox => LayoutRect {
                    x: rect.x + style.border_width[3],
                    y: rect.y + style.border_width[0],
                    width: (rect.width - style.border_width[1] - style.border_width[3]).max(0.0),
                    height: (rect.height - style.border_width[0] - style.border_width[2]).max(0.0),
                },
                BackgroundClipMode::ContentBox => {
                    let inset_l = style.border_width[3] + style.padding[3];
                    let inset_r = style.border_width[1] + style.padding[1];
                    let inset_t = style.border_width[0] + style.padding[0];
                    let inset_b = style.border_width[2] + style.padding[2];
                    LayoutRect {
                        x: rect.x + inset_l,
                        y: rect.y + inset_t,
                        width: (rect.width - inset_l - inset_r).max(0.0),
                        height: (rect.height - inset_t - inset_b).max(0.0),
                    }
                }
            };
            if bg_rect.width > 0.0 && bg_rect.height > 0.0 {
                fragment.items.push(SceneItem::FillRect {
                    rect: bg_rect,
                    color: bg,
                });
            }
        }
        let widths = style.border_width;
        let colors = style.border_colors;
        let uniform = widths.iter().all(|w| *w == widths[0])
            && colors.iter().all(|c| *c == colors[0])
            && colors[0] == style.border_color;
        if widths[0] > 0.0 && rect.width > 0.0 && rect.height > 0.0 && uniform {
            fragment.items.push(SceneItem::StrokeBorder {
                rect,
                width: widths[0],
                color: style.border_color,
            });
        } else if widths.iter().any(|w| *w > 0.0)
            && colors.iter().any(|c| c[3] > 0)
            && rect.width > 0.0
            && rect.height > 0.0
        {
            fragment.items.push(SceneItem::BorderSides {
                rect,
                widths,
                colors,
            });
        }
    }

    /// Computes max-content border-box dimensions for shrink-to-fit contexts.
    fn intrinsic_size(&mut self, id: NodeId, style: &ComputedStyle) -> (f32, f32) {
        let pad_h = style.padding[1] + style.padding[3];
        let pad_v = style.padding[0] + style.padding[2];
        let border_h = style.border_width[1] + style.border_width[3];
        let border_v = style.border_width[0] + style.border_width[2];

        match self.doc.node_data(id) {
            Some(NodeData::Text(text)) => {
                let normalized = normalize_ws(text);
                if normalized.is_empty() {
                    (0.0, 0.0)
                } else {
                    let shaped = self.text.shape_text(
                        &normalized,
                        style.font_size,
                        style.font_bold,
                        style.color,
                        None,
                    );
                    (shaped.width.ceil(), shaped.height.ceil())
                }
            }
            Some(NodeData::Element { tag, .. }) if tag.eq_ignore_ascii_case("img") => {
                let (nat_w, nat_h) = self
                    .doc
                    .attr(id, "src")
                    .and_then(|src| decode_image_src(src, self.base_dir))
                    .map(|pm| (f32::from(pm.width()), f32::from(pm.height())))
                    .unwrap_or((0.0, 0.0));
                let (img_w, img_h) = match (style.width, style.height) {
                    (Some(ew), Some(eh)) => (ew, eh),
                    (Some(ew), None) if nat_w > 0.0 => (ew, (nat_h * (ew / nat_w)).max(0.0)),
                    (None, Some(eh)) if nat_h > 0.0 => ((nat_w * (eh / nat_h)).max(0.0), eh),
                    _ => (nat_w, nat_h),
                };
                (img_w, img_h)
            }
            Some(NodeData::Element { .. }) => {
                let children = self.children(id);
                let content_w: f32;
                let content_h: f32;
                let is_row_flex = style.display == DisplayMode::Flex
                    && matches!(
                        style.flex_direction,
                        FlexDirection::Row | FlexDirection::RowReverse
                    );
                if is_row_flex {
                    let mut total_w = 0.0f32;
                    let mut max_h = 0.0f32;
                    let mut count = 0usize;
                    for cid in children {
                        let Some(cs) = self.style_of(cid).cloned() else {
                            continue;
                        };
                        if cs.display == DisplayMode::None || cs.position == PositionMode::Fixed {
                            continue;
                        }
                        if matches!(self.doc.node_data(cid), Some(NodeData::Text(_)))
                            && normalize_ws(match self.doc.node_data(cid) {
                                Some(NodeData::Text(t)) => t,
                                _ => "",
                            })
                            .is_empty()
                        {
                            continue;
                        }
                        let (cw, ch) = self.intrinsic_size(cid, &cs);
                        count += 1;
                        total_w += cs.margin[1] + cw + cs.margin[3];
                        max_h = max_h.max(cs.margin[0] + ch + cs.margin[2]);
                    }
                    if count > 1 {
                        total_w += style.gap[0] * (count - 1) as f32;
                    }
                    content_w = total_w;
                    content_h = max_h;
                } else {
                    // Block / column-flex / table fallback: stack children vertically, taking the
                    // widest child width and the sum of child heights.
                    let mut sum_h = 0.0f32;
                    let mut max_w = 0.0f32;
                    let mut inline_w = 0.0f32;
                    let mut inline_h = 0.0f32;
                    let mut inline_any = false;
                    for cid in children {
                        let Some(cs) = self.style_of(cid).cloned() else {
                            continue;
                        };
                        if cs.display == DisplayMode::None || cs.position == PositionMode::Fixed {
                            continue;
                        }
                        if cs.display == DisplayMode::Inline
                            || cs.display == DisplayMode::InlineBlock
                            || matches!(self.doc.node_data(cid), Some(NodeData::Text(_)))
                        {
                            let (cw, ch) = self.intrinsic_size(cid, &cs);
                            if !matches!(self.doc.node_data(cid), Some(NodeData::Text(_)))
                                || !normalize_ws(match self.doc.node_data(cid) {
                                    Some(NodeData::Text(t)) => t,
                                    _ => "",
                                })
                                .is_empty()
                            {
                                inline_any = true;
                                inline_w += cw + cs.margin[1] + cs.margin[3];
                                inline_h = inline_h.max(ch + cs.margin[0] + cs.margin[2]);
                            }
                        } else {
                            let (cw, ch) = self.intrinsic_size(cid, &cs);
                            sum_h += cs.margin[0] + ch + cs.margin[2];
                            max_w = max_w.max(cs.margin[1] + cw + cs.margin[3]);
                        }
                    }
                    if inline_any {
                        // Inline runs wrap into lines; use a conservative single-line max-content
                        // width so flex items do not needlessly shrink, but stack with blocks.
                        content_w = max_w.max(inline_w);
                        content_h = sum_h + inline_h;
                    } else {
                        content_w = max_w;
                        content_h = sum_h;
                    }
                }
                let w = style.width.unwrap_or(content_w + pad_h + border_h).max(0.0);
                let h = style
                    .height
                    .unwrap_or(content_h + pad_v + border_v)
                    .max(0.0);
                (w, h)
            }
            _ => (0.0, 0.0),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_node(
        &mut self,
        id: NodeId,
        style: &ComputedStyle,
        base_x: f32,
        base_y: f32,
        width: f32,
        forced_height: Option<f32>,
        pos_cb: LayoutRect,
        floats: &mut Vec<FloatBox>,
    ) -> LaidOut {
        let mut dx = 0.0f32;
        let mut dy = 0.0f32;
        if style.position == PositionMode::Relative {
            dx = style.inset[3].unwrap_or(-style.inset[1].unwrap_or(0.0));
            dy = style.inset[0].unwrap_or(-style.inset[2].unwrap_or(0.0));
        }
        let x = base_x + dx;
        let y = base_y + dy;
        let width = width.max(0.0);
        if matches!(
            self.doc.node_data(id),
            Some(NodeData::Element { tag, .. }) if tag.eq_ignore_ascii_case("img")
        ) && let Some(src) = self.doc.attr(id, "src")
            && self.decoded_image_pixels < MAX_DOC_IMAGE_PIXELS
            && let Some(pixmap) = decode_image_src(src, self.base_dir)
        {
            let px_count = u64::from(pixmap.width()).saturating_mul(u64::from(pixmap.height()));
            let next_total = self.decoded_image_pixels.saturating_add(px_count);
            if next_total > MAX_DOC_IMAGE_PIXELS {
                return LaidOut {
                    rect: LayoutRect {
                        x,
                        y,
                        width: 0.0,
                        height: 0.0,
                    },
                    fragment: Fragment::default(),
                };
            }
            self.decoded_image_pixels = next_total;
            let nat_w = f32::from(pixmap.width());
            let nat_h = f32::from(pixmap.height());
            let (img_w, img_h) = match (style.width, style.height.or(forced_height)) {
                (Some(ew), Some(eh)) => (ew, eh),
                (Some(ew), None) if nat_w > 0.0 => (ew, (nat_h * (ew / nat_w)).max(0.0)),
                (None, Some(eh)) if nat_h > 0.0 => ((nat_w * (eh / nat_h)).max(0.0), eh),
                _ => (nat_w, nat_h),
            };
            let rect = LayoutRect {
                x,
                y,
                width: img_w.max(0.0),
                height: img_h.max(0.0),
            };
            let inset_l = style.border_width[3] + style.padding[3];
            let inset_r = style.border_width[1] + style.padding[1];
            let inset_t = style.border_width[0] + style.padding[0];
            let inset_b = style.border_width[2] + style.padding[2];
            let content_rect = LayoutRect {
                x: rect.x + inset_l,
                y: rect.y + inset_t,
                width: (rect.width - inset_l - inset_r).max(0.0),
                height: (rect.height - inset_t - inset_b).max(0.0),
            };
            let mut fragment = Fragment::default();
            Self::push_background_and_border(&mut fragment, rect, style);
            if content_rect.width > 0.0 && content_rect.height > 0.0 {
                fragment.items.push(SceneItem::DrawImage {
                    rect: content_rect,
                    pixmap,
                });
            }
            fragment.rects.insert(id, rect);
            return LaidOut { rect, fragment };
        }
        if style.display == DisplayMode::Table {
            let captions = self.table_caption_children(id);
            if !captions.is_empty() {
                return self.layout_captioned_table(
                    id,
                    style,
                    &captions,
                    x,
                    y,
                    width,
                    forced_height,
                    pos_cb,
                );
            }
        }
        let collapsed_outer = if style.display == DisplayMode::Table
            && style.border_collapse == BorderCollapseMode::Collapse
        {
            Some(self.collapsed_table_outer(id, style))
        } else {
            None
        };
        let effective_borders = collapsed_outer
            .as_ref()
            .map_or(style.border_width, |(widths, _)| *widths);
        let bl = effective_borders[3];
        let br = effective_borders[1];
        let bt = effective_borders[0];
        let bb = effective_borders[2];
        let pl = style.padding[3];
        let pr = style.padding[1];
        let pt = style.padding[0];
        let pb = style.padding[2];
        let content_x = x + bl + pl;
        let content_y = y + bt + pt;
        let content_w = (width - bl - br - pl - pr).max(0.0);

        let initial_height = forced_height.or(style.height);
        let own_pos_cb = if style.position != PositionMode::Static {
            LayoutRect {
                x: x + bl,
                y: y + bt,
                width: (width - bl - br).max(0.0),
                height: initial_height
                    .map(|h| (h - bt - bb).max(0.0))
                    .unwrap_or(0.0),
            }
        } else {
            pos_cb
        };
        let child_pos_cb = if style.position == PositionMode::Fixed {
            self.viewport
        } else {
            own_pos_cb
        };

        let start_float_count = floats.len();
        let mut content = Fragment::default();
        let content_height = match style.display {
            DisplayMode::None => 0.0,
            DisplayMode::Flex => self.layout_flex_children(
                id,
                style,
                content_x,
                content_y,
                content_w,
                child_pos_cb,
                floats,
                &mut content,
            ),
            DisplayMode::Grid => self.layout_grid_children(
                id,
                style,
                content_x,
                content_y,
                content_w,
                child_pos_cb,
                &mut content,
            ),
            DisplayMode::Table => self.layout_table_children(
                id,
                style,
                content_x,
                content_y,
                content_w,
                child_pos_cb,
                &mut content,
            ),
            _ => self.layout_flow_children(
                id,
                style,
                content_x,
                content_y,
                content_w,
                child_pos_cb,
                floats,
                &mut content,
            ),
        };

        let content_height = if content_height <= 0.0 && floats.len() > start_float_count {
            floats[start_float_count..]
                .iter()
                .map(|f| (f.bottom - content_y).max(0.0))
                .fold(0.0f32, f32::max)
        } else {
            content_height
        };

        let height = initial_height
            .unwrap_or(content_height + bt + bb + pt + pb)
            .max(0.0);
        let rect = LayoutRect {
            x,
            y,
            width,
            height,
        };
        let mut fragment = Fragment::default();
        let mut paint_style = style.clone();
        if let Some((widths, colors)) = collapsed_outer {
            paint_style.border_width = widths;
            paint_style.border_colors = colors;
            paint_style.border_color = colors[0];
        }
        Self::push_background_and_border(&mut fragment, rect, &paint_style);
        let clip_rect = if paint_style.overflow_x.clips() || paint_style.overflow_y.clips() {
            let clip_x = paint_style.overflow_x.clips();
            let clip_y = paint_style.overflow_y.clips();
            let inf = 10_000.0_f32;
            let x = if clip_x {
                rect.x + paint_style.border_width[3]
            } else {
                -inf
            };
            let y = if clip_y {
                rect.y + paint_style.border_width[0]
            } else {
                -inf
            };
            let w = if clip_x {
                (rect.width - paint_style.border_width[1] - paint_style.border_width[3]).max(0.0)
            } else {
                inf * 2.0
            };
            let h = if clip_y {
                (rect.height - paint_style.border_width[0] - paint_style.border_width[2]).max(0.0)
            } else {
                inf * 2.0
            };
            Some(LayoutRect {
                x,
                y,
                width: w,
                height: h,
            })
        } else {
            None
        };
        if let Some(clip) = clip_rect {
            fragment.items.push(SceneItem::PushClip { rect: clip });
        }
        fragment.append(content);
        if clip_rect.is_some() {
            fragment.items.push(SceneItem::PopClip);
        }
        fragment.rects.insert(id, rect);
        LaidOut { rect, fragment }
    }

    fn clear_target(&self, clear: ClearMode, y: f32, floats: &[FloatBox]) -> f32 {
        let mut target = y;
        for f in floats {
            let matches = match clear {
                ClearMode::None => false,
                ClearMode::Left => f.side == FloatMode::Left,
                ClearMode::Right => f.side == FloatMode::Right,
                ClearMode::Both => true,
            };
            if matches && f.bottom > y {
                target = target.max(f.bottom);
            }
        }
        target
    }

    fn available_line_range(
        content_x: f32,
        content_w: f32,
        y: f32,
        floats: &[FloatBox],
    ) -> (f32, f32) {
        let mut left = content_x;
        let mut right = content_x + content_w;
        for f in floats {
            if y >= f.top && y < f.bottom {
                if f.side == FloatMode::Left {
                    left = left.max(f.right);
                } else {
                    right = right.min(f.left);
                }
            }
        }
        if right < left {
            right = left;
        }
        (left, right)
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_flow_children(
        &mut self,
        id: NodeId,
        style: &ComputedStyle,
        content_x: f32,
        content_y: f32,
        content_w: f32,
        pos_cb: LayoutRect,
        floats: &mut Vec<FloatBox>,
        fragment: &mut Fragment,
    ) -> f32 {
        let mut cursor_y = content_y;
        let mut pending_margin_bottom = 0.0f32;
        let mut inline_pending: Vec<RawInline> = Vec::new();
        let children = self.children(id);
        let start_float_count = floats.len();

        let mut flow_children: Vec<FlowChild> = Vec::new();
        let mut idx = 0usize;
        while idx < children.len() {
            let cid = children[idx];
            let run_style = if matches!(self.doc.node_data(cid), Some(NodeData::Element { .. })) {
                self.style_of(cid)
                    .cloned()
                    .filter(|cs| is_table_internal(cs.display))
            } else {
                None
            };
            if let Some(first_style) = run_style {
                let mut run = vec![(cid, first_style)];
                idx += 1;
                while idx < children.len() {
                    let nid = children[idx];
                    match self.doc.node_data(nid).cloned() {
                        Some(NodeData::Element { .. }) => {
                            if let Some(cs) = self.style_of(nid).cloned()
                                && is_table_internal(cs.display)
                            {
                                run.push((nid, cs));
                                idx += 1;
                                continue;
                            }
                            break;
                        }
                        Some(NodeData::Text(t)) if t.chars().all(char::is_whitespace) => {
                            idx += 1;
                            continue;
                        }
                        _ => break,
                    }
                }
                flow_children.push(FlowChild::AnonymousTable(run));
                continue;
            }
            flow_children.push(FlowChild::Node(cid));
            idx += 1;
        }

        for item in flow_children {
            let cid = match item {
                FlowChild::Node(cid) => cid,
                FlowChild::AnonymousTable(run) => {
                    cursor_y += pending_margin_bottom;
                    pending_margin_bottom = 0.0;
                    if !inline_pending.is_empty() {
                        let raw = std::mem::take(&mut inline_pending);
                        let res = self.layout_inline(raw, content_x, cursor_y, content_w, floats);
                        cursor_y += res.height;
                        fragment.append(res.fragment);
                    }
                    let height = self.layout_anonymous_table(
                        &run, content_x, cursor_y, content_w, pos_cb, fragment,
                    );
                    cursor_y += height;
                    continue;
                }
            };
            match self.doc.node_data(cid).cloned() {
                Some(NodeData::Text(text)) => {
                    // Whitespace-only text between block siblings does not create an anonymous
                    // block and must not interrupt vertical margin collapsing.
                    if inline_pending.is_empty() && text.chars().all(char::is_whitespace) {
                        continue;
                    }
                    let child_style = self.style_of(cid).cloned().unwrap_or_else(|| style.clone());
                    inline_pending.push(RawInline::Text {
                        text,
                        style: child_style,
                    });
                }
                Some(NodeData::Element { .. }) => {
                    let Some(cs) = self.style_of(cid).cloned() else {
                        continue;
                    };
                    if cs.display == DisplayMode::None {
                        continue;
                    }
                    if style.display == DisplayMode::Table
                        && cs.display == DisplayMode::TableCaption
                    {
                        continue;
                    }
                    if cs.position == PositionMode::Absolute || cs.position == PositionMode::Fixed {
                        let cb = if cs.position == PositionMode::Fixed {
                            self.viewport
                        } else {
                            pos_cb
                        };
                        self.layout_out_of_flow(
                            cid, &cs, cb, content_x, cursor_y, floats, fragment,
                        );
                        continue;
                    }
                    if cs.float != FloatMode::None && cs.position == PositionMode::Static {
                        // Apply any pending bottom margin, then flush inline lines before placing
                        // the float at the current y.
                        cursor_y += pending_margin_bottom;
                        pending_margin_bottom = 0.0;
                        if !inline_pending.is_empty() {
                            let raw = std::mem::take(&mut inline_pending);
                            let res =
                                self.layout_inline(raw, content_x, cursor_y, content_w, floats);
                            cursor_y += res.height;
                            fragment.append(res.fragment);
                        }
                        let (fw, fh) = if let (Some(w), Some(h)) = (cs.width, cs.height) {
                            (w, h)
                        } else {
                            let (iw, ih) = self.intrinsic_size(cid, &cs);
                            (cs.width.unwrap_or(iw), cs.height.unwrap_or(ih))
                        };
                        let outer_w = fw + cs.margin[1] + cs.margin[3];
                        let fy = cursor_y + cs.margin[0];
                        let fx = if cs.float == FloatMode::Left {
                            content_x + cs.margin[3]
                        } else {
                            (content_x + content_w - outer_w + cs.margin[3]).max(content_x)
                        };
                        let laid = self.layout_node(cid, &cs, fx, fy, fw, Some(fh), pos_cb, floats);
                        let r = laid.rect;
                        floats.push(FloatBox {
                            side: cs.float,
                            top: r.y,
                            bottom: rect_bottom(r) + cs.margin[2],
                            left: r.x - cs.margin[3],
                            right: rect_right(r) + cs.margin[1],
                        });
                        fragment.append(laid.fragment);
                        continue;
                    }
                    if cs.display == DisplayMode::Inline || cs.display == DisplayMode::InlineBlock {
                        inline_pending.push(RawInline::Element { id: cid, style: cs });
                        continue;
                    }
                    // Block-level child: flush inline content first.
                    if !inline_pending.is_empty() {
                        cursor_y += pending_margin_bottom;
                        pending_margin_bottom = 0.0;
                        let raw = std::mem::take(&mut inline_pending);
                        let res = self.layout_inline(raw, content_x, cursor_y, content_w, floats);
                        cursor_y += res.height;
                        fragment.append(res.fragment);
                    }
                    cursor_y = self.clear_target(cs.clear, cursor_y, floats);
                    // Adjacent vertical margins collapse to the larger of the two values.
                    let margin_top = pending_margin_bottom.max(cs.margin[0]);
                    let auto_w = (content_w - cs.margin[1] - cs.margin[3]).max(0.0);
                    let child_w = cs.width.unwrap_or(auto_w);
                    let child_y = cursor_y + margin_top;
                    let child_x = content_x + cs.margin[3];
                    let laid =
                        self.layout_node(cid, &cs, child_x, child_y, child_w, None, pos_cb, floats);
                    let flow_height = laid.rect.height;
                    fragment.append(laid.fragment);
                    cursor_y = child_y + flow_height;
                    pending_margin_bottom = cs.margin[2];
                }
                _ => {}
            }
        }
        cursor_y += pending_margin_bottom;
        if !inline_pending.is_empty() {
            let raw = std::mem::take(&mut inline_pending);
            let res = self.layout_inline(raw, content_x, cursor_y, content_w, floats);
            cursor_y += res.height;
            fragment.append(res.fragment);
        }
        let mut content_height = (cursor_y - content_y).max(0.0);
        if floats.len() > start_float_count {
            for f in &floats[start_float_count..] {
                content_height = content_height.max((f.bottom - content_y).max(0.0));
            }
        }
        content_height
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_out_of_flow(
        &mut self,
        id: NodeId,
        cs: &ComputedStyle,
        cb: LayoutRect,
        static_x: f32,
        static_y: f32,
        floats: &mut Vec<FloatBox>,
        fragment: &mut Fragment,
    ) {
        let (intr_w, intr_h) = self.intrinsic_size(id, cs);
        let width = if let Some(w) = cs.width {
            w
        } else if let (Some(left), Some(right)) = (cs.inset[3], cs.inset[1]) {
            (cb.width - left - right - cs.margin[1] - cs.margin[3]).max(0.0)
        } else {
            intr_w
        };
        let height = cs.height.unwrap_or(intr_h);
        let x = if let Some(left) = cs.inset[3] {
            cb.x + left + cs.margin[3]
        } else if let Some(right) = cs.inset[1] {
            cb.x + cb.width - right - width - cs.margin[1]
        } else {
            static_x + cs.margin[3]
        };
        let y = if let Some(top) = cs.inset[0] {
            cb.y + top + cs.margin[0]
        } else if let Some(bottom) = cs.inset[2] {
            cb.y + cb.height - bottom - height - cs.margin[2]
        } else {
            static_y + cs.margin[0]
        };
        let mut local_floats = Vec::new();
        let laid = self.layout_node(id, cs, x, y, width, Some(height), cb, &mut local_floats);
        let _ = floats;
        fragment.append(laid.fragment);
    }

    fn collect_raw_inline(&self, id: NodeId, out: &mut Vec<RawInline>) {
        match self.doc.node_data(id).cloned() {
            Some(NodeData::Text(text)) => {
                if let Some(st) = self.style_of(id) {
                    out.push(RawInline::Text {
                        text,
                        style: st.clone(),
                    });
                }
            }
            Some(NodeData::Element { .. }) => {
                let Some(st) = self.style_of(id).cloned() else {
                    return;
                };
                if st.display == DisplayMode::None {
                    return;
                }
                if st.display == DisplayMode::InlineBlock || (st.position != PositionMode::Static) {
                    out.push(RawInline::Element { id, style: st });
                    return;
                }
                for cid in self.children(id) {
                    self.collect_raw_inline(cid, out);
                }
            }
            _ => {}
        }
    }

    fn expand_atoms(&self, raw: Vec<RawInline>, out: &mut Vec<InlineAtom>) {
        for item in raw {
            match item {
                RawInline::Text { text, style } => {
                    let mut word = String::new();
                    let mut saw_space = false;
                    let flush_word = |word: &mut String, out: &mut Vec<InlineAtom>| {
                        if !word.is_empty() {
                            out.push(InlineAtom::Word {
                                text: std::mem::take(word),
                                style: style.clone(),
                            });
                        }
                    };
                    for ch in text.chars() {
                        if ch.is_whitespace() {
                            flush_word(&mut word, out);
                            if !saw_space {
                                out.push(InlineAtom::Space {
                                    font_size: style.font_size,
                                });
                                saw_space = true;
                            }
                        } else {
                            word.push(ch);
                            saw_space = false;
                        }
                    }
                    flush_word(&mut word, out);
                }
                RawInline::Element { id, style } => {
                    if style.display == DisplayMode::InlineBlock
                        || (style.position != PositionMode::Static)
                    {
                        out.push(InlineAtom::Box { id, style });
                    } else {
                        let mut nested = Vec::new();
                        for cid in self.children(id) {
                            self.collect_raw_inline(cid, &mut nested);
                        }
                        self.expand_atoms(nested, out);
                    }
                }
            }
        }
    }

    fn layout_inline(
        &mut self,
        raw: Vec<RawInline>,
        content_x: f32,
        content_y: f32,
        content_w: f32,
        floats: &[FloatBox],
    ) -> InlineResult {
        let mut atoms = Vec::new();
        self.expand_atoms(raw, &mut atoms);

        let mut fragment = Fragment::default();
        let mut y = content_y;
        let mut line_height = 0.0f32;
        let mut line_has_content = false;
        let (mut line_left, mut line_right) =
            Self::available_line_range(content_x, content_w, y, floats);
        let mut pen_x = line_left;
        let mut pending_space = false;
        let mut space_width = 0.0f32;

        for atom in atoms {
            match atom {
                InlineAtom::Space { font_size } => {
                    if line_has_content {
                        pending_space = true;
                        space_width = self.measure_space_width(font_size);
                    }
                }
                InlineAtom::Word { text, style } => {
                    let shaped = self.text.shape_text(
                        &text,
                        style.font_size,
                        style.font_bold,
                        style.color,
                        None,
                    );
                    let word_w = shaped.width;
                    let word_h = shaped.height.max(style.font_size * 1.35).max(1.0);
                    let extra_space = if pending_space { space_width } else { 0.0 };
                    if line_has_content && pen_x + extra_space + word_w > line_right + 0.5 {
                        y += line_height.max(word_h);
                        line_height = 0.0;
                        line_has_content = false;
                        pending_space = false;
                        let (l, r) = Self::available_line_range(content_x, content_w, y, floats);
                        line_left = l;
                        line_right = r;
                        pen_x = line_left;
                    }
                    if pending_space {
                        pen_x += extra_space;
                        pending_space = false;
                    }
                    if !line_has_content {
                        pen_x = pen_x.max(line_left);
                    }
                    let origin_x = pen_x;
                    for run in shaped.runs {
                        fragment.items.push(SceneItem::DrawGlyphRun {
                            origin: [origin_x, y],
                            run,
                        });
                    }
                    pen_x += word_w;
                    line_height = line_height.max(word_h);
                    line_has_content = true;
                }
                InlineAtom::Box { id, style } => {
                    let (intr_w, intr_h) = self.intrinsic_size(id, &style);
                    let bw = style.width.unwrap_or(intr_w);
                    let bh = style.height.unwrap_or(intr_h);
                    let outer_w = style.margin[3] + bw + style.margin[1];
                    let extra_space = if pending_space { space_width } else { 0.0 };
                    if line_has_content && pen_x + extra_space + outer_w > line_right + 0.5 {
                        y += line_height.max(style.margin[0] + bh + style.margin[2]);
                        line_height = 0.0;
                        line_has_content = false;
                        pending_space = false;
                        let (l, r) = Self::available_line_range(content_x, content_w, y, floats);
                        line_left = l;
                        line_right = r;
                        pen_x = line_left;
                    }
                    if pending_space {
                        pen_x += extra_space;
                        pending_space = false;
                    }
                    if !line_has_content {
                        pen_x = pen_x.max(line_left);
                    }
                    let bx = pen_x + style.margin[3];
                    let by = y + style.margin[0];
                    let mut local_floats = Vec::new();
                    let laid = self.layout_node(
                        id,
                        &style,
                        bx,
                        by,
                        bw,
                        Some(bh),
                        self.viewport,
                        &mut local_floats,
                    );
                    fragment.append(laid.fragment);
                    pen_x += outer_w;
                    line_height = line_height.max(style.margin[0] + bh + style.margin[2]);
                    line_has_content = true;
                }
            }
        }
        if line_has_content {
            y += line_height;
        }
        InlineResult {
            height: (y - content_y).max(0.0),
            fragment,
        }
    }

    fn measure_space_width(&mut self, font_size: f32) -> f32 {
        // Parley trims trailing whitespace from layout width, so measure a word pair instead.
        let with_space = self
            .text
            .shape_text("a a", font_size, false, [0, 0, 0, 255], None)
            .width;
        let without_space = self
            .text
            .shape_text("aa", font_size, false, [0, 0, 0, 255], None)
            .width;
        let measured = with_space - without_space;
        if measured > 0.5 {
            measured
        } else {
            font_size * 0.28
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_grid_children(
        &mut self,
        id: NodeId,
        style: &ComputedStyle,
        content_x: f32,
        content_y: f32,
        content_w: f32,
        pos_cb: LayoutRect,
        fragment: &mut Fragment,
    ) -> f32 {
        let Some(node) = self.doc.arena().get(id) else {
            return 0.0;
        };
        let children: Vec<NodeId> = node.children.clone();
        let mut items = Vec::new();
        for cid in children {
            if matches!(self.doc.node_data(cid), Some(NodeData::Text(t)) if t.trim().is_empty())
                || matches!(
                    self.doc.node_data(cid),
                    Some(NodeData::Comment(_) | NodeData::Doctype { .. })
                )
            {
                continue;
            }
            let Some(cs) = self.style_of(cid).cloned() else {
                continue;
            };
            if cs.display == DisplayMode::None {
                continue;
            }
            if matches!(cs.position, PositionMode::Absolute | PositionMode::Fixed) {
                let cb = if cs.position == PositionMode::Fixed {
                    self.viewport
                } else {
                    pos_cb
                };
                let mut dummy_floats = Vec::new();
                self.layout_out_of_flow(
                    cid,
                    &cs,
                    cb,
                    content_x,
                    content_y,
                    &mut dummy_floats,
                    fragment,
                );
                continue;
            }
            items.push((cid, cs));
        }
        if items.is_empty() {
            return 0.0;
        }

        let col_gap = style.gap[0];
        let row_gap = style.gap[1];
        let tracks = if style.grid_template_columns.is_empty() {
            vec![GridTrack::Fr(1.0)]
        } else {
            style.grid_template_columns.clone()
        };
        let num_cols = tracks.len().max(1);
        let total_col_gap = col_gap * (num_cols.saturating_sub(1) as f32);
        let mut col_widths = vec![0.0f32; num_cols];
        let mut fixed_used = 0.0f32;
        let mut total_fr = 0.0f32;
        for (i, t) in tracks.iter().enumerate() {
            match *t {
                GridTrack::Px(px) => {
                    col_widths[i] = px;
                    fixed_used += px;
                }
                GridTrack::Percent(pct) => {
                    let w = (content_w * pct).max(0.0);
                    col_widths[i] = w;
                    fixed_used += w;
                }
                GridTrack::Fr(fr) => {
                    total_fr += fr;
                }
                GridTrack::Auto => {
                    total_fr += 1.0;
                }
            }
        }
        let free = (content_w - total_col_gap - fixed_used).max(0.0);
        if total_fr > 0.0 {
            let unit = free / total_fr;
            for (i, t) in tracks.iter().enumerate() {
                match *t {
                    GridTrack::Fr(fr) => col_widths[i] = fr * unit,
                    GridTrack::Auto => col_widths[i] = unit,
                    _ => {}
                }
            }
        }

        let mut col_xs = Vec::with_capacity(num_cols);
        let mut cx = content_x;
        for &w in &col_widths {
            col_xs.push(cx);
            cx += w + col_gap;
        }

        let num_rows = items.len().div_ceil(num_cols);
        let mut y = content_y;
        for row_idx in 0..num_rows {
            let explicit_row_h = style
                .grid_template_rows
                .get(row_idx)
                .and_then(|t| match *t {
                    GridTrack::Px(px) => Some(px),
                    _ => None,
                });
            let mut row_h = explicit_row_h.unwrap_or(0.0);
            for col_idx in 0..num_cols {
                let item_idx = row_idx * num_cols + col_idx;
                let Some((cid, cs)) = items.get(item_idx) else {
                    break;
                };
                let cell_w = col_widths[col_idx];
                let cell_x = col_xs[col_idx];
                let item_style = cs.clone();
                let item_w = item_style
                    .width
                    .unwrap_or((cell_w - item_style.margin[1] - item_style.margin[3]).max(0.0));
                let forced_h = item_style.height.or_else(|| {
                    explicit_row_h
                        .map(|eh| (eh - item_style.margin[0] - item_style.margin[2]).max(0.0))
                });
                let mut dummy_floats = Vec::new();
                let laid = self.layout_node(
                    *cid,
                    &item_style,
                    cell_x + item_style.margin[3],
                    y + item_style.margin[0],
                    item_w,
                    forced_h,
                    pos_cb,
                    &mut dummy_floats,
                );
                let total_h = laid.rect.height + item_style.margin[0] + item_style.margin[2];
                if explicit_row_h.is_none() {
                    row_h = row_h.max(total_h);
                }
                fragment.append(laid.fragment);
            }
            y += row_h;
            if row_idx + 1 < num_rows {
                y += row_gap;
            }
        }
        (y - content_y).max(0.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_flex_children(
        &mut self,
        id: NodeId,
        style: &ComputedStyle,
        content_x: f32,
        content_y: f32,
        content_w: f32,
        pos_cb: LayoutRect,
        floats: &mut Vec<FloatBox>,
        fragment: &mut Fragment,
    ) -> f32 {
        let is_row = matches!(
            style.flex_direction,
            FlexDirection::Row | FlexDirection::RowReverse
        );
        let children = self.children(id);
        let mut items: Vec<(NodeId, ComputedStyle)> = Vec::new();
        for cid in children {
            if matches!(self.doc.node_data(cid), Some(NodeData::Text(t)) if t.trim().is_empty())
                || matches!(
                    self.doc.node_data(cid),
                    Some(NodeData::Comment(_) | NodeData::Doctype { .. })
                )
            {
                continue;
            }
            let Some(cs) = self.style_of(cid).cloned() else {
                continue;
            };
            if cs.display == DisplayMode::None {
                continue;
            }
            if cs.position == PositionMode::Absolute || cs.position == PositionMode::Fixed {
                let cb = if cs.position == PositionMode::Fixed {
                    self.viewport
                } else {
                    pos_cb
                };
                self.layout_out_of_flow(cid, &cs, cb, content_x, content_y, floats, fragment);
                continue;
            }
            if matches!(self.doc.node_data(cid), Some(NodeData::Text(_))) {
                // Ignore whitespace-only text nodes between flex items; non-empty text is
                // treated as an inline-level flex item.
                if let Some(NodeData::Text(t)) = self.doc.node_data(cid)
                    && normalize_ws(t).is_empty()
                {
                    continue;
                }
            }
            items.push((cid, cs));
        }

        if is_row {
            let mut x = content_x;
            let mut max_h = 0.0f32;
            let mut laid_items = Vec::new();
            for (idx, (cid, cs)) in items.iter().enumerate() {
                let (intr_w, intr_h) = self.intrinsic_size(*cid, cs);
                let bw = cs.width.unwrap_or(intr_w);
                let bh = cs.height.unwrap_or(intr_h);
                let bx = x + cs.margin[3];
                let by = content_y + cs.margin[0];
                let laid =
                    self.layout_node(*cid, cs, bx, by, bw, Some(bh), pos_cb, &mut Vec::new());
                x = bx + bw + cs.margin[1];
                if idx + 1 < items.len() {
                    x += style.gap[0];
                }
                max_h = max_h.max(cs.margin[0] + laid.rect.height + cs.margin[2]);
                laid_items.push(laid);
            }
            for laid in laid_items {
                fragment.append(laid.fragment);
            }
            max_h
        } else {
            let mut y = content_y;
            let mut total_h = 0.0f32;
            for (idx, (cid, cs)) in items.iter().enumerate() {
                let (intr_w, intr_h) = self.intrinsic_size(*cid, cs);
                let auto_w = (content_w - cs.margin[1] - cs.margin[3]).max(0.0);
                let bw = cs.width.unwrap_or(auto_w.max(intr_w.min(auto_w)));
                let bh = cs.height.unwrap_or(intr_h);
                let bx = content_x + cs.margin[3];
                let by = y + cs.margin[0];
                let laid =
                    self.layout_node(*cid, cs, bx, by, bw, Some(bh), pos_cb, &mut Vec::new());
                y = by + bh + cs.margin[2];
                if idx + 1 < items.len() {
                    y += style.gap[1];
                }
                total_h = total_h.max(y - content_y);
                fragment.append(laid.fragment);
            }
            total_h
        }
    }

    fn anonymous_table_rows_for_run(&self, run: &[(NodeId, ComputedStyle)]) -> Vec<TableRowInfo> {
        fn flush_cells(rows: &mut Vec<TableRowInfo>, cells: &mut Vec<(NodeId, ComputedStyle)>) {
            if cells.is_empty() {
                return;
            }
            rows.push(TableRowInfo {
                node: None,
                group: None,
                group_style: None,
                style: None,
                cells: std::mem::take(cells),
            });
        }
        let mut rows = Vec::new();
        let mut pending_cells: Vec<(NodeId, ComputedStyle)> = Vec::new();
        for (cid, cs) in run {
            match cs.display {
                DisplayMode::TableCell => pending_cells.push((*cid, cs.clone())),
                DisplayMode::TableRow => {
                    flush_cells(&mut rows, &mut pending_cells);
                    let cells: Vec<(NodeId, ComputedStyle)> = self
                        .children(*cid)
                        .into_iter()
                        .filter_map(|ccid| {
                            let ccs = self.style_of(ccid)?.clone();
                            (ccs.display == DisplayMode::TableCell
                                && ccs.display != DisplayMode::None)
                                .then_some((ccid, ccs))
                        })
                        .collect();
                    rows.push(TableRowInfo {
                        node: Some(*cid),
                        group: None,
                        group_style: None,
                        style: Some(cs.clone()),
                        cells,
                    });
                }
                DisplayMode::TableRowGroup => {
                    flush_cells(&mut rows, &mut pending_cells);
                    rows.extend(collect_table_rows(self, *cid));
                }
                _ => {}
            }
        }
        flush_cells(&mut rows, &mut pending_cells);
        rows
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_anonymous_table(
        &mut self,
        run: &[(NodeId, ComputedStyle)],
        x: f32,
        y: f32,
        width: f32,
        pos_cb: LayoutRect,
        fragment: &mut Fragment,
    ) -> f32 {
        let rows = self.anonymous_table_rows_for_run(run);
        if rows.is_empty() {
            return 0.0;
        }
        let border_collapse = rows
            .iter()
            .flat_map(|row| row.cells.iter())
            .next()
            .map_or(BorderCollapseMode::Separate, |(_, cs)| cs.border_collapse);
        let anon_style = ComputedStyle {
            display: DisplayMode::Table,
            border_collapse,
            ..ComputedStyle::default()
        };
        if border_collapse == BorderCollapseMode::Collapse {
            let (widths, colors) = self.collapsed_outer_from_rows(&anon_style, &rows, &[]);
            let (bl, br, bt, bb) = (widths[3], widths[1], widths[0], widths[2]);
            let content_x = x + bl;
            let content_y = y + bt;
            let content_w = (width - bl - br).max(0.0);
            let mut inner = Fragment::default();
            let content_height = self.layout_table_rows(
                &anon_style,
                &rows,
                &[],
                content_x,
                content_y,
                content_w,
                pos_cb,
                &mut inner,
            );
            let grid_height = (content_height + bt + bb).max(0.0);
            let grid_rect = LayoutRect {
                x,
                y,
                width,
                height: grid_height,
            };
            let mut paint_style = anon_style;
            paint_style.border_width = widths;
            paint_style.border_colors = colors;
            paint_style.border_color = colors[0];
            Self::push_background_and_border(fragment, grid_rect, &paint_style);
            fragment.append(inner);
            grid_height
        } else {
            let mut inner = Fragment::default();
            let height =
                self.layout_table_rows(&anon_style, &rows, &[], x, y, width, pos_cb, &mut inner);
            fragment.append(inner);
            height
        }
    }

    fn table_caption_children(&self, id: NodeId) -> Vec<(NodeId, ComputedStyle)> {
        self.children(id)
            .into_iter()
            .filter_map(|cid| {
                let cs = self.style_of(cid).cloned()?;
                (cs.display == DisplayMode::TableCaption && cs.display != DisplayMode::None)
                    .then_some((cid, cs))
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_captioned_table(
        &mut self,
        id: NodeId,
        style: &ComputedStyle,
        captions: &[(NodeId, ComputedStyle)],
        x: f32,
        y: f32,
        width: f32,
        forced_height: Option<f32>,
        pos_cb: LayoutRect,
    ) -> LaidOut {
        let collapsed_outer = if style.border_collapse == BorderCollapseMode::Collapse {
            Some(self.collapsed_table_outer(id, style))
        } else {
            None
        };
        let effective_borders = collapsed_outer
            .as_ref()
            .map_or(style.border_width, |(widths, _)| *widths);
        let (bl, br, bt, bb) = (
            effective_borders[3],
            effective_borders[1],
            effective_borders[0],
            effective_borders[2],
        );
        let (pl, pr, pt, pb) = (
            style.padding[3],
            style.padding[1],
            style.padding[0],
            style.padding[2],
        );
        let content_w = (width - bl - br - pl - pr).max(0.0);
        let initial_height = forced_height.or(style.height);

        let mut top_fragments: Vec<Fragment> = Vec::new();
        let mut bottom_captions: Vec<(NodeId, ComputedStyle)> = Vec::new();
        let mut cursor = y;
        for (caption_id, caption_style) in captions {
            if caption_style.caption_side == CaptionSideMode::Bottom {
                bottom_captions.push((*caption_id, caption_style.clone()));
                continue;
            }
            let caption_x = x + caption_style.margin[3];
            let caption_w = (width - caption_style.margin[1] - caption_style.margin[3]).max(0.0);
            let caption_y = cursor + caption_style.margin[0];
            let mut local_floats = Vec::new();
            let laid = self.layout_node(
                *caption_id,
                caption_style,
                caption_x,
                caption_y,
                caption_w,
                None,
                pos_cb,
                &mut local_floats,
            );
            cursor = caption_y + laid.rect.height + caption_style.margin[2];
            top_fragments.push(laid.fragment);
        }
        let grid_y = cursor;

        let own_pos_cb = if style.position != PositionMode::Static {
            LayoutRect {
                x: x + bl,
                y: grid_y + bt,
                width: (width - bl - br).max(0.0),
                height: initial_height
                    .map(|h| (h - bt - bb).max(0.0))
                    .unwrap_or(0.0),
            }
        } else {
            pos_cb
        };
        let child_pos_cb = if style.position == PositionMode::Fixed {
            self.viewport
        } else {
            own_pos_cb
        };
        let content_x = x + bl + pl;
        let content_y = grid_y + bt + pt;
        let mut grid_fragment = Fragment::default();
        let grid_content_height = self.layout_table_children(
            id,
            style,
            content_x,
            content_y,
            content_w,
            child_pos_cb,
            &mut grid_fragment,
        );
        let grid_height = initial_height
            .unwrap_or(grid_content_height + bt + bb + pt + pb)
            .max(0.0);

        let mut bottom_fragments: Vec<Fragment> = Vec::new();
        let mut bottom_cursor = grid_y + grid_height;
        for (caption_id, caption_style) in bottom_captions {
            let caption_x = x + caption_style.margin[3];
            let caption_w = (width - caption_style.margin[1] - caption_style.margin[3]).max(0.0);
            let caption_y = bottom_cursor + caption_style.margin[0];
            let mut local_floats = Vec::new();
            let laid = self.layout_node(
                caption_id,
                &caption_style,
                caption_x,
                caption_y,
                caption_w,
                None,
                pos_cb,
                &mut local_floats,
            );
            bottom_cursor = caption_y + laid.rect.height + caption_style.margin[2];
            bottom_fragments.push(laid.fragment);
        }

        let wrapper_height = (bottom_cursor - y).max(0.0);
        let rect = LayoutRect {
            x,
            y,
            width,
            height: wrapper_height,
        };
        let grid_rect = LayoutRect {
            x,
            y: grid_y,
            width,
            height: grid_height,
        };
        let mut fragment = Fragment::default();
        let mut paint_style = style.clone();
        if let Some((widths, colors)) = collapsed_outer {
            paint_style.border_width = widths;
            paint_style.border_colors = colors;
            paint_style.border_color = colors[0];
        }
        Self::push_background_and_border(&mut fragment, grid_rect, &paint_style);
        fragment.append(grid_fragment);
        for top_fragment in top_fragments {
            fragment.append(top_fragment);
        }
        for bottom_fragment in bottom_fragments {
            fragment.append(bottom_fragment);
        }
        fragment.rects.insert(id, rect);
        LaidOut { rect, fragment }
    }

    fn collapsed_table_outer(&self, id: NodeId, style: &ComputedStyle) -> ([f32; 4], [[u8; 4]; 4]) {
        let rows = collect_table_rows(self, id);
        let (ncols, _) = place_table_cells(self, &rows);
        let cols = collect_table_columns(self, id, ncols);
        self.collapsed_outer_from_rows(style, &rows, &cols)
    }

    fn collapsed_outer_from_rows(
        &self,
        style: &ComputedStyle,
        rows: &[TableRowInfo],
        cols: &[ColumnSlot],
    ) -> ([f32; 4], [[u8; 4]; 4]) {
        let row_count = rows.len();
        let (ncols, placed) = place_table_cells(self, rows);
        let mut widths = style.border_width;
        let mut colors = style.border_colors;
        if ncols == 0 || row_count == 0 {
            return (widths, colors);
        }
        let rtl = style.direction == DirectionMode::Rtl;
        // Column and column-group borders have lower priority than rows/cells; merge them
        // first so that row-group, row, and cell borders win ties.
        if !cols.is_empty() {
            let (left_edge, right_edge) = if rtl {
                (&cols[ncols - 1].left, &cols[0].right)
            } else {
                (&cols[0].left, &cols[ncols - 1].right)
            };
            merge_outer_border(&mut widths, &mut colors, 3, left_edge.0, left_edge.1);
            merge_outer_border(&mut widths, &mut colors, 1, right_edge.0, right_edge.1);
        }
        let mut seen_groups: Vec<NodeId> = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let (first, last) = row_group_edge_flags(rows, r);
            if let Some(gid) = row.group
                && let Some(gs) = &row.group_style
            {
                if first {
                    merge_outer_border(
                        &mut widths,
                        &mut colors,
                        0,
                        gs.border_width[0],
                        gs.border_colors[0],
                    );
                }
                if last {
                    merge_outer_border(
                        &mut widths,
                        &mut colors,
                        2,
                        gs.border_width[2],
                        gs.border_colors[2],
                    );
                }
                if !seen_groups.contains(&gid) {
                    seen_groups.push(gid);
                    merge_outer_border(
                        &mut widths,
                        &mut colors,
                        1,
                        gs.border_width[1],
                        gs.border_colors[1],
                    );
                    merge_outer_border(
                        &mut widths,
                        &mut colors,
                        3,
                        gs.border_width[3],
                        gs.border_colors[3],
                    );
                }
            }
            if let Some(rs) = &row.style {
                if r == 0 {
                    merge_outer_border(
                        &mut widths,
                        &mut colors,
                        0,
                        rs.border_width[0],
                        rs.border_colors[0],
                    );
                }
                if r + 1 == row_count {
                    merge_outer_border(
                        &mut widths,
                        &mut colors,
                        2,
                        rs.border_width[2],
                        rs.border_colors[2],
                    );
                }
                merge_outer_border(
                    &mut widths,
                    &mut colors,
                    1,
                    rs.border_width[1],
                    rs.border_colors[1],
                );
                merge_outer_border(
                    &mut widths,
                    &mut colors,
                    3,
                    rs.border_width[3],
                    rs.border_colors[3],
                );
            }
        }
        for cell in &placed {
            let cs = &cell.style;
            if cell.row == 0 {
                merge_outer_border(
                    &mut widths,
                    &mut colors,
                    0,
                    cs.border_width[0],
                    cs.border_colors[0],
                );
            }
            if cell.row + cell.rowspan == row_count {
                merge_outer_border(
                    &mut widths,
                    &mut colors,
                    2,
                    cs.border_width[2],
                    cs.border_colors[2],
                );
            }
            // Physical outer edges mirror logical column order under `direction: rtl`.
            let at_physical_right = if rtl {
                cell.col == 0
            } else {
                cell.col + cell.colspan == ncols
            };
            let at_physical_left = if rtl {
                cell.col + cell.colspan == ncols
            } else {
                cell.col == 0
            };
            if at_physical_right {
                merge_outer_border(
                    &mut widths,
                    &mut colors,
                    1,
                    cs.border_width[1],
                    cs.border_colors[1],
                );
            }
            if at_physical_left {
                merge_outer_border(
                    &mut widths,
                    &mut colors,
                    3,
                    cs.border_width[3],
                    cs.border_colors[3],
                );
            }
        }
        (widths, colors)
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_table_rows(
        &mut self,
        style: &ComputedStyle,
        rows: &[TableRowInfo],
        cols: &[ColumnSlot],
        content_x: f32,
        content_y: f32,
        content_w: f32,
        pos_cb: LayoutRect,
        fragment: &mut Fragment,
    ) -> f32 {
        let row_count = rows.len();
        let (ncols, placed) = place_table_cells(self, rows);
        if ncols == 0 {
            return 0.0;
        }
        let collapsed = style.border_collapse == BorderCollapseMode::Collapse;
        let (spacing_h, spacing_v) = if collapsed {
            (0.0, 0.0)
        } else {
            (style.border_spacing[0], style.border_spacing[1])
        };
        let strip_borders = |cs: &ComputedStyle| -> ComputedStyle {
            let mut out = cs.clone();
            out.border_width = [0.0; 4];
            out.border_colors = [[0, 0, 0, 0]; 4];
            out.border_color = [0, 0, 0, 0];
            out
        };
        // Cell borders are painted separately (collapsed lines, or by the cell itself in the
        // separate model). Row and row-group borders are ignored in the separate model.
        let borderless_style = |cs: &ComputedStyle| -> ComputedStyle {
            if collapsed {
                strip_borders(cs)
            } else {
                cs.clone()
            }
        };
        let rtl = style.direction == DirectionMode::Rtl;
        let rows_top = content_y;
        let mut col_w = vec![0.0f32; ncols];
        let mut specified = vec![false; ncols];
        for (idx, slot) in cols.iter().enumerate() {
            if let Some(w) = slot.width {
                col_w[idx] = col_w[idx].max(w);
                specified[idx] = true;
            }
        }
        for cell in &placed {
            if let Some(w) = cell.style.width {
                if cell.colspan == 1 {
                    col_w[cell.col] = col_w[cell.col].max(w);
                    specified[cell.col] = true;
                } else {
                    let per = w / cell.colspan as f32;
                    let end = (cell.col + cell.colspan).min(ncols);
                    for idx in cell.col..end {
                        col_w[idx] = col_w[idx].max(per);
                        specified[idx] = true;
                    }
                }
            }
        }
        let any_specified = specified.iter().any(|s| *s);
        let specified_sum: f32 = col_w.iter().sum();
        let available_for_cols = (content_w - (ncols as f32 - 1.0).max(0.0) * spacing_h).max(0.0);
        if !any_specified {
            if ncols > 0 {
                col_w = vec![available_for_cols / ncols as f32; ncols];
            }
        } else if specified_sum <= available_for_cols {
            let leftover = available_for_cols - specified_sum;
            let unspecified = specified.iter().filter(|s| !**s).count();
            if unspecified > 0 {
                let share = leftover / unspecified as f32;
                for idx in 0..ncols {
                    if !specified[idx] {
                        col_w[idx] = share;
                    }
                }
            } else if specified_sum > 0.0 {
                for w in &mut col_w {
                    *w += leftover * (*w / specified_sum);
                }
            }
        } else if specified_sum > available_for_cols {
            let scale = if specified_sum > 0.0 {
                available_for_cols / specified_sum
            } else {
                0.0
            };
            for w in &mut col_w {
                *w *= scale;
            }
        }
        let total_col_w: f32 = col_w.iter().sum();
        // CSS ignores padding on table row groups and rows in both border models.
        let row_padding: Vec<[f32; 4]> = vec![[0.0; 4]; row_count];
        let row_x = |r: usize| content_x + row_padding[r][3];
        let row_inner_w = |r: usize| (content_w - row_padding[r][3] - row_padding[r][1]).max(0.0);
        let row_scale = |r: usize| {
            if total_col_w > 0.0 {
                let avail = (row_inner_w(r) - (ncols as f32 - 1.0).max(0.0) * spacing_h).max(0.0);
                avail / total_col_w
            } else {
                0.0
            }
        };
        let col_span_width = |col: usize, colspan: usize| -> f32 {
            col_w[col..(col + colspan).min(ncols)].iter().sum()
        };
        let col_prefix = |col: usize| -> f32 { col_w[..col.min(ncols)].iter().sum() };
        let col_left_offset = |row: usize, col: usize, span: usize| -> f32 {
            let scale = row_scale(row);
            if rtl {
                let right_cols = ncols.saturating_sub(col + span);
                (col_prefix(ncols) - col_prefix(col + span)) * scale + right_cols as f32 * spacing_h
            } else {
                col_prefix(col) * scale + col as f32 * spacing_h
            }
        };
        let mut row_h = vec![0.0f32; row_count];
        let mut spanning_heights: Vec<(usize, usize, f32)> = Vec::new();
        for cell in &placed {
            let cw = col_span_width(cell.col, cell.colspan) * row_scale(cell.row);
            let cell_style = borderless_style(&cell.style);
            let mut local_floats = Vec::new();
            let laid = self.layout_node(
                cell.id,
                &cell_style,
                row_x(cell.row),
                content_y,
                cw,
                cell_style.height,
                pos_cb,
                &mut local_floats,
            );
            if cell.rowspan == 1 {
                row_h[cell.row] = row_h[cell.row].max(laid.rect.height);
            } else {
                spanning_heights.push((cell.row, cell.rowspan, laid.rect.height));
            }
        }
        for (r, rowspan, needed) in spanning_heights {
            let span_sum: f32 = row_h[r..r + rowspan].iter().sum();
            if needed > span_sum {
                let extra = (needed - span_sum) / rowspan as f32;
                for height in &mut row_h[r..r + rowspan] {
                    *height += extra;
                }
            }
        }

        let mut group_top_pad = vec![0.0f32; row_count];
        let mut group_bottom_pad = vec![0.0f32; row_count];
        for r in 0..row_count {
            let (first, last) = row_group_edge_flags(rows, r);
            if rows[r].group.is_some() {
                if first {
                    group_top_pad[r] = row_padding[r][0];
                }
                if last {
                    group_bottom_pad[r] = row_padding[r][2];
                }
            }
        }

        let mut row_rects: Vec<LayoutRect> = Vec::with_capacity(row_count);
        let mut cursor = rows_top;
        for r in 0..row_count {
            cursor += group_top_pad[r];
            row_rects.push(LayoutRect {
                x: row_x(r),
                y: cursor,
                width: row_inner_w(r),
                height: row_h[r],
            });
            cursor += row_h[r] + group_bottom_pad[r];
            if r + 1 < row_count {
                cursor += spacing_v;
            }
        }
        let mut group_rects: HashMap<NodeId, LayoutRect> = HashMap::new();
        let mut group_styles: HashMap<NodeId, ComputedStyle> = HashMap::new();
        for (r, row) in rows.iter().enumerate() {
            let row_rect = row_rects[r];
            if let Some(group_id) = row.group {
                let entry = group_rects.entry(group_id).or_insert(LayoutRect {
                    x: content_x,
                    y: row_rect.y - group_top_pad[r],
                    width: content_w,
                    height: 0.0,
                });
                let bottom = row_rect.y + row_rect.height + group_bottom_pad[r];
                entry.height = (bottom - entry.y).max(entry.height);
                if let Some(gs) = &row.group_style {
                    group_styles.insert(group_id, gs.clone());
                }
            }
        }
        // Paint row-group backgrounds first, then row backgrounds, so cells stay on top.
        for (gid, rect) in &group_rects {
            fragment.rects.insert(*gid, *rect);
            if let Some(gs) = group_styles.get(gid) {
                let paint_style = strip_borders(gs);
                Self::push_background_and_border(fragment, *rect, &paint_style);
            }
        }
        for (r, row) in rows.iter().enumerate() {
            let row_rect = row_rects[r];
            if let Some(row_style) = &row.style {
                let paint_style = strip_borders(row_style);
                let mut row_fragment = Fragment::default();
                Self::push_background_and_border(&mut row_fragment, row_rect, &paint_style);
                if let Some(row_id) = row.node {
                    row_fragment.rects.insert(row_id, row_rect);
                }
                fragment.rects.extend(row_fragment.rects);
                fragment.items.extend(row_fragment.items);
            }
        }
        for cell in &placed {
            let scale = row_scale(cell.row);
            let cw = col_span_width(cell.col, cell.colspan) * scale;
            let cell_x = row_x(cell.row) + col_left_offset(cell.row, cell.col, cell.colspan);
            let cell_y = row_rects[cell.row].y;
            let end_row = cell.row + cell.rowspan - 1;
            let cell_height = (row_rects[end_row].y + row_h[end_row] - cell_y).max(0.0);
            let cell_style = borderless_style(&cell.style);
            let mut local_floats = Vec::new();
            let laid = self.layout_node(
                cell.id,
                &cell_style,
                cell_x,
                cell_y,
                cw,
                Some(cell_height),
                pos_cb,
                &mut local_floats,
            );
            fragment.append(laid.fragment);
        }
        if collapsed {
            let mut vlines = vec![(0.0f32, [0u8; 4]); ncols + 1];
            let mut hlines = vec![(0.0f32, [0u8; 4]); row_count + 1];
            // Column and column-group vertical borders are merged before row/cell borders so
            // cells win equal-width ties. `vlines` is indexed in physical left-to-right order.
            for (idx, slot) in cols.iter().enumerate() {
                let (left_b, right_b) = if rtl {
                    (ncols - idx - 1, ncols - idx)
                } else {
                    (idx, idx + 1)
                };
                merge_collapsed_border(&mut vlines[left_b], slot.left.0, slot.left.1);
                merge_collapsed_border(&mut vlines[right_b], slot.right.0, slot.right.1);
            }
            for r in 0..row_count {
                let (first, last) = row_group_edge_flags(rows, r);
                if rows[r].group.is_some()
                    && let Some(gs) = &rows[r].group_style
                {
                    if first && r > 0 {
                        merge_collapsed_border(
                            &mut hlines[r],
                            gs.border_width[0],
                            gs.border_colors[0],
                        );
                    }
                    if last && r + 1 < row_count {
                        merge_collapsed_border(
                            &mut hlines[r + 1],
                            gs.border_width[2],
                            gs.border_colors[2],
                        );
                    }
                }
                if let Some(rs) = &rows[r].style {
                    if r > 0 {
                        merge_collapsed_border(
                            &mut hlines[r],
                            rs.border_width[0],
                            rs.border_colors[0],
                        );
                    }
                    if r + 1 < row_count {
                        merge_collapsed_border(
                            &mut hlines[r + 1],
                            rs.border_width[2],
                            rs.border_colors[2],
                        );
                    }
                }
            }
            for cell in &placed {
                let cs = &cell.style;
                if cell.col > 0 {
                    let boundary = if rtl { ncols - cell.col } else { cell.col };
                    merge_collapsed_border(
                        &mut vlines[boundary],
                        cs.border_width[3],
                        cs.border_colors[3],
                    );
                }
                if cell.col + cell.colspan < ncols {
                    let boundary = if rtl {
                        ncols - cell.col - cell.colspan
                    } else {
                        cell.col + cell.colspan
                    };
                    merge_collapsed_border(
                        &mut vlines[boundary],
                        cs.border_width[1],
                        cs.border_colors[1],
                    );
                }
                if cell.row > 0 {
                    merge_collapsed_border(
                        &mut hlines[cell.row],
                        cs.border_width[0],
                        cs.border_colors[0],
                    );
                }
                if cell.row + cell.rowspan < row_count {
                    merge_collapsed_border(
                        &mut hlines[cell.row + cell.rowspan],
                        cs.border_width[2],
                        cs.border_colors[2],
                    );
                }
            }
            let total_row_h: f32 = cursor - rows_top;
            for (b, slot) in vlines.iter().enumerate().take(ncols).skip(1) {
                let x = if rtl {
                    content_x + content_w - col_prefix(b)
                } else {
                    content_x + col_prefix(b)
                };
                let (w, color) = *slot;
                if w > 0.0 && color[3] > 0 {
                    fragment.items.push(SceneItem::FillRect {
                        rect: LayoutRect {
                            x: x - w * 0.5,
                            y: rows_top,
                            width: w,
                            height: total_row_h,
                        },
                        color,
                    });
                }
            }
            let mut y = rows_top;
            for (b, slot) in hlines.iter().enumerate().take(row_count).skip(1) {
                y += row_h[b - 1];
                let (w, color) = *slot;
                if w > 0.0 && color[3] > 0 {
                    fragment.items.push(SceneItem::FillRect {
                        rect: LayoutRect {
                            x: content_x,
                            y: y - w * 0.5,
                            width: content_w,
                            height: w,
                        },
                        color,
                    });
                }
            }
        }
        (cursor - content_y).max(0.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_table_children(
        &mut self,
        id: NodeId,
        style: &ComputedStyle,
        content_x: f32,
        content_y: f32,
        content_w: f32,
        pos_cb: LayoutRect,
        fragment: &mut Fragment,
    ) -> f32 {
        let rows = collect_table_rows(self, id);
        let (ncols, _) = place_table_cells(self, &rows);
        let cols = collect_table_columns(self, id, ncols);
        if ncols == 0 {
            // CSS table fixup wraps non-table children in an anonymous table cell; laying them
            // out as normal block flow preserves inline content and whitespace.
            let mut local_floats = Vec::new();
            return self.layout_flow_children(
                id,
                style,
                content_x,
                content_y,
                content_w,
                pos_cb,
                &mut local_floats,
                fragment,
            );
        }
        self.layout_table_rows(
            style, &rows, &cols, content_x, content_y, content_w, pos_cb, fragment,
        )
    }
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Runs **Stylo** cascade → **Parley** text measurement → layout and returns a paint-ready
/// [`RenderScene`].
#[must_use]
pub fn compute_scene(
    doc: &ParsedDocument,
    viewport_width: f32,
    viewport_height: f32,
    text_engine: &mut TextEngine,
) -> RenderScene {
    compute_scene_with_base(doc, viewport_width, viewport_height, text_engine, None)
}

/// Computes a [`RenderScene`] with an optional `base_dir` for safe relative local PNG images.
#[must_use]
pub fn compute_scene_with_base(
    doc: &ParsedDocument,
    viewport_width: f32,
    viewport_height: f32,
    text_engine: &mut TextEngine,
    base_dir: Option<&Path>,
) -> RenderScene {
    let styled = style_document_with_viewport(doc, viewport_width, viewport_height);
    let mut engine = Engine {
        doc,
        styled: &styled,
        text: text_engine,
        viewport: LayoutRect {
            x: 0.0,
            y: 0.0,
            width: viewport_width,
            height: viewport_height,
        },
        base_dir,
        decoded_image_pixels: 0,
    };
    let root = doc.root();
    let root_style = styled.style(root).cloned().unwrap_or_default();
    let mut floats = Vec::new();
    let laid = engine.layout_node(
        root,
        &root_style,
        0.0,
        0.0,
        viewport_width,
        Some(viewport_height),
        engine.viewport,
        &mut floats,
    );
    RenderScene {
        width: viewport_width,
        height: viewport_height,
        stylo_rule_count: styled.stylo_rule_count,
        rects: laid.fragment.rects,
        items: laid.fragment.items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsed_edge_follows_css21_conflict_rules() {
        let red = [255, 0, 0, 255];
        let blue = [0, 0, 255, 255];
        let green = [0, 128, 0, 255];

        // Wider wins over narrower.
        let mut e = CollapsedEdge::NONE;
        e.merge(2.0, red, BorderStyleMode::Double);
        e.merge(4.0, blue, BorderStyleMode::Dashed);
        assert_eq!((e.width, e.color), (4.0, blue));

        // On equal width and equal style rank, the earlier (higher-priority) source wins.
        e.merge(4.0, green, BorderStyleMode::Solid);
        assert_eq!(
            (e.width, e.color, e.style),
            (4.0, green, BorderStyleMode::Solid)
        );
        e.merge(4.0, red, BorderStyleMode::Solid);
        assert_eq!(
            (e.width, e.color, e.style),
            (4.0, green, BorderStyleMode::Solid)
        );
        e.merge(4.0, red, BorderStyleMode::Dashed);
        assert_eq!(
            (e.width, e.color, e.style),
            (4.0, green, BorderStyleMode::Solid)
        );

        // Hidden ALWAYS wins and suppresses subsequent borders.
        e.merge(1.0, red, BorderStyleMode::Hidden);
        assert_eq!((e.width, e.style), (0.0, BorderStyleMode::Hidden));
        e.merge(10.0, blue, BorderStyleMode::Double);
        assert_eq!((e.width, e.style), (0.0, BorderStyleMode::Hidden));
    }
}
