//! Token-driven desktop browser chrome layout (`UI_DESIGN.md` / `docs/UI_TOKENS.md`).
//!
//! Renders tab strip + navigation toolbar + address bar using [`crate::ui_tokens`] with zero
//! hard-coded colours or spacing values. Pure safe Rust — zero `unsafe` blocks.

use crate::layout::{LayoutRect, SceneItem};
use crate::ui_tokens::{ThemePalette, space};

/// Height of the compact desktop tab strip (logical px, 4 px grid).
pub const TAB_STRIP_HEIGHT: f32 = space::S8;
/// Height of the navigation toolbar row (logical px, 4 px grid).
pub const TOOLBAR_HEIGHT: f32 = space::S8 + space::S2;
/// Combined height of the desktop chrome area above the page viewport.
pub const CHROME_HEIGHT: f32 = TAB_STRIP_HEIGHT + TOOLBAR_HEIGHT;

/// Summary state for rendering a desktop tab strip item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChromeTabItem {
    /// Tab title (truncated cleanly in UI rendering later).
    pub title: String,
    /// Whether this tab is currently active.
    pub active: bool,
    /// Whether this tab is unloaded to save memory.
    pub unloaded: bool,
}

/// Geometry computed for the desktop browser chrome regions.
#[derive(Debug, Clone, PartialEq)]
pub struct ChromeLayout {
    /// Outer tab-strip rectangle.
    pub tab_strip: LayoutRect,
    /// Individual tab rectangles aligned with the input tab slice.
    pub tabs: Vec<LayoutRect>,
    /// Per-tab close (`×`) button rectangles (empty when a tab is too narrow).
    pub tab_close_buttons: Vec<LayoutRect>,
    /// `+` button rectangle immediately after the last tab.
    pub new_tab_button: LayoutRect,
    /// Outer toolbar rectangle below the tab strip.
    pub toolbar: LayoutRect,
    /// Back, forward, and reload button rectangles inside the toolbar.
    pub nav_buttons: [LayoutRect; 3],
    /// Address bar rectangle inside the toolbar.
    pub address_bar: LayoutRect,
    /// Remaining page viewport rectangle below the chrome.
    pub viewport: LayoutRect,
}

/// Computes non-overlapping desktop chrome and viewport rectangles for `(width, height)`.
#[must_use]
pub fn layout_chrome(width: f32, height: f32, tab_count: usize) -> ChromeLayout {
    let w = width.max(0.0);
    let h = height.max(0.0);
    let tab_strip = LayoutRect {
        x: 0.0,
        y: 0.0,
        width: w,
        height: TAB_STRIP_HEIGHT.min(h),
    };
    let mut tabs = Vec::with_capacity(tab_count);
    let mut tab_close_buttons = Vec::with_capacity(tab_count);
    let gap = space::S1;
    let new_tab_size = space::S6.min((tab_strip.height - space::S1).max(0.0));
    let reserve_new = new_tab_size + gap;
    let mut next_x = space::S2;
    if tab_count > 0 && w > space::S2 * 2.0 + reserve_new {
        let usable_w =
            (w - space::S2 * 2.0 - reserve_new - gap * (tab_count.saturating_sub(1) as f32))
                .max(0.0);
        let tab_w = (usable_w / tab_count as f32).min(220.0);
        let tab_h = (tab_strip.height - space::S1).max(0.0);
        let close_sz = space::S4.min(tab_h);
        for _ in 0..tab_count {
            let rect = LayoutRect {
                x: next_x,
                y: space::S1,
                width: tab_w,
                height: tab_h,
            };
            let close_rect = if tab_w >= 56.0 && close_sz > 0.0 {
                LayoutRect {
                    x: rect.x + rect.width - close_sz - space::S1,
                    y: rect.y + (rect.height - close_sz) * 0.5,
                    width: close_sz,
                    height: close_sz,
                }
            } else {
                LayoutRect {
                    x: rect.x,
                    y: rect.y,
                    width: 0.0,
                    height: 0.0,
                }
            };
            tabs.push(rect);
            tab_close_buttons.push(close_rect);
            next_x += tab_w + gap;
        }
    }
    let new_tab_button = LayoutRect {
        x: next_x.min(w),
        y: space::S1 + ((tab_strip.height - space::S1 - new_tab_size) * 0.5).max(0.0),
        width: new_tab_size.min((w - next_x).max(0.0)),
        height: new_tab_size,
    };

    let toolbar_y = tab_strip.height;
    let toolbar_h = TOOLBAR_HEIGHT.min((h - toolbar_y).max(0.0));
    let toolbar = LayoutRect {
        x: 0.0,
        y: toolbar_y,
        width: w,
        height: toolbar_h,
    };

    // Reserve space for back / forward / reload buttons (3 × 24 px + gaps) on the left.
    let btn_size = space::S6.min((toolbar.height - space::S2 * 2.0).max(0.0));
    let btn_gap = space::S1;
    let btn_y = toolbar.y + (toolbar.height - btn_size) * 0.5;
    let mut nav_buttons = [LayoutRect {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    }; 3];
    for (i, slot) in nav_buttons.iter_mut().enumerate() {
        let bx = space::S2 + (i as f32) * (btn_size + btn_gap);
        *slot = LayoutRect {
            x: bx,
            y: btn_y,
            width: btn_size.min((w - bx).max(0.0)),
            height: btn_size,
        };
    }
    let controls_w = (space::S6 + btn_gap) * 3.0 + space::S2;
    let addr_x = (space::S2 + controls_w).min(w);
    let addr_w = (w - addr_x - space::S2).max(0.0);
    let addr_h = (toolbar.height - space::S2 * 2.0).max(0.0);
    let address_bar = LayoutRect {
        x: addr_x,
        y: toolbar.y + space::S2,
        width: addr_w,
        height: addr_h,
    };

    let vp_y = toolbar.y + toolbar.height;
    let viewport = LayoutRect {
        x: 0.0,
        y: vp_y,
        width: w,
        height: (h - vp_y).max(0.0),
    };

    ChromeLayout {
        tab_strip,
        tabs,
        tab_close_buttons,
        new_tab_button,
        toolbar,
        nav_buttons,
        address_bar,
        viewport,
    }
}

/// Target region returned by [`hit_test_chrome`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeHitTarget {
    /// Tab strip item at the given zero-based index.
    Tab(usize),
    /// Per-tab close (`×`) button at the given zero-based index.
    CloseTab(usize),
    /// New tab (`+`) button in the tab strip.
    NewTab,
    /// Back navigation button.
    Back,
    /// Forward navigation button.
    Forward,
    /// Reload navigation button.
    Reload,
    /// Address bar text input.
    AddressBar,
}

/// Interactive visual state for chrome controls (`UI_DESIGN.md` states).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChromeInteractionState {
    /// Currently hovered target, if any.
    pub hovered: Option<ChromeHitTarget>,
    /// Currently pressed target, if any.
    pub pressed: Option<ChromeHitTarget>,
    /// Whether the address bar has keyboard focus.
    pub address_focused: bool,
    /// Whether back navigation is enabled.
    pub can_go_back: bool,
    /// Whether forward navigation is enabled.
    pub can_go_forward: bool,
}

impl Default for ChromeInteractionState {
    fn default() -> Self {
        Self {
            hovered: None,
            pressed: None,
            address_focused: false,
            can_go_back: true,
            can_go_forward: true,
        }
    }
}

fn rect_contains(r: &LayoutRect, x: f32, y: f32) -> bool {
    r.width > 0.0
        && r.height > 0.0
        && x >= r.x
        && x < r.x + r.width
        && y >= r.y
        && y < r.y + r.height
}

/// Hit-tests logical pointer coordinates `(x, y)` against computed [`ChromeLayout`] regions.
#[must_use]
pub fn hit_test_chrome(layout: &ChromeLayout, x: f32, y: f32) -> Option<ChromeHitTarget> {
    for (idx, close_btn) in layout.tab_close_buttons.iter().enumerate() {
        if rect_contains(close_btn, x, y) {
            return Some(ChromeHitTarget::CloseTab(idx));
        }
    }
    for (idx, tab) in layout.tabs.iter().enumerate() {
        if rect_contains(tab, x, y) {
            return Some(ChromeHitTarget::Tab(idx));
        }
    }
    if rect_contains(&layout.new_tab_button, x, y) {
        return Some(ChromeHitTarget::NewTab);
    }
    if rect_contains(&layout.nav_buttons[0], x, y) {
        return Some(ChromeHitTarget::Back);
    }
    if rect_contains(&layout.nav_buttons[1], x, y) {
        return Some(ChromeHitTarget::Forward);
    }
    if rect_contains(&layout.nav_buttons[2], x, y) {
        return Some(ChromeHitTarget::Reload);
    }
    if rect_contains(&layout.address_bar, x, y) {
        return Some(ChromeHitTarget::AddressBar);
    }
    None
}

/// Emits flat [`SceneItem`] paint commands for the browser chrome using `palette` tokens only.
#[must_use]
pub fn paint_chrome(
    layout: &ChromeLayout,
    tabs: &[ChromeTabItem],
    palette: &ThemePalette,
) -> Vec<SceneItem> {
    paint_chrome_with_state(layout, tabs, palette, &ChromeInteractionState::default())
}

/// Emits flat [`SceneItem`] paint commands incorporating hover, pressed, focus, and disabled
/// states from `state` using `palette` tokens only.
#[must_use]
pub fn paint_chrome_with_state(
    layout: &ChromeLayout,
    tabs: &[ChromeTabItem],
    palette: &ThemePalette,
    state: &ChromeInteractionState,
) -> Vec<SceneItem> {
    let mut items = Vec::new();
    items.push(SceneItem::FillRect {
        rect: layout.tab_strip,
        color: palette.bg_chrome,
    });
    for (idx, (rect, tab)) in layout.tabs.iter().zip(tabs.iter()).enumerate() {
        let target = ChromeHitTarget::Tab(idx);
        let fill = if tab.active || state.pressed == Some(target) {
            palette.bg_surface
        } else if state.hovered == Some(target) {
            palette.bg_surface_hover
        } else if tab.unloaded {
            palette.bg_chrome
        } else {
            palette.bg_surface_hover
        };
        items.push(SceneItem::FillRect {
            rect: *rect,
            color: fill,
        });
        if tab.active {
            items.push(SceneItem::FillRect {
                rect: LayoutRect {
                    x: rect.x,
                    y: rect.y,
                    width: rect.width,
                    height: 2.0,
                },
                color: palette.accent_primary,
            });
        }
    }
    if layout.new_tab_button.width > 0.0 && layout.new_tab_button.height > 0.0 {
        let nt_fill = if state.pressed == Some(ChromeHitTarget::NewTab)
            || state.hovered == Some(ChromeHitTarget::NewTab)
        {
            palette.bg_surface_hover
        } else {
            palette.bg_chrome
        };
        items.push(SceneItem::FillRect {
            rect: layout.new_tab_button,
            color: nt_fill,
        });
    }
    items.push(SceneItem::FillRect {
        rect: layout.toolbar,
        color: palette.bg_surface,
    });
    let nav_targets = [
        (ChromeHitTarget::Back, state.can_go_back),
        (ChromeHitTarget::Forward, state.can_go_forward),
        (ChromeHitTarget::Reload, true),
    ];
    for (btn, (target, enabled)) in layout.nav_buttons.iter().zip(nav_targets.iter()) {
        if btn.width <= 0.0 || btn.height <= 0.0 {
            continue;
        }
        let fill = if !enabled {
            palette.bg_surface
        } else if state.pressed == Some(*target) || state.hovered == Some(*target) {
            palette.bg_surface_hover
        } else {
            palette.bg_chrome
        };
        items.push(SceneItem::FillRect {
            rect: *btn,
            color: fill,
        });
        items.push(SceneItem::StrokeBorder {
            rect: *btn,
            width: 1.0,
            color: palette.border_subtle,
        });
    }
    items.push(SceneItem::FillRect {
        rect: layout.address_bar,
        color: palette.bg_chrome,
    });
    let addr_border_color = if state.address_focused {
        palette.accent_primary
    } else {
        palette.border_subtle
    };
    let addr_border_w = if state.address_focused { 2.0 } else { 1.0 };
    items.push(SceneItem::StrokeBorder {
        rect: layout.address_bar,
        width: addr_border_w,
        color: addr_border_color,
    });
    items
}

/// Same as [`paint_chrome`] plus Parley-shaped tab titles and address bar text using `palette`.
#[must_use]
pub fn paint_chrome_with_text(
    layout: &ChromeLayout,
    tabs: &[ChromeTabItem],
    address_text: &str,
    palette: &ThemePalette,
    text_engine: &mut crate::TextEngine,
) -> Vec<SceneItem> {
    paint_chrome_with_text_and_state(
        layout,
        tabs,
        address_text,
        palette,
        &ChromeInteractionState::default(),
        text_engine,
    )
}

/// Same as [`paint_chrome_with_text`] incorporating hover, pressed, focus, and disabled states.
#[must_use]
pub fn paint_chrome_with_text_and_state(
    layout: &ChromeLayout,
    tabs: &[ChromeTabItem],
    address_text: &str,
    palette: &ThemePalette,
    state: &ChromeInteractionState,
    text_engine: &mut crate::TextEngine,
) -> Vec<SceneItem> {
    let mut items = paint_chrome_with_state(layout, tabs, palette, state);
    let ui_font_size = 13.0_f32;
    for (idx, (rect, tab)) in layout.tabs.iter().zip(tabs.iter()).enumerate() {
        if tab.title.is_empty() || rect.width <= space::S4 {
            continue;
        }
        let close_w = layout
            .tab_close_buttons
            .get(idx)
            .filter(|c| c.width > 0.0)
            .map_or(0.0, |c| c.width + space::S2);
        let title_clip = LayoutRect {
            x: rect.x,
            y: rect.y,
            width: (rect.width - close_w).max(0.0),
            height: rect.height,
        };
        let fg = if tab.active {
            palette.text_primary
        } else {
            palette.text_secondary
        };
        // Pass `None` so tab titles stay single-line and clip cleanly instead of wrapping.
        let shaped = text_engine.shape_text(&tab.title, ui_font_size, tab.active, fg, None);
        let origin_x = rect.x + space::S2;
        let origin_y = rect.y + ((rect.height - shaped.height) * 0.5).max(0.0);
        items.push(SceneItem::PushClip { rect: title_clip });
        for run in shaped.runs {
            items.push(SceneItem::DrawGlyphRun {
                origin: [origin_x, origin_y],
                run,
            });
        }
        items.push(SceneItem::PopClip);
        if let Some(close_btn) = layout.tab_close_buttons.get(idx)
            && close_btn.width > 0.0
            && close_btn.height > 0.0
        {
            let close_target = ChromeHitTarget::CloseTab(idx);
            if state.hovered == Some(close_target) || state.pressed == Some(close_target) {
                items.push(SceneItem::FillRect {
                    rect: *close_btn,
                    color: palette.bg_surface_hover,
                });
            }
            let x_shaped =
                text_engine.shape_text("×", ui_font_size, false, palette.text_secondary, None);
            let cx = close_btn.x + ((close_btn.width - x_shaped.width) * 0.5).max(0.0);
            let cy = close_btn.y + ((close_btn.height - x_shaped.height) * 0.5).max(0.0);
            items.push(SceneItem::PushClip { rect: *close_btn });
            for run in x_shaped.runs {
                items.push(SceneItem::DrawGlyphRun {
                    origin: [cx, cy],
                    run,
                });
            }
            items.push(SceneItem::PopClip);
        }
    }
    if layout.new_tab_button.width > space::S2 && layout.new_tab_button.height > space::S2 {
        let shaped = text_engine.shape_text("+", ui_font_size, false, palette.text_secondary, None);
        let origin_x =
            layout.new_tab_button.x + ((layout.new_tab_button.width - shaped.width) * 0.5).max(0.0);
        let origin_y = layout.new_tab_button.y
            + ((layout.new_tab_button.height - shaped.height) * 0.5).max(0.0);
        items.push(SceneItem::PushClip {
            rect: layout.new_tab_button,
        });
        for run in shaped.runs {
            items.push(SceneItem::DrawGlyphRun {
                origin: [origin_x, origin_y],
                run,
            });
        }
        items.push(SceneItem::PopClip);
    }
    const NAV_GLYPHS: [&str; 3] = ["←", "→", "↻"];
    let nav_enabled = [state.can_go_back, state.can_go_forward, true];
    for ((btn, glyph), enabled) in layout
        .nav_buttons
        .iter()
        .zip(NAV_GLYPHS.iter())
        .zip(nav_enabled.iter())
    {
        if btn.width <= space::S2 || btn.height <= space::S2 {
            continue;
        }
        let fg = if *enabled {
            palette.text_secondary
        } else {
            palette.text_disabled
        };
        let shaped = text_engine.shape_text(glyph, ui_font_size, false, fg, None);
        let origin_x = btn.x + ((btn.width - shaped.width) * 0.5).max(0.0);
        let origin_y = btn.y + ((btn.height - shaped.height) * 0.5).max(0.0);
        items.push(SceneItem::PushClip { rect: *btn });
        for run in shaped.runs {
            items.push(SceneItem::DrawGlyphRun {
                origin: [origin_x, origin_y],
                run,
            });
        }
        items.push(SceneItem::PopClip);
    }
    if !address_text.is_empty() && layout.address_bar.width > space::S4 {
        // Pass `None` so URLs stay single-line and clip cleanly instead of wrapping.
        let shaped = text_engine.shape_text(
            address_text,
            ui_font_size,
            false,
            palette.text_primary,
            None,
        );
        let origin_x = layout.address_bar.x + space::S2;
        let origin_y =
            layout.address_bar.y + ((layout.address_bar.height - shaped.height) * 0.5).max(0.0);
        items.push(SceneItem::PushClip {
            rect: layout.address_bar,
        });
        for run in shaped.runs {
            items.push(SceneItem::DrawGlyphRun {
                origin: [origin_x, origin_y],
                run,
            });
        }
        items.push(SceneItem::PopClip);
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_tokens::{DARK_PALETTE, ThemeKind, palette_for};

    #[test]
    fn chrome_regions_do_not_overlap_and_fit_viewport() {
        let l = layout_chrome(960.0, 640.0, 3);
        assert_eq!(l.tabs.len(), 3);
        assert_eq!(l.tab_strip.y, 0.0);
        assert_eq!(l.toolbar.y, l.tab_strip.y + l.tab_strip.height);
        assert_eq!(l.viewport.y, l.toolbar.y + l.toolbar.height);
        assert_eq!(l.viewport.height, 640.0 - CHROME_HEIGHT);
        assert!(l.tabs[1].x >= l.tabs[0].x + l.tabs[0].width);
        assert!(l.tabs[2].x >= l.tabs[1].x + l.tabs[1].width);
        assert!(l.nav_buttons[1].x >= l.nav_buttons[0].x + l.nav_buttons[0].width);
        assert!(l.nav_buttons[2].x >= l.nav_buttons[1].x + l.nav_buttons[1].width);
        assert!(l.address_bar.x >= l.nav_buttons[2].x + l.nav_buttons[2].width);
        assert!(l.address_bar.width > 0.0);
    }

    #[test]
    fn chrome_paint_uses_theme_tokens_for_all_themes() {
        let layout = layout_chrome(800.0, 600.0, 2);
        let tabs = [
            ChromeTabItem {
                title: "Active".to_owned(),
                active: true,
                unloaded: false,
            },
            ChromeTabItem {
                title: "Idle".to_owned(),
                active: false,
                unloaded: true,
            },
        ];
        for kind in [ThemeKind::Light, ThemeKind::Dark, ThemeKind::HighContrast] {
            let p = palette_for(kind);
            let items = paint_chrome(&layout, &tabs, &p);
            assert!(items.iter().any(
                |it| matches!(it, SceneItem::FillRect { color, .. } if *color == p.accent_primary)
            ));
            assert!(items.iter().any(
                |it| matches!(it, SceneItem::FillRect { color, .. } if *color == p.bg_chrome)
            ));
        }
    }

    #[test]
    fn browser_frame_renders_chrome_above_clipped_page() {
        let mut text = crate::TextEngine::new();
        let html = r#"<style>body{margin:0;background:#ff0000;width:300px;height:200px;}</style>"#;
        let pm = crate::render_browser_frame_to_pixmap(
            "Test",
            html,
            300,
            200,
            &mut text,
            None,
            ThemeKind::Dark,
        );
        let data = pm.data_as_u8_slice();
        let px = |x: usize, y: usize| -> [u8; 4] {
            let i = (y * 300 + x) * 4;
            [data[i], data[i + 1], data[i + 2], data[i + 3]]
        };
        assert_eq!(px(2, 2), DARK_PALETTE.bg_chrome);
        assert_eq!(px(20, 4), DARK_PALETTE.accent_primary);
        assert_eq!(px(150, 120), [255, 0, 0, 255]);
    }

    #[test]
    fn chrome_with_text_emits_glyph_runs_for_tab_and_address() {
        let mut text = crate::TextEngine::new();
        let layout = layout_chrome(800.0, 600.0, 1);
        let tabs = [ChromeTabItem {
            title: "Sextant Home".to_owned(),
            active: true,
            unloaded: false,
        }];
        let items = paint_chrome_with_text(
            &layout,
            &tabs,
            "https://example.org/",
            &palette_for(ThemeKind::Light),
            &mut text,
        );
        let glyph_runs = items
            .iter()
            .filter(|it| matches!(it, SceneItem::DrawGlyphRun { .. }))
            .count();
        assert!(glyph_runs >= 2, "expected glyph runs for tab title and URL");
    }

    #[test]
    fn chrome_long_tab_title_stays_single_line() {
        let mut text = crate::TextEngine::new();
        let layout = layout_chrome(800.0, 600.0, 1);
        let tabs = [ChromeTabItem {
            title: "Sextant — examples/pages/very-long-article-title-that-must-not-wrap.html"
                .to_owned(),
            active: true,
            unloaded: false,
        }];
        let items = paint_chrome_with_text(
            &layout,
            &tabs,
            "https://example.org/a/very/long/path/that/must/not/wrap/either",
            &palette_for(ThemeKind::Light),
            &mut text,
        );
        let origins: Vec<f32> = items
            .iter()
            .filter_map(|it| match it {
                SceneItem::DrawGlyphRun { origin, .. } => Some(origin[1]),
                _ => None,
            })
            .collect();
        assert!(origins.len() >= 2);
        let tab_rect = layout.tabs[0];
        assert!(
            origins[0] > tab_rect.y + 4.0 && origins[0] < tab_rect.y + tab_rect.height - 8.0,
            "expected single-line tab title vertically centered, got origin_y={}",
            origins[0]
        );
    }

    #[test]
    fn chrome_handles_narrow_viewport_and_100_tabs_without_panicking() {
        let narrow = layout_chrome(80.0, 40.0, 1);
        assert!(narrow.viewport.height >= 0.0);
        assert!(narrow.address_bar.width >= 0.0);
        assert!(narrow.tab_strip.height <= 40.0);

        let zero = layout_chrome(0.0, 0.0, 5);
        assert_eq!(zero.viewport.width, 0.0);
        assert_eq!(zero.viewport.height, 0.0);

        let many = layout_chrome(1280.0, 720.0, 100);
        assert_eq!(many.tabs.len(), 100);
        for pair in many.tabs.windows(2) {
            assert!(pair[1].x >= pair[0].x + pair[0].width);
        }
        let tabs: Vec<ChromeTabItem> = (0..100)
            .map(|i| ChromeTabItem {
                title: format!("Tab {i}"),
                active: i == 0,
                unloaded: i > 10,
            })
            .collect();
        let items = paint_chrome(&many, &tabs, &palette_for(ThemeKind::Dark));
        assert!(!items.is_empty());
    }

    #[test]
    fn hit_test_and_interaction_states_map_all_chrome_controls() {
        let l = layout_chrome(960.0, 640.0, 2);
        let center = |r: &LayoutRect| (r.x + r.width * 0.5, r.y + r.height * 0.5);

        let (tx0, ty0) = center(&l.tabs[0]);
        assert_eq!(hit_test_chrome(&l, tx0, ty0), Some(ChromeHitTarget::Tab(0)));
        let (tx1, ty1) = center(&l.tabs[1]);
        assert_eq!(hit_test_chrome(&l, tx1, ty1), Some(ChromeHitTarget::Tab(1)));
        let (cx0, cy0) = center(&l.tab_close_buttons[0]);
        assert_eq!(
            hit_test_chrome(&l, cx0, cy0),
            Some(ChromeHitTarget::CloseTab(0))
        );
        let (ntx, nty) = center(&l.new_tab_button);
        assert_eq!(hit_test_chrome(&l, ntx, nty), Some(ChromeHitTarget::NewTab));
        assert!(l.new_tab_button.x >= l.tabs[1].x + l.tabs[1].width);
        let (bx, by) = center(&l.nav_buttons[0]);
        assert_eq!(hit_test_chrome(&l, bx, by), Some(ChromeHitTarget::Back));
        let (fx, fy) = center(&l.nav_buttons[1]);
        assert_eq!(hit_test_chrome(&l, fx, fy), Some(ChromeHitTarget::Forward));
        let (rx, ry) = center(&l.nav_buttons[2]);
        assert_eq!(hit_test_chrome(&l, rx, ry), Some(ChromeHitTarget::Reload));
        let (ax, ay) = center(&l.address_bar);
        assert_eq!(
            hit_test_chrome(&l, ax, ay),
            Some(ChromeHitTarget::AddressBar)
        );
        assert_eq!(hit_test_chrome(&l, 100.0, l.viewport.y + 20.0), None);

        let p = palette_for(ThemeKind::Light);
        let tabs = [ChromeTabItem {
            title: "One".to_owned(),
            active: true,
            unloaded: false,
        }];
        let state = ChromeInteractionState {
            hovered: Some(ChromeHitTarget::Reload),
            pressed: None,
            address_focused: true,
            can_go_back: false,
            can_go_forward: true,
        };
        let items = paint_chrome_with_state(&l, &tabs, &p, &state);
        assert!(items.iter().any(|it| matches!(
            it,
            SceneItem::StrokeBorder { rect, width, color }
                if *rect == l.address_bar && (*width - 2.0).abs() < f32::EPSILON && *color == p.accent_primary
        )));
    }
}
