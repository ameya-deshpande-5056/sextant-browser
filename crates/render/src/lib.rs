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
    CHROME_HEIGHT, ChromeHitTarget, ChromeInteractionState, ChromeLayout, ChromeTabItem,
    TAB_STRIP_HEIGHT, TOOLBAR_HEIGHT, hit_test_chrome, layout_chrome, paint_chrome,
    paint_chrome_with_state, paint_chrome_with_text, paint_chrome_with_text_and_state,
};
pub use image::{
    MAX_DOC_IMAGE_PIXELS, MAX_IMAGE_BYTES, decode_base64_bounded, decode_image_src,
    decode_png_bytes, decode_svg_bytes,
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
pub use window::{
    WindowTab, run_window, run_window_with_base, run_window_with_options, run_window_with_source,
    run_window_with_tabs,
};

/// Renders browser chrome (`chrome.rs` + `ui_tokens.rs`) above the page viewport into one
/// premultiplied RGBA8 [`Pixmap`].
#[must_use]
pub fn render_browser_frame_to_pixmap(
    tab_title: &str,
    html: &str,
    width: u16,
    height: u16,
    text_engine: &mut TextEngine,
    base_dir: Option<&std::path::Path>,
    theme: ThemeKind,
) -> Pixmap {
    render_browser_frame_with_state_to_pixmap(
        tab_title,
        html,
        width,
        height,
        text_engine,
        base_dir,
        theme,
        &ChromeInteractionState::default(),
    )
}

/// Same as [`render_browser_frame_to_pixmap`] with explicit [`ChromeInteractionState`].
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn render_browser_frame_with_state_to_pixmap(
    tab_title: &str,
    html: &str,
    width: u16,
    height: u16,
    text_engine: &mut TextEngine,
    base_dir: Option<&std::path::Path>,
    theme: ThemeKind,
    state: &ChromeInteractionState,
) -> Pixmap {
    let tabs = [ChromeTabItem {
        title: tab_title.to_owned(),
        active: true,
        unloaded: false,
    }];
    render_browser_frame_multi_tab_to_pixmap(
        &tabs,
        tab_title,
        html,
        width,
        height,
        text_engine,
        base_dir,
        theme,
        state,
    )
}

/// Renders multi-tab browser chrome above the active tab's clipped page viewport.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn render_browser_frame_multi_tab_to_pixmap(
    tabs: &[ChromeTabItem],
    address_text: &str,
    html: &str,
    width: u16,
    height: u16,
    text_engine: &mut TextEngine,
    base_dir: Option<&std::path::Path>,
    theme: ThemeKind,
    state: &ChromeInteractionState,
) -> Pixmap {
    let palette = palette_for(theme);
    let chrome = layout_chrome(f32::from(width), f32::from(height), tabs.len());
    let mut items =
        paint_chrome_with_text_and_state(&chrome, tabs, address_text, &palette, state, text_engine);
    let vp_y = chrome.viewport.y;
    let vp_h = chrome.viewport.height.max(1.0);
    let doc = sextant_html::parse_html(html);
    let page_scene = compute_scene_with_base(&doc, f32::from(width), vp_h, text_engine, base_dir);
    items.push(SceneItem::PushClip {
        rect: chrome.viewport,
    });
    for item in page_scene.items {
        let shifted = match item {
            SceneItem::FillRect { mut rect, color } => {
                rect.y += vp_y;
                SceneItem::FillRect { rect, color }
            }
            SceneItem::StrokeBorder {
                mut rect,
                width: bw,
                color,
            } => {
                rect.y += vp_y;
                SceneItem::StrokeBorder {
                    rect,
                    width: bw,
                    color,
                }
            }
            SceneItem::BorderSides {
                mut rect,
                widths,
                colors,
            } => {
                rect.y += vp_y;
                SceneItem::BorderSides {
                    rect,
                    widths,
                    colors,
                }
            }
            SceneItem::DrawGlyphRun { mut origin, run } => {
                origin[1] += vp_y;
                SceneItem::DrawGlyphRun { origin, run }
            }
            SceneItem::PushClip { mut rect } => {
                rect.y += vp_y;
                SceneItem::PushClip { rect }
            }
            SceneItem::PopClip => SceneItem::PopClip,
            SceneItem::DrawImage { mut rect, pixmap } => {
                rect.y += vp_y;
                SceneItem::DrawImage { rect, pixmap }
            }
        };
        items.push(shifted);
    }
    items.push(SceneItem::PopClip);
    let combined = RenderScene::from_items(
        f32::from(width),
        f32::from(height),
        page_scene.stylo_rule_count,
        items,
    );
    render_scene_to_pixmap(&combined, width, height)
}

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
