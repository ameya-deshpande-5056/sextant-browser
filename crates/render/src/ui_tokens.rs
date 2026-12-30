//! Design tokens derived from `UI_DESIGN.md` and `docs/UI_TOKENS.md`.
//!
//! Pure safe Rust — zero `unsafe` blocks, zero hard-coded values in components.

/// RGBA8 colour token (`[r, g, b, a]`).
pub type Rgba = [u8; 4];

/// 4 px spacing grid tokens (in logical CSS px).
pub mod space {
    /// `0 px`
    pub const S0: f32 = 0.0;
    /// `4 px`
    pub const S1: f32 = 4.0;
    /// `8 px`
    pub const S2: f32 = 8.0;
    /// `12 px`
    pub const S3: f32 = 12.0;
    /// `16 px`
    pub const S4: f32 = 16.0;
    /// `24 px`
    pub const S6: f32 = 24.0;
    /// `32 px`
    pub const S8: f32 = 32.0;
}

/// Corner radius tokens (in logical px).
pub mod radius {
    /// Page viewport.
    pub const NONE: f32 = 0.0;
    /// Buttons, inputs, focus rings.
    pub const SM: f32 = 4.0;
    /// Popovers, menus, dialogs.
    pub const MD: f32 = 6.0;
}

/// Motion duration tokens (in milliseconds).
pub mod motion {
    /// Hover, press, focus ring (`100 ms`).
    pub const FAST_MS: u32 = 100;
    /// Menu / tab open & close (`160 ms`).
    pub const NORMAL_MS: u32 = 160;
    /// Reduced-motion override (`0 ms`).
    pub const REDUCED_MS: u32 = 0;
}

/// Complete colour palette for a browser chrome theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    /// Outer window chrome background (tab strip, toolbar).
    pub bg_chrome: Rgba,
    /// Primary interactive surface (address bar, panels, dialogs).
    pub bg_surface: Rgba,
    /// Hovered control surface.
    pub bg_surface_hover: Rgba,
    /// Pressed / active control surface.
    pub bg_surface_active: Rgba,
    /// Subtle divider / border.
    pub border_subtle: Rgba,
    /// High-visibility border.
    pub border_strong: Rgba,
    /// Primary readable text.
    pub text_primary: Rgba,
    /// Secondary readable text.
    pub text_secondary: Rgba,
    /// Disabled text / icon tone.
    pub text_disabled: Rgba,
    /// Single restrained accent colour.
    pub accent_primary: Rgba,
    /// Foreground text drawn on top of `accent_primary`.
    pub accent_on_primary: Rgba,
    /// Keyboard focus indicator colour.
    pub focus_ring: Rgba,
    /// Error / danger indicator.
    pub status_danger: Rgba,
    /// Success / secure indicator.
    pub status_success: Rgba,
    /// Warning indicator.
    pub status_warning: Rgba,
}

/// Supported UI themes (`UI_DESIGN.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeKind {
    /// Light appearance.
    Light,
    /// Dark appearance.
    Dark,
    /// High-contrast accessibility appearance.
    HighContrast,
}

/// Returns the [`ThemePalette`] for `kind`.
#[must_use]
pub const fn palette_for(kind: ThemeKind) -> ThemePalette {
    match kind {
        ThemeKind::Light => LIGHT_PALETTE,
        ThemeKind::Dark => DARK_PALETTE,
        ThemeKind::HighContrast => HIGH_CONTRAST_PALETTE,
    }
}

/// Light theme palette.
pub const LIGHT_PALETTE: ThemePalette = ThemePalette {
    bg_chrome: [0xf1, 0xf5, 0xf9, 0xff],
    bg_surface: [0xff, 0xff, 0xff, 0xff],
    bg_surface_hover: [0xe2, 0xe8, 0xf0, 0xff],
    bg_surface_active: [0xcb, 0xd5, 0xe1, 0xff],
    border_subtle: [0xcb, 0xd5, 0xe1, 0xff],
    border_strong: [0x64, 0x74, 0x8b, 0xff],
    text_primary: [0x0f, 0x17, 0x2a, 0xff],
    text_secondary: [0x47, 0x55, 0x69, 0xff],
    text_disabled: [0x64, 0x74, 0x8b, 0xff],
    accent_primary: [0x1d, 0x4e, 0xd8, 0xff],
    accent_on_primary: [0xff, 0xff, 0xff, 0xff],
    focus_ring: [0x1d, 0x4e, 0xd8, 0xff],
    status_danger: [0xb9, 0x1c, 0x1c, 0xff],
    status_success: [0x04, 0x78, 0x57, 0xff],
    status_warning: [0xb4, 0x53, 0x09, 0xff],
};

/// Dark theme palette.
pub const DARK_PALETTE: ThemePalette = ThemePalette {
    bg_chrome: [0x0f, 0x17, 0x2a, 0xff],
    bg_surface: [0x1e, 0x29, 0x3b, 0xff],
    bg_surface_hover: [0x33, 0x41, 0x55, 0xff],
    bg_surface_active: [0x47, 0x55, 0x69, 0xff],
    border_subtle: [0x33, 0x41, 0x55, 0xff],
    border_strong: [0x94, 0xa3, 0xb8, 0xff],
    text_primary: [0xf8, 0xfa, 0xfc, 0xff],
    text_secondary: [0xcb, 0xd5, 0xe1, 0xff],
    text_disabled: [0x94, 0xa3, 0xb8, 0xff],
    accent_primary: [0x60, 0xa5, 0xfa, 0xff],
    accent_on_primary: [0x0f, 0x17, 0x2a, 0xff],
    focus_ring: [0x93, 0xc5, 0xfd, 0xff],
    status_danger: [0xf8, 0x71, 0x71, 0xff],
    status_success: [0x34, 0xd3, 0x99, 0xff],
    status_warning: [0xfb, 0xbf, 0x24, 0xff],
};

/// High-contrast accessibility palette.
pub const HIGH_CONTRAST_PALETTE: ThemePalette = ThemePalette {
    bg_chrome: [0x00, 0x00, 0x00, 0xff],
    bg_surface: [0x00, 0x00, 0x00, 0xff],
    bg_surface_hover: [0x1f, 0x29, 0x37, 0xff],
    bg_surface_active: [0x37, 0x41, 0x51, 0xff],
    border_subtle: [0xff, 0xff, 0xff, 0xff],
    border_strong: [0xff, 0xff, 0xff, 0xff],
    text_primary: [0xff, 0xff, 0xff, 0xff],
    text_secondary: [0xf3, 0xf4, 0xf6, 0xff],
    text_disabled: [0x9c, 0xa3, 0xaf, 0xff],
    accent_primary: [0xff, 0xff, 0x00, 0xff],
    accent_on_primary: [0x00, 0x00, 0x00, 0xff],
    focus_ring: [0xff, 0xff, 0x00, 0xff],
    status_danger: [0xff, 0x55, 0x55, 0xff],
    status_success: [0x4a, 0xde, 0x80, 0xff],
    status_warning: [0xff, 0xff, 0x00, 0xff],
};

fn relative_luminance(c: Rgba) -> f64 {
    fn channel(v: u8) -> f64 {
        let s = f64::from(v) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(c[0]) + 0.7152 * channel(c[1]) + 0.0722 * channel(c[2])
}

/// Computes the WCAG 2.1 contrast ratio between two opaque sRGB colours (`1.0..=21.0`).
#[must_use]
pub fn wcag_contrast_ratio(fg: Rgba, bg: Rgba) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_themes_meet_wcag_aa_contrast() {
        for kind in [ThemeKind::Light, ThemeKind::Dark, ThemeKind::HighContrast] {
            let p = palette_for(kind);
            let min = if kind == ThemeKind::HighContrast {
                7.0
            } else {
                4.5
            };
            assert!(
                wcag_contrast_ratio(p.text_primary, p.bg_chrome) >= min,
                "{kind:?} text_primary on bg_chrome"
            );
            assert!(
                wcag_contrast_ratio(p.text_primary, p.bg_surface) >= min,
                "{kind:?} text_primary on bg_surface"
            );
            assert!(
                wcag_contrast_ratio(p.text_secondary, p.bg_surface) >= min,
                "{kind:?} text_secondary on bg_surface"
            );
            assert!(
                wcag_contrast_ratio(p.accent_on_primary, p.accent_primary) >= min,
                "{kind:?} accent_on_primary on accent_primary"
            );
        }
    }
}
