//! M2 rendering pipeline combining **Stylo (`stylo 0.26.0`)**, **Parley (`parley 0.7.0`)**,
//! **Taffy (`taffy 0.17.0`)**, **Vello (`vello_cpu 0.5.0`)**, and **`winit 0.30.13`**.
//!
//! Pure safe Rust — zero `unsafe` blocks.

pub mod chrome;
pub mod image;
pub mod layout;
pub mod preview;
pub mod raster;
pub mod style;
pub mod text;
pub mod ui_tokens;
pub mod window;

pub use chrome::{
    CHROME_HEIGHT, ChromeLayout, ChromeTabItem, TAB_STRIP_HEIGHT, TOOLBAR_HEIGHT, layout_chrome,
    paint_chrome,
};
pub use image::{
    MAX_DOC_IMAGE_PIXELS, MAX_IMAGE_BYTES, decode_base64_bounded, decode_image_src,
    decode_png_bytes,
};
pub use layout::{LayoutRect, RenderScene, SceneItem, compute_scene, compute_scene_with_base};
pub use preview::{
    FetchedPreview, PreviewError, PreviewLimits, extract_stylesheet_urls, fetch_https_preview,
    inline_stylesheets, parse_http_response, validate_https_url,
};
pub use raster::{encode_pixmap_png, render_scene_to_pixmap};
pub use style::{
    BackgroundClipMode, BorderStyleMode, ComputedStyle, DisplayMode, GridTrack, OverflowMode,
    StyledDocument, style_document,
};
pub use text::{PositionedGlyph, ShapedGlyphRun, ShapedText, TextEngine};
pub use ui_tokens::{
    DARK_PALETTE, HIGH_CONTRAST_PALETTE, LIGHT_PALETTE, Rgba, ThemeKind, ThemePalette, motion,
    palette_for, radius, space, wcag_contrast_ratio,
};
pub use vello_cpu::Pixmap;
pub use window::{run_window, run_window_with_base};

/// Parses `html` with `html5ever`, runs Stylo cascade, Parley shaping, Taffy layout, and
/// rasterizes the result with `vello_cpu` into an RGBA8 [`Pixmap`].
#[must_use]
pub fn render_html_to_pixmap(
    html: &str,
    width: u16,
    height: u16,
    text_engine: &mut TextEngine,
) -> Pixmap {
    render_html_to_pixmap_with_base(html, width, height, text_engine, None)
}

/// Same as [`render_html_to_pixmap`] with an optional `base_dir` for safe relative local PNGs.
#[must_use]
pub fn render_html_to_pixmap_with_base(
    html: &str,
    width: u16,
    height: u16,
    text_engine: &mut TextEngine,
    base_dir: Option<&std::path::Path>,
) -> Pixmap {
    let doc = sextant_html::parse_html(html);
    let scene = compute_scene_with_base(
        &doc,
        f32::from(width),
        f32::from(height),
        text_engine,
        base_dir,
    );
    render_scene_to_pixmap(&scene, width, height)
}
