//! Rasterizer built on **Vello (`vello_cpu 0.5.0`)**.
//!
//! Converts a [`RenderScene`] into a deterministic premultiplied RGBA8 [`Pixmap`] and supports
//! PNG encoding for screenshot reference tests.
//!
//! Pure safe Rust — zero `unsafe` blocks.

use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{Affine, Rect, Shape};
use vello_cpu::peniko::{Extend, ImageBrush, ImageQuality, ImageSampler};
use vello_cpu::{Glyph, ImageSource, Pixmap, RenderContext, Resources};

use crate::layout::{RenderScene, SceneItem};

/// Rasterizes `scene` onto a solid white RGBA8 [`Pixmap`] using `vello_cpu`.
#[must_use]
pub fn render_scene_to_pixmap(scene: &RenderScene, width: u16, height: u16) -> Pixmap {
    let mut ctx = RenderContext::new(width, height);
    let mut resources = Resources::new();

    // Paint clean white document backdrop.
    ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(255, 255, 255, 255));
    ctx.fill_rect(&Rect::new(0.0, 0.0, f64::from(width), f64::from(height)));

    for item in &scene.items {
        match item {
            SceneItem::FillRect { rect, color } => {
                ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(
                    color[0], color[1], color[2], color[3],
                ));
                ctx.fill_rect(&Rect::new(
                    f64::from(rect.x),
                    f64::from(rect.y),
                    f64::from(rect.x + rect.width),
                    f64::from(rect.y + rect.height),
                ));
            }
            SceneItem::StrokeBorder {
                rect,
                width: stroke_w,
                color,
            } => {
                let w = *stroke_w;
                if w > 0.0 && color[3] > 0 {
                    ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(
                        color[0], color[1], color[2], color[3],
                    ));
                    let sides = [
                        (rect.x, rect.y, rect.width, w),
                        (rect.x + rect.width - w, rect.y, w, rect.height),
                        (rect.x, rect.y + rect.height - w, rect.width, w),
                        (rect.x, rect.y, w, rect.height),
                    ];
                    for (x, y, sw, sh) in sides {
                        if sw > 0.0 && sh > 0.0 {
                            ctx.fill_rect(&Rect::new(
                                f64::from(x),
                                f64::from(y),
                                f64::from(x + sw),
                                f64::from(y + sh),
                            ));
                        }
                    }
                }
            }
            SceneItem::BorderSides {
                rect,
                widths,
                colors,
            } => {
                let sides = [
                    ([rect.x, rect.y, rect.width, widths[0]], colors[0]),
                    (
                        [
                            rect.x + rect.width - widths[1],
                            rect.y,
                            widths[1],
                            rect.height,
                        ],
                        colors[1],
                    ),
                    (
                        [
                            rect.x,
                            rect.y + rect.height - widths[2],
                            rect.width,
                            widths[2],
                        ],
                        colors[2],
                    ),
                    ([rect.x, rect.y, widths[3], rect.height], colors[3]),
                ];
                for ([x, y, w, h], color) in sides {
                    if w > 0.0 && h > 0.0 && color[3] > 0 {
                        ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(
                            color[0], color[1], color[2], color[3],
                        ));
                        ctx.fill_rect(&Rect::new(
                            f64::from(x),
                            f64::from(y),
                            f64::from(x + w),
                            f64::from(y + h),
                        ));
                    }
                }
            }
            SceneItem::PushClip { rect } => {
                let path = Rect::new(
                    f64::from(rect.x),
                    f64::from(rect.y),
                    f64::from(rect.x + rect.width),
                    f64::from(rect.y + rect.height),
                )
                .to_path(0.1);
                ctx.push_clip_layer(&path);
            }
            SceneItem::PopClip => {
                ctx.pop_layer();
            }
            SceneItem::DrawImage { rect, pixmap } => {
                let iw = f64::from(pixmap.width());
                let ih = f64::from(pixmap.height());
                if iw > 0.0 && ih > 0.0 && rect.width > 0.0 && rect.height > 0.0 {
                    let brush = ImageBrush {
                        image: ImageSource::Pixmap(pixmap.clone()),
                        sampler: ImageSampler {
                            x_extend: Extend::Pad,
                            y_extend: Extend::Pad,
                            quality: ImageQuality::Low,
                            alpha: 1.0,
                        },
                    };
                    let sx = f64::from(rect.width) / iw;
                    let sy = f64::from(rect.height) / ih;
                    let transform = Affine::translate((f64::from(rect.x), f64::from(rect.y)))
                        * Affine::scale_non_uniform(sx, sy);
                    ctx.set_transform(transform);
                    ctx.set_paint(brush);
                    ctx.fill_rect(&Rect::new(0.0, 0.0, iw, ih));
                    ctx.reset_transform();
                }
            }
            SceneItem::DrawGlyphRun { origin, run } => {
                ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(
                    run.color[0],
                    run.color[1],
                    run.color[2],
                    run.color[3],
                ));
                let transform = Affine::translate((
                    f64::from(origin[0] + run.offset[0]),
                    f64::from(origin[1] + run.offset[1]),
                ));
                let glyphs: Vec<Glyph> = run
                    .glyphs
                    .iter()
                    .map(|g| Glyph {
                        id: g.id,
                        x: g.x,
                        y: g.y,
                    })
                    .collect();
                ctx.set_transform(transform);
                let _ = ctx
                    .glyph_run(&mut resources, &run.font)
                    .font_size(run.font_size)
                    .hint(true)
                    .fill_glyphs(glyphs.into_iter());
                ctx.reset_transform();
            }
        }
    }

    ctx.flush();
    let mut pixmap = Pixmap::new(width, height);
    ctx.render(&mut pixmap, &mut resources);
    pixmap
}

/// Encodes a [`Pixmap`] into PNG bytes.
pub fn encode_pixmap_png(pixmap: Pixmap) -> Result<Vec<u8>, String> {
    pixmap.into_png().map_err(|e| e.to_string())
}
