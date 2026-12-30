//! CSS parsing and cascade built on **Stylo (`stylo 0.26.0`)**.
//!
//! Uses `stylo::stylesheets::Stylesheet::from_str` to parse UA and author `<style>` sheets into
//! Stylo's real `CssRule` / `StyleRule` / `PropertyDeclarationBlock` AST, then resolves matching
//! rules by specificity, importance, origin, and source order onto [`sextant_html::ParsedDocument`]
//! nodes with CSS inheritance for `color` and `font-size`.
//!
//! Pure safe Rust — zero `unsafe` blocks.

use std::collections::HashMap;

use cssparser::ToCss;
use sextant_dom_arena::NodeId;
use sextant_html::{NodeData, ParsedDocument};
use style::context::QuirksMode;
use style::media_queries::MediaList;
use style::servo_arc::Arc as ServoArc;
use style::shared_lock::{SharedRwLock, SharedRwLockReadGuard};
use style::stylesheets::{AllowImportRules, CssRule, Origin, Stylesheet, UrlExtraData};
use taffy::prelude::{
    Dimension, Display, FlexDirection, LengthPercentage, LengthPercentageAuto, Rect, Size,
};

/// Computed display mode for a styled DOM node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    /// Element does not generate a box (`display: none`).
    None,
    /// Block formatting context box.
    Block,
    /// Flex container box.
    Flex,
    /// Inline box (treated as inline-flow leaf/container in M2).
    Inline,
}

/// Computed style properties consumed by Taffy layout and Vello painting.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedStyle {
    /// Resolved `display` mode.
    pub display: DisplayMode,
    /// Resolved `flex-direction`.
    pub flex_direction: FlexDirection,
    /// Optional explicit width (`px`).
    pub width: Option<f32>,
    /// Optional explicit height (`px`).
    pub height: Option<f32>,
    /// Margin (`top, right, bottom, left`) in px.
    pub margin: [f32; 4],
    /// Padding (`top, right, bottom, left`) in px.
    pub padding: [f32; 4],
    /// Flex gap (`width, height`) in px.
    pub gap: [f32; 2],
    /// Border width (`top, right, bottom, left`) in px.
    pub border_width: [f32; 4],
    /// Border color (RGBA).
    pub border_color: [u8; 4],
    /// Optional background color (RGBA).
    pub background: Option<[u8; 4]>,
    /// Foreground text color (inherited, RGBA).
    pub color: [u8; 4],
    /// Font size in CSS px (inherited).
    pub font_size: f32,
    /// Whether text should be rendered bold (`font-weight: bold` or `>= 600`).
    pub font_bold: bool,
}

impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            display: DisplayMode::Block,
            flex_direction: FlexDirection::Row,
            width: None,
            height: None,
            margin: [0.0; 4],
            padding: [0.0; 4],
            gap: [0.0; 2],
            border_width: [0.0; 4],
            border_color: [0, 0, 0, 255],
            background: None,
            color: [17, 24, 39, 255],
            font_size: 16.0,
            font_bold: false,
        }
    }
}

impl ComputedStyle {
    /// Converts box geometry properties into a [`taffy::Style`].
    #[must_use]
    pub fn to_taffy_style(&self) -> taffy::Style {
        let mut s = taffy::Style {
            display: match self.display {
                DisplayMode::None => Display::None,
                DisplayMode::Flex => Display::Flex,
                DisplayMode::Block | DisplayMode::Inline => Display::Block,
            },
            flex_direction: self.flex_direction,
            margin: Rect {
                top: LengthPercentageAuto::length(self.margin[0]),
                right: LengthPercentageAuto::length(self.margin[1]),
                bottom: LengthPercentageAuto::length(self.margin[2]),
                left: LengthPercentageAuto::length(self.margin[3]),
            },
            padding: Rect {
                top: LengthPercentage::length(self.padding[0]),
                right: LengthPercentage::length(self.padding[1]),
                bottom: LengthPercentage::length(self.padding[2]),
                left: LengthPercentage::length(self.padding[3]),
            },
            border: Rect {
                top: LengthPercentage::length(self.border_width[0]),
                right: LengthPercentage::length(self.border_width[1]),
                bottom: LengthPercentage::length(self.border_width[2]),
                left: LengthPercentage::length(self.border_width[3]),
            },
            gap: Size {
                width: LengthPercentage::length(self.gap[0]),
                height: LengthPercentage::length(self.gap[1]),
            },
            ..taffy::Style::default()
        };
        if let Some(w) = self.width {
            s.size.width = Dimension::length(w);
        }
        if let Some(h) = self.height {
            s.size.height = Dimension::length(h);
        }
        s
    }
}

/// Minimal user-agent stylesheet parsed by Stylo.
const UA_CSS: &str = r#"
head, title, style, script, meta, link, template { display: none; }
html, body, div, section, article, header, footer, main, nav, aside, p, h1, h2, h3, h4, ul, ol, li { display: block; }
body { margin: 8px; color: #111827; font-size: 16px; }
h1 { font-size: 32px; font-weight: bold; margin: 12px 0px; }
h2 { font-size: 24px; font-weight: bold; margin: 10px 0px; }
h3 { font-size: 18px; font-weight: bold; margin: 8px 0px; }
p { margin: 8px 0px; }
span, a, strong, em, code { display: inline; }
strong { font-weight: bold; }
a { color: #1d4ed8; }
"#;

/// Map of resolved [`ComputedStyle`]s keyed by DOM [`NodeId`].
#[derive(Debug, Default)]
pub struct StyledDocument {
    styles: HashMap<NodeId, ComputedStyle>,
    /// Number of CSS style rules parsed by Stylo (UA + author).
    pub stylo_rule_count: usize,
}

impl StyledDocument {
    /// Returns the resolved [`ComputedStyle`] for `id`, if present.
    #[must_use]
    pub fn style(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.styles.get(&id)
    }
}

#[derive(Debug, Clone)]
struct CssDeclaration {
    name: String,
    value: String,
    important: bool,
}

#[derive(Debug, Clone)]
struct ParsedRule {
    selectors: Vec<SelectorChain>,
    declarations: Vec<CssDeclaration>,
    origin_rank: u8,
    source_order: usize,
}

#[derive(Debug, Clone)]
struct SimpleSelector {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
}

impl SimpleSelector {
    fn specificity(&self) -> (u32, u32, u32) {
        let ids = u32::from(self.id.is_some());
        let classes = u32::try_from(self.classes.len()).unwrap_or(u32::MAX);
        let tags = u32::from(self.tag.as_deref().is_some_and(|t| t != "*"));
        (ids, classes, tags)
    }

    fn matches(&self, doc: &ParsedDocument, node_id: NodeId) -> bool {
        let Some(NodeData::Element { tag, .. }) = doc.node_data(node_id) else {
            return false;
        };
        if let Some(ref want_tag) = self.tag
            && want_tag != "*"
            && !tag.eq_ignore_ascii_case(want_tag)
        {
            return false;
        }
        if let Some(ref want_id) = self.id {
            let actual = doc.attr(node_id, "id").unwrap_or("");
            if actual != want_id {
                return false;
            }
        }
        if !self.classes.is_empty() {
            let class_attr = doc.attr(node_id, "class").unwrap_or("");
            for want_class in &self.classes {
                if !class_attr.split_whitespace().any(|c| c == want_class) {
                    return false;
                }
            }
        }
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Combinator {
    Descendant,
    Child,
}

#[derive(Debug, Clone)]
struct SelectorChain {
    /// Sequence of `(combinator_to_previous, simple_selector)` stored left-to-right.
    parts: Vec<(Option<Combinator>, SimpleSelector)>,
}

impl SelectorChain {
    fn specificity(&self) -> (u32, u32, u32) {
        self.parts.iter().fold((0, 0, 0), |acc, (_, s)| {
            let (i, c, t) = s.specificity();
            (acc.0 + i, acc.1 + c, acc.2 + t)
        })
    }

    fn matches(&self, doc: &ParsedDocument, node_id: NodeId) -> bool {
        let Some((_, last)) = self.parts.last() else {
            return false;
        };
        if !last.matches(doc, node_id) {
            return false;
        }
        let mut current = node_id;
        for idx in (0..self.parts.len() - 1).rev() {
            let comb = self.parts[idx + 1].0.unwrap_or(Combinator::Descendant);
            let want = &self.parts[idx].1;
            match comb {
                Combinator::Child => {
                    let Some(parent) = doc.arena().get(current).and_then(|n| n.parent) else {
                        return false;
                    };
                    if !want.matches(doc, parent) {
                        return false;
                    }
                    current = parent;
                }
                Combinator::Descendant => {
                    let mut cursor = doc.arena().get(current).and_then(|n| n.parent);
                    let mut found = None;
                    while let Some(anc) = cursor {
                        if want.matches(doc, anc) {
                            found = Some(anc);
                            break;
                        }
                        cursor = doc.arena().get(anc).and_then(|n| n.parent);
                    }
                    let Some(anc) = found else {
                        return false;
                    };
                    current = anc;
                }
            }
        }
        true
    }
}

fn parse_simple_selector(token: &str) -> Option<SimpleSelector> {
    let s = token.trim();
    if s.is_empty() {
        return None;
    }
    let mut tag = None;
    let mut id = None;
    let mut classes = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b'#' || ch == b'.' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && bytes[end] != b'#' && bytes[end] != b'.' {
                end += 1;
            }
            let ident = &s[start..end];
            if !ident.is_empty() {
                if ch == b'#' {
                    id = Some(ident.to_owned());
                } else {
                    classes.push(ident.to_owned());
                }
            }
            i = end;
        } else {
            let start = i;
            let mut end = start;
            while end < bytes.len() && bytes[end] != b'#' && bytes[end] != b'.' {
                end += 1;
            }
            let t = s[start..end].trim();
            if !t.is_empty() {
                tag = Some(t.to_ascii_lowercase());
            }
            i = end;
        }
    }
    if tag.is_none() && id.is_none() && classes.is_empty() {
        None
    } else {
        Some(SimpleSelector { tag, id, classes })
    }
}

fn parse_selector_list(input: &str) -> Vec<SelectorChain> {
    let mut out = Vec::new();
    for raw_sel in input.split(',') {
        let normalized = raw_sel.replace('>', " > ");
        let mut parts = Vec::new();
        let mut next_comb: Option<Combinator> = None;
        for tok in normalized.split_whitespace() {
            if tok == ">" {
                next_comb = Some(Combinator::Child);
                continue;
            }
            if let Some(simple) = parse_simple_selector(tok) {
                let comb = if parts.is_empty() {
                    None
                } else {
                    Some(next_comb.unwrap_or(Combinator::Descendant))
                };
                parts.push((comb, simple));
                next_comb = None;
            }
        }
        if !parts.is_empty() {
            out.push(SelectorChain { parts });
        }
    }
    out
}

fn parse_inline_declarations(css: &str) -> Vec<CssDeclaration> {
    let mut out = Vec::new();
    for part in css.split(';') {
        let Some((k, v_raw)) = part.split_once(':') else {
            continue;
        };
        let name = k.trim().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        let v_trimmed = v_raw.trim();
        let lower_v = v_trimmed.to_ascii_lowercase();
        let (value, important) = if lower_v.ends_with("important") {
            let without_word = &v_trimmed[..v_trimmed.len() - "important".len()];
            if let Some(before_bang) = without_word.trim_end().strip_suffix('!') {
                (before_bang.trim().to_owned(), true)
            } else {
                (v_trimmed.to_owned(), false)
            }
        } else {
            (v_trimmed.to_owned(), false)
        };
        out.push(CssDeclaration {
            name,
            value,
            important,
        });
    }
    out
}

/// Parses a CSS stylesheet using **Stylo (`stylo 0.26.0`)** and extracts cascade rules.
fn parse_stylesheet_with_stylo(
    css: &str,
    origin: Origin,
    origin_rank: u8,
    order_counter: &mut usize,
    out: &mut Vec<ParsedRule>,
) {
    let shared_lock = SharedRwLock::new();
    let media = ServoArc::new(shared_lock.wrap(MediaList::empty()));
    let url = style::servo_arc::Arc::new(
        "about:blank"
            .parse()
            .expect("static valid URL for Stylo stylesheet"),
    );
    let sheet = Stylesheet::from_str(
        css,
        UrlExtraData(url),
        origin,
        media,
        shared_lock.clone(),
        None,
        None,
        QuirksMode::NoQuirks,
        AllowImportRules::No,
    );
    let guard: SharedRwLockReadGuard<'_> = shared_lock.read();
    let contents = sheet.contents.read_with(&guard);
    let rules = contents.rules.read_with(&guard);
    for rule in rules.0.iter() {
        if let CssRule::Style(style_lock) = rule {
            let style_rule = style_lock.read_with(&guard);
            let selector_str = style_rule.selectors.to_css_string();
            let selectors = parse_selector_list(&selector_str);
            if selectors.is_empty() {
                continue;
            }
            let block = style_rule.block.read_with(&guard);
            let mut declarations = Vec::new();
            for (decl, importance) in block.declaration_importance_iter() {
                let name = decl.id().name().into_owned().to_ascii_lowercase();
                let mut val_css = String::new();
                if decl.to_css(&mut val_css).is_ok() {
                    declarations.push(CssDeclaration {
                        name,
                        value: val_css,
                        important: importance.important(),
                    });
                }
            }
            if !declarations.is_empty() {
                let order = *order_counter;
                *order_counter += 1;
                out.push(ParsedRule {
                    selectors,
                    declarations,
                    origin_rank,
                    source_order: order,
                });
            }
        }
    }
}

fn parse_px(value: &str) -> Option<f32> {
    let trimmed = value.trim();
    if trimmed == "0" {
        return Some(0.0);
    }
    let num = trimmed.strip_suffix("px").unwrap_or(trimmed).trim();
    num.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
}

fn parse_box_edges(value: &str) -> Option<[f32; 4]> {
    let nums: Vec<f32> = value.split_whitespace().filter_map(parse_px).collect();
    match nums.as_slice() {
        [all] => Some([*all, *all, *all, *all]),
        [v, h] => Some([*v, *h, *v, *h]),
        [t, h, b] => Some([*t, *h, *b, *h]),
        [t, r, b, l] => Some([*t, *r, *b, *l]),
        _ => None,
    }
}

fn parse_color(value: &str) -> Option<[u8; 4]> {
    let v = value.trim().to_ascii_lowercase();
    if let Some(hex) = v.strip_prefix('#') {
        if !hex.is_ascii() {
            return None;
        }
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some([r, g, b, 255]);
        }
        if hex.len() == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some([r, g, b, 255]);
        }
        if hex.len() == 8 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            return Some([r, g, b, a]);
        }
        return None;
    }
    if let Some(inner) = v.strip_prefix("rgb(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<u8> = inner
            .split(',')
            .filter_map(|p| p.trim().parse::<u8>().ok())
            .collect();
        if parts.len() == 3 {
            return Some([parts[0], parts[1], parts[2], 255]);
        }
    }
    if let Some(inner) = v.strip_prefix("rgba(").and_then(|s| s.strip_suffix(')')) {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() == 4 {
            let r = parts[0].parse::<u8>().ok()?;
            let g = parts[1].parse::<u8>().ok()?;
            let b = parts[2].parse::<u8>().ok()?;
            let a_f = parts[3]
                .parse::<f32>()
                .ok()
                .filter(|a| a.is_finite())?
                .clamp(0.0, 1.0);
            return Some([r, g, b, (a_f * 255.0).round() as u8]);
        }
    }
    match v.as_str() {
        "black" => Some([0, 0, 0, 255]),
        "white" => Some([255, 255, 255, 255]),
        "red" => Some([255, 0, 0, 255]),
        "green" => Some([0, 128, 0, 255]),
        "blue" => Some([0, 0, 255, 255]),
        "yellow" => Some([255, 255, 0, 255]),
        "gray" | "grey" => Some([128, 128, 128, 255]),
        "transparent" => Some([0, 0, 0, 0]),
        _ => None,
    }
}

fn apply_declaration(style: &mut ComputedStyle, name: &str, value: &str) {
    let val = value.trim();
    match name {
        "display" => match val.to_ascii_lowercase().as_str() {
            "none" => style.display = DisplayMode::None,
            "flex" => style.display = DisplayMode::Flex,
            "block" => style.display = DisplayMode::Block,
            "inline" => style.display = DisplayMode::Inline,
            _ => {}
        },
        "flex-direction" => match val.to_ascii_lowercase().as_str() {
            "row" => style.flex_direction = FlexDirection::Row,
            "column" => style.flex_direction = FlexDirection::Column,
            _ => {}
        },
        "width" => {
            if let Some(px) = parse_px(val) {
                style.width = Some(px);
            }
        }
        "height" => {
            if let Some(px) = parse_px(val) {
                style.height = Some(px);
            }
        }
        "margin" => {
            if let Some(edges) = parse_box_edges(val) {
                style.margin = edges;
            }
        }
        "margin-top" => {
            if let Some(px) = parse_px(val) {
                style.margin[0] = px;
            }
        }
        "margin-right" => {
            if let Some(px) = parse_px(val) {
                style.margin[1] = px;
            }
        }
        "margin-bottom" => {
            if let Some(px) = parse_px(val) {
                style.margin[2] = px;
            }
        }
        "margin-left" => {
            if let Some(px) = parse_px(val) {
                style.margin[3] = px;
            }
        }
        "padding" => {
            if let Some(edges) = parse_box_edges(val) {
                style.padding = edges;
            }
        }
        "padding-top" => {
            if let Some(px) = parse_px(val) {
                style.padding[0] = px;
            }
        }
        "padding-right" => {
            if let Some(px) = parse_px(val) {
                style.padding[1] = px;
            }
        }
        "padding-bottom" => {
            if let Some(px) = parse_px(val) {
                style.padding[2] = px;
            }
        }
        "padding-left" => {
            if let Some(px) = parse_px(val) {
                style.padding[3] = px;
            }
        }
        "column-gap" => {
            if let Some(px) = parse_px(val) {
                style.gap[0] = px;
            }
        }
        "row-gap" => {
            if let Some(px) = parse_px(val) {
                style.gap[1] = px;
            }
        }
        "gap" => {
            let parts: Vec<f32> = val.split_whitespace().filter_map(parse_px).collect();
            if parts.len() == 1 {
                style.gap = [parts[0], parts[0]];
            } else if parts.len() == 2 {
                style.gap = [parts[0], parts[1]];
            }
        }
        "border-top-width" => {
            if let Some(px) = parse_px(val) {
                style.border_width[0] = px;
            }
        }
        "border-right-width" => {
            if let Some(px) = parse_px(val) {
                style.border_width[1] = px;
            }
        }
        "border-bottom-width" => {
            if let Some(px) = parse_px(val) {
                style.border_width[2] = px;
            }
        }
        "border-left-width" => {
            if let Some(px) = parse_px(val) {
                style.border_width[3] = px;
            }
        }
        "border-top-color" | "border-right-color" | "border-bottom-color" | "border-left-color" => {
            if let Some(c) = parse_color(val) {
                style.border_color = c;
            }
        }
        "border" => {
            if val.eq_ignore_ascii_case("none") || val == "0" {
                style.border_width = [0.0; 4];
                return;
            }
            let mut width = 0.0f32;
            let mut color = None;
            for tok in val.split_whitespace() {
                if let Some(px) = parse_px(tok) {
                    width = px;
                } else if let Some(c) = parse_color(tok) {
                    color = Some(c);
                }
            }
            style.border_width = [width; 4];
            if let Some(c) = color {
                style.border_color = c;
            }
        }
        "background-color" | "background" => {
            if let Some(c) = parse_color(val) {
                style.background = Some(c);
            }
        }
        "color" => {
            if let Some(c) = parse_color(val) {
                style.color = c;
            }
        }
        "font-size" => {
            if let Some(px) = parse_px(val)
                && px > 0.0
            {
                style.font_size = px;
            }
        }
        "font-weight" => {
            let lower = val.to_ascii_lowercase();
            if lower == "bold" || lower == "bolder" {
                style.font_bold = true;
            } else if lower == "normal" {
                style.font_bold = false;
            } else if let Ok(w) = lower.parse::<u32>() {
                style.font_bold = w >= 600;
            }
        }
        _ => {}
    }
}

fn collect_style_text(doc: &ParsedDocument, node_id: NodeId, out: &mut Vec<String>) {
    if let Some(NodeData::Element { tag, .. }) = doc.node_data(node_id)
        && tag.eq_ignore_ascii_case("style")
        && let Some(node) = doc.arena().get(node_id)
    {
        let mut css = String::new();
        for &cid in &node.children {
            if let Some(NodeData::Text(t)) = doc.node_data(cid) {
                css.push_str(t);
            }
        }
        if !css.trim().is_empty() {
            out.push(css);
        }
        return;
    }
    if let Some(node) = doc.arena().get(node_id) {
        for &cid in &node.children {
            collect_style_text(doc, cid, out);
        }
    }
}

/// Runs Stylo stylesheet parsing and CSS cascade over `doc`.
#[must_use]
pub fn style_document(doc: &ParsedDocument) -> StyledDocument {
    let mut rules = Vec::new();
    let mut order = 0usize;
    parse_stylesheet_with_stylo(UA_CSS, Origin::UserAgent, 0, &mut order, &mut rules);

    let mut author_sheets = Vec::new();
    collect_style_text(doc, doc.root(), &mut author_sheets);
    for css in &author_sheets {
        parse_stylesheet_with_stylo(css, Origin::Author, 1, &mut order, &mut rules);
    }

    let stylo_rule_count = rules.len();
    let mut styles = HashMap::new();
    resolve_subtree(
        doc,
        doc.root(),
        &rules,
        &ComputedStyle::default(),
        &mut styles,
    );
    StyledDocument {
        styles,
        stylo_rule_count,
    }
}

type CascadeEntry<'a> = ((bool, u8, bool, u32, u32, u32, usize), &'a CssDeclaration);

fn resolve_subtree(
    doc: &ParsedDocument,
    node_id: NodeId,
    rules: &[ParsedRule],
    parent_style: &ComputedStyle,
    out: &mut HashMap<NodeId, ComputedStyle>,
) {
    let mut computed = ComputedStyle {
        color: parent_style.color,
        font_size: parent_style.font_size,
        font_bold: parent_style.font_bold,
        ..ComputedStyle::default()
    };

    if matches!(doc.node_data(node_id), Some(NodeData::Element { .. })) {
        // Cascade key: (important, origin_rank, is_inline, id_spec, class_spec, tag_spec, source_order)
        let mut winning: Vec<CascadeEntry<'_>> = Vec::new();
        for rule in rules {
            let best_spec = rule
                .selectors
                .iter()
                .filter(|sel| sel.matches(doc, node_id))
                .map(SelectorChain::specificity)
                .max();
            if let Some((id_s, cls_s, tag_s)) = best_spec {
                for decl in &rule.declarations {
                    // Per CSS Cascade, UA `!important` beats author `!important`.
                    let origin_key = if decl.important {
                        255 - rule.origin_rank
                    } else {
                        rule.origin_rank
                    };
                    winning.push((
                        (
                            decl.important,
                            origin_key,
                            false,
                            id_s,
                            cls_s,
                            tag_s,
                            rule.source_order,
                        ),
                        decl,
                    ));
                }
            }
        }
        let inline_decls = doc
            .attr(node_id, "style")
            .map(parse_inline_declarations)
            .unwrap_or_default();
        for (idx, decl) in inline_decls.iter().enumerate() {
            let origin_key = if decl.important { 255 - 1 } else { 1 };
            winning.push(((decl.important, origin_key, true, 0, 0, 0, idx), decl));
        }
        winning.sort_by_key(|(key, _)| *key);
        for (_, decl) in winning {
            apply_declaration(&mut computed, &decl.name, &decl.value);
        }
    }

    let for_children = computed.clone();
    out.insert(node_id, computed);

    if for_children.display == DisplayMode::None {
        return;
    }
    if let Some(node) = doc.arena().get(node_id) {
        for &cid in &node.children {
            resolve_subtree(doc, cid, rules, &for_children, out);
        }
    }
}
