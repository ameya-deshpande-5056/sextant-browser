//! Text shaping and wrapping powered by **Parley (`parley 0.7.0`)**.
//!
//! Pure safe Rust — zero `unsafe` blocks.

use parley::{
    FontContext, FontData, FontWeight, LayoutContext, PositionedLayoutItem, StyleProperty,
};

/// Single positioned glyph ready for `vello_cpu` rasterization.
#[derive(Debug, Clone, Copy)]
pub struct PositionedGlyph {
    /// Glyph index inside `font`.
    pub id: u32,
    /// Horizontal position in CSS px (relative to run origin).
    pub x: f32,
    /// Vertical position in CSS px (relative to run origin).
    pub y: f32,
}

/// Shaped glyph run sharing a single font face, size, and color.
#[derive(Debug, Clone)]
pub struct ShapedGlyphRun {
    /// Parley font data (zero-copy `Blob`).
    pub font: FontData,
    /// Font size in CSS px.
    pub font_size: f32,
    /// Run baseline offset relative to text box origin.
    pub offset: [f32; 2],
    /// Positioned glyphs in this run.
    pub glyphs: Vec<PositionedGlyph>,
    /// RGBA color bytes.
    pub color: [u8; 4],
}

/// Result of shaping a text paragraph at a given maximum width.
#[derive(Debug, Clone)]
pub struct ShapedText {
    /// Measured bounding width in CSS px.
    pub width: f32,
    /// Measured bounding height in CSS px.
    pub height: f32,
    /// Shaped glyph runs in paint order.
    pub runs: Vec<ShapedGlyphRun>,
}

/// Reusable Parley shaping context holding system font discovery state.
pub struct TextEngine {
    font_cx: FontContext,
    layout_cx: LayoutContext<[u8; 4]>,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    /// Creates a new [`TextEngine`] backed by system fonts via `fontique`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            font_cx: FontContext::new(),
            layout_cx: LayoutContext::new(),
        }
    }

    /// Shapes and wraps `text` with Parley, returning exact bounds and positioned glyph runs.
    pub fn shape_text(
        &mut self,
        text: &str,
        font_size: f32,
        bold: bool,
        color: [u8; 4],
        max_width: Option<f32>,
    ) -> ShapedText {
        let mut builder = self
            .layout_cx
            .ranged_builder(&mut self.font_cx, text, 1.0, true);
        builder.push_default(StyleProperty::FontSize(font_size));
        builder.push_default(StyleProperty::LineHeight(
            parley::LineHeight::FontSizeRelative(1.35),
        ));
        builder.push_default(StyleProperty::Brush(color));
        if bold {
            builder.push_default(StyleProperty::FontWeight(FontWeight::BOLD));
        }
        let mut layout = builder.build(text);
        layout.break_all_lines(max_width);

        let mut runs = Vec::new();
        for line in layout.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(glyph_run) = item {
                    let run = glyph_run.run();
                    let font = run.font().clone();
                    let size = run.font_size();
                    let mut run_x = glyph_run.offset();
                    let run_y = glyph_run.baseline();
                    let glyphs: Vec<PositionedGlyph> = glyph_run
                        .glyphs()
                        .map(|g| {
                            let gx = run_x + g.x;
                            let gy = run_y - g.y;
                            run_x += g.advance;
                            PositionedGlyph {
                                id: g.id,
                                x: gx,
                                y: gy,
                            }
                        })
                        .collect();
                    if !glyphs.is_empty() {
                        runs.push(ShapedGlyphRun {
                            font,
                            font_size: size,
                            offset: [0.0, 0.0],
                            glyphs,
                            color,
                        });
                    }
                }
            }
        }

        ShapedText {
            width: layout.width(),
            height: layout.height(),
            runs,
        }
    }
}
