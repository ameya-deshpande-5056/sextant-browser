//! CSS parsing, selector matching, and the cascade built on **Stylo (`stylo 0.26.0`)**.
//!
//! Stylo's real `TNode` / `TElement` / `TDocument` traits are implemented over
//! [`sextant_html::ParsedDocument`]. UA and author stylesheets are inserted into Stylo's
//! `Stylist` and each element is resolved through `StyleResolverForElement` (Stylist matching,
//! cascade, inheritance, `!important`, origins, and inline styles). No custom selector parser
//! or cascade code remains.
//!
//! Zero `unsafe {}` blocks in this module (5 `unsafe fn` Stylo `TElement` trait impls carry `/// # Safety` docs).

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};

use selectors::Element as SelectorsElement;
use selectors::attr::{AttrSelectorOperation, CaseSensitivity, NamespaceConstraint};
use selectors::bloom::BloomFilter;
use selectors::matching::ElementSelectorFlags;
use sextant_dom_arena::NodeId;
use sextant_html::{NodeData, ParsedDocument};
use style::animation::DocumentAnimationSet;
use style::bloom::each_relevant_element_hash;
use style::context::{
    QuirksMode, RegisteredSpeculativePainters, SharedStyleContext, StyleContext,
    StyleSystemOptions, ThreadLocalStyleContext,
};
use style::data::{ElementDataWrapper, ElementStyles};
use style::device::Device;
use style::device::servo::{FontMetricsProvider, MediaData};
use style::dom::{TElement, TNode};
use style::font_metrics::FontMetrics;
use style::media_queries::{MediaList, MediaType};
use style::properties::declaration_block::parse_style_attribute;
use style::properties::longhands;
use style::properties::style_structs::Font;
use style::properties::{ComputedValues, PropertyDeclarationBlock};
use style::queries::values::{
    PrefersColorScheme, PrefersContrast, PrefersReducedMotion, PrefersReducedTransparency,
};
use style::selector_parser::{
    AttrValue, Lang, NonTSPseudoClass, PseudoElement, SelectorImpl as StyloSelectorImpl,
    SnapshotMap,
};
use style::servo::media_features::PointerCapabilities;
use style::servo_arc::{Arc as ServoArc, ArcBorrow};
use style::shared_lock::{Locked, SharedRwLock, SharedRwLockReadGuard, StylesheetGuards};
use style::style_resolver::{PseudoElementResolution, StyleResolverForElement};
use style::stylesheets::{AllowImportRules, DocumentStyleSheet, Origin, Stylesheet, UrlExtraData};
use style::stylist::{RuleInclusion, Stylist};
use style::traversal_flags::TraversalFlags;
use style::values::AtomIdent;
use style::values::computed::{
    BorderSideWidth, Clear, Color as ComputedColor, DirectionProperty, Display, FlexDirection,
    Float, Inset, Length, LengthPercentage, Margin, NonNegativeLengthPercentage, PositionProperty,
    Size,
};
use style::values::generics::color::GenericColor;
use style::values::generics::length::{
    GenericLengthPercentageOrAuto, GenericLengthPercentageOrNormal, GenericMargin, GenericSize,
};
use style::{Atom, LocalName as StyloLocalName, Namespace as StyloNamespace};
use stylo_dom::ElementState;
use taffy::prelude::{
    Dimension, Display as TaffyDisplay, FlexDirection as TaffyFlexDirection,
    LengthPercentage as TaffyLengthPercentage, Size as TaffySize,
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
    /// Grid container box (`display: grid`).
    Grid,
    /// Inline box.
    Inline,
    /// Inline-block box.
    InlineBlock,
    /// Table wrapper box.
    Table,
    /// Table row box.
    TableRow,
    /// Table row group (`tbody`/`thead`/`tfoot`).
    TableRowGroup,
    /// Table cell box.
    TableCell,
    /// Table caption box.
    TableCaption,
    /// Table column group (`colgroup`) box.
    TableColumnGroup,
    /// Table column (`col`) box.
    TableColumn,
}

/// CSS `position` mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionMode {
    /// Normal flow.
    Static,
    /// Relative to static position.
    Relative,
    /// Out of flow, positioned to the containing block.
    Absolute,
    /// Out of flow, positioned to the viewport.
    Fixed,
}

/// CSS `float` mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloatMode {
    /// Not floated.
    None,
    /// Float to the left edge.
    Left,
    /// Float to the right edge.
    Right,
}

/// Simplified CSS Grid track sizing extracted from Stylo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GridTrack {
    /// Fixed length in CSS px.
    Px(f32),
    /// Percentage of container axis (`0.0..=1.0`).
    Percent(f32),
    /// Flexible fraction (`fr`).
    Fr(f32),
    /// Automatic sizing (`auto`).
    Auto,
}

/// CSS `overflow` mode for clipping painted descendants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverflowMode {
    /// Overflow is not clipped (`overflow: visible`).
    Visible,
    /// Overflow is clipped to the padding box (`overflow: hidden`).
    Hidden,
    /// Overflow is clipped to the padding box (`overflow: clip`).
    Clip,
    /// Overflow is clipped with scrolling reserved (`overflow: scroll`).
    Scroll,
    /// Overflow is clipped with scrolling reserved (`overflow: auto`).
    Auto,
}

impl OverflowMode {
    /// Returns `true` when this mode clips descendants to the padding box.
    #[must_use]
    pub const fn clips(self) -> bool {
        !matches!(self, Self::Visible)
    }
}

/// CSS `background-clip` painting area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundClipMode {
    /// Background paints behind border, padding, and content (`border-box`).
    BorderBox,
    /// Background paints behind padding and content (`padding-box`).
    PaddingBox,
    /// Background paints behind content only (`content-box`).
    ContentBox,
}

/// CSS `caption-side` placement for table captions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionSideMode {
    /// Caption sits above the table grid box.
    Top,
    /// Caption sits below the table grid box.
    Bottom,
}

/// CSS `border-*-style` values with CSS 2.1 §17.6.2.1 collapsed-border conflict rank.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderStyleMode {
    /// `border-style: none` (lowest priority; suppresses border unless another edge wins).
    None,
    /// `border-style: hidden` (highest priority in `border-collapse: collapse`; hides edge).
    Hidden,
    /// `border-style: inset`.
    Inset,
    /// `border-style: groove`.
    Groove,
    /// `border-style: outset`.
    Outset,
    /// `border-style: ridge`.
    Ridge,
    /// `border-style: dotted`.
    Dotted,
    /// `border-style: dashed`.
    Dashed,
    /// `border-style: solid`.
    Solid,
    /// `border-style: double`.
    Double,
}

impl BorderStyleMode {
    /// CSS 2.1 §17.6.2.1 border style priority rank for equal-width tie-breaking.
    #[must_use]
    pub const fn conflict_rank(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Inset => 1,
            Self::Groove => 2,
            Self::Outset => 3,
            Self::Ridge => 4,
            Self::Dotted => 5,
            Self::Dashed => 6,
            Self::Solid => 7,
            Self::Double => 8,
            Self::Hidden => 255,
        }
    }
}

/// CSS `border-collapse` mode for tables.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderCollapseMode {
    /// Tables use separate cell borders (`border-collapse: separate`).
    Separate,
    /// Adjacent table and cell borders are shared (`border-collapse: collapse`).
    Collapse,
}

/// CSS `direction` mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectionMode {
    /// Left-to-right inline base direction.
    Ltr,
    /// Right-to-left inline base direction.
    Rtl,
}

/// CSS `clear` mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClearMode {
    /// No clearance.
    None,
    /// Clear left floats.
    Left,
    /// Clear right floats.
    Right,
    /// Clear both sides.
    Both,
}

/// Computed style properties consumed by layout and painting.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedStyle {
    /// Resolved `display` mode.
    pub display: DisplayMode,
    /// Resolved `position` mode.
    pub position: PositionMode,
    /// Resolved `float` mode.
    pub float: FloatMode,
    /// Resolved `clear` mode.
    pub clear: ClearMode,
    /// Resolved `flex-direction`.
    pub flex_direction: TaffyFlexDirection,
    /// Resolved `direction`.
    pub direction: DirectionMode,
    /// Optional explicit width (`px`).
    pub width: Option<f32>,
    /// Optional explicit height (`px`).
    pub height: Option<f32>,
    /// Top/right/bottom/left insets (`px`), if specified.
    pub inset: [Option<f32>; 4],
    /// Margin (`top, right, bottom, left`) in px.
    pub margin: [f32; 4],
    /// Padding (`top, right, bottom, left`) in px.
    pub padding: [f32; 4],
    /// Flex/Grid gap (`column, row`) in px.
    pub gap: [f32; 2],
    /// Parsed `grid-template-columns` tracks.
    pub grid_template_columns: Vec<GridTrack>,
    /// Parsed `grid-template-rows` tracks.
    pub grid_template_rows: Vec<GridTrack>,
    /// Resolved table `border-collapse` mode.
    pub border_collapse: BorderCollapseMode,
    /// Resolved table `caption-side` placement.
    pub caption_side: CaptionSideMode,
    /// Resolved table `border-spacing` (`horizontal, vertical`) in px (separate mode).
    pub border_spacing: [f32; 2],
    /// Border width (`top, right, bottom, left`) in px.
    pub border_width: [f32; 4],
    /// Top border color (RGBA).
    pub border_color: [u8; 4],
    /// Per-side border colors (`top, right, bottom, left`, RGBA).
    pub border_colors: [[u8; 4]; 4],
    /// Per-side border styles (`top, right, bottom, left`).
    pub border_styles: [BorderStyleMode; 4],
    /// Resolved `overflow-x` mode.
    pub overflow_x: OverflowMode,
    /// Resolved `overflow-y` mode.
    pub overflow_y: OverflowMode,
    /// Resolved `background-clip` box.
    pub background_clip: BackgroundClipMode,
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
            position: PositionMode::Static,
            float: FloatMode::None,
            clear: ClearMode::None,
            flex_direction: TaffyFlexDirection::Row,
            direction: DirectionMode::Ltr,
            width: None,
            height: None,
            inset: [None; 4],
            margin: [0.0; 4],
            padding: [0.0; 4],
            gap: [0.0; 2],
            grid_template_columns: Vec::new(),
            grid_template_rows: Vec::new(),
            border_collapse: BorderCollapseMode::Separate,
            caption_side: CaptionSideMode::Top,
            border_spacing: [0.0; 2],
            border_width: [0.0; 4],
            border_color: [0, 0, 0, 255],
            border_colors: [[0, 0, 0, 255]; 4],
            border_styles: [BorderStyleMode::None; 4],
            overflow_x: OverflowMode::Visible,
            overflow_y: OverflowMode::Visible,
            background_clip: BackgroundClipMode::BorderBox,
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
                DisplayMode::None => TaffyDisplay::None,
                DisplayMode::Flex => TaffyDisplay::Flex,
                DisplayMode::Block
                | DisplayMode::Inline
                | DisplayMode::InlineBlock
                | DisplayMode::Table
                | DisplayMode::TableRow
                | DisplayMode::TableRowGroup
                | DisplayMode::TableCell
                | DisplayMode::TableCaption
                | DisplayMode::TableColumnGroup
                | DisplayMode::TableColumn => TaffyDisplay::Block,
                DisplayMode::Grid => TaffyDisplay::Grid,
            },
            flex_direction: self.flex_direction,
            margin: taffy::Rect {
                top: taffy::LengthPercentageAuto::length(self.margin[0]),
                right: taffy::LengthPercentageAuto::length(self.margin[1]),
                bottom: taffy::LengthPercentageAuto::length(self.margin[2]),
                left: taffy::LengthPercentageAuto::length(self.margin[3]),
            },
            padding: taffy::Rect {
                top: TaffyLengthPercentage::length(self.padding[0]),
                right: TaffyLengthPercentage::length(self.padding[1]),
                bottom: TaffyLengthPercentage::length(self.padding[2]),
                left: TaffyLengthPercentage::length(self.padding[3]),
            },
            border: taffy::Rect {
                top: TaffyLengthPercentage::length(self.border_width[0]),
                right: TaffyLengthPercentage::length(self.border_width[1]),
                bottom: TaffyLengthPercentage::length(self.border_width[2]),
                left: TaffyLengthPercentage::length(self.border_width[3]),
            },
            gap: TaffySize {
                width: TaffyLengthPercentage::length(self.gap[0]),
                height: TaffyLengthPercentage::length(self.gap[1]),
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
img { display: inline-block; }
strong { font-weight: bold; }
a { color: #1d4ed8; }
table { display: table; }
caption { display: table-caption; }
thead, tbody, tfoot { display: table-row-group; }
tr { display: table-row; }
td, th { display: table-cell; }
colgroup { display: table-column-group; }
col { display: table-column; }
"#;

/// Map of resolved [`ComputedStyle`]s keyed by DOM [`NodeId`].
#[derive(Debug, Default)]
pub struct StyledDocument {
    styles: HashMap<NodeId, ComputedStyle>,
    /// Number of CSS selectors loaded into Stylo's `Stylist`.
    pub stylo_rule_count: usize,
}

impl StyledDocument {
    /// Returns the resolved [`ComputedStyle`] for `id`, if present.
    #[must_use]
    pub fn style(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.styles.get(&id)
    }
}

// ---------------------------------------------------------------------------
// Stylo DOM adapter over `sextant_html::ParsedDocument`
// ---------------------------------------------------------------------------

struct StyleWorld {
    shared_lock: SharedRwLock,
    viewport: [f32; 2],
    local_names: HashMap<NodeId, StyloLocalName>,
    namespaces: HashMap<NodeId, StyloNamespace>,
    ids: HashMap<NodeId, Atom>,
    classes: HashMap<NodeId, Vec<AtomIdent>>,
    attr_names: HashMap<NodeId, Vec<StyloLocalName>>,
    attr_values: HashMap<NodeId, Vec<(String, String)>>,
    inline_styles: HashMap<NodeId, ServoArc<Locked<PropertyDeclarationBlock>>>,
    element_data: HashMap<NodeId, Box<ElementDataWrapper>>,
    opaque_ptrs: HashMap<NodeId, Box<u8>>,
    selector_flags: RefCell<HashMap<NodeId, ElementSelectorFlags>>,
    empty_ns: StyloNamespace,
}

impl StyleWorld {
    fn new(doc: &ParsedDocument, viewport_width: f32, viewport_height: f32) -> Self {
        let shared_lock = SharedRwLock::new();
        let html_ns = StyloNamespace::from("http://www.w3.org/1999/xhtml");
        let empty_ns = StyloNamespace::from("");
        let mut local_names = HashMap::new();
        let mut namespaces = HashMap::new();
        let mut ids = HashMap::new();
        let mut classes = HashMap::new();
        let mut attr_names = HashMap::new();
        let mut attr_values = HashMap::new();
        let mut inline_styles = HashMap::new();
        let mut element_data = HashMap::new();
        let mut opaque_ptrs = HashMap::new();

        let url_data = UrlExtraData(ServoArc::new(
            "about:blank"
                .parse::<url::Url>()
                .expect("static valid URL for Stylo parsing"),
        ));

        for (id, data) in doc.all_nodes() {
            let NodeData::Element { tag, attrs } = data else {
                continue;
            };
            local_names.insert(id, StyloLocalName::from(tag.as_str()));
            namespaces.insert(id, html_ns.clone());
            for (name, value) in attrs {
                if name.eq_ignore_ascii_case("id") {
                    ids.insert(id, Atom::from(value.as_str()));
                } else if name.eq_ignore_ascii_case("class") {
                    let list: Vec<AtomIdent> =
                        value.split_whitespace().map(AtomIdent::from).collect();
                    classes.insert(id, list);
                }
            }
            attr_names.insert(
                id,
                attrs
                    .iter()
                    .map(|(name, _)| StyloLocalName::from(name.as_str()))
                    .collect(),
            );
            attr_values.insert(id, attrs.clone());
            if let Some(style_text) = doc.attr(id, "style") {
                let block = parse_style_attribute(
                    style_text,
                    &url_data,
                    None,
                    QuirksMode::NoQuirks,
                    style::stylesheets::CssRuleType::Style,
                );
                inline_styles.insert(id, ServoArc::new(shared_lock.wrap(block)));
            }
            element_data.insert(id, Box::new(ElementDataWrapper::default()));
            opaque_ptrs.insert(id, Box::new(0u8));
        }

        Self {
            shared_lock,
            viewport: [viewport_width.max(1.0), viewport_height.max(1.0)],
            local_names,
            namespaces,
            ids,
            classes,
            attr_names,
            attr_values,
            inline_styles,
            element_data,
            opaque_ptrs,
            selector_flags: RefCell::new(HashMap::new()),
            empty_ns,
        }
    }

    fn tag<'s>(&'s self, doc: &'s ParsedDocument, id: NodeId) -> Option<&'s str> {
        match doc.node_data(id)? {
            NodeData::Element { tag, .. } => Some(tag.as_str()),
            _ => None,
        }
    }

    fn attr<'s>(&'s self, id: NodeId, name: &str) -> Option<&'s str> {
        self.attr_values.get(&id).and_then(|attrs| {
            attrs
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        })
    }
}

/// Per-node handle shared by Stylo's pointer-sized `TNode`/`TElement` wrappers.
struct NodeHandle<'a> {
    doc: &'a ParsedDocument,
    world: &'a StyleWorld,
    id: NodeId,
    handles: RefCell<&'a [Box<NodeHandle<'a>>]>,
}

impl<'a> NodeHandle<'a> {
    fn handles(self: &'a NodeHandle<'a>) -> &'a [Box<NodeHandle<'a>>] {
        *self.handles.borrow()
    }

    fn node(self: &'a NodeHandle<'a>) -> NodeW<'a> {
        NodeW { handle: self }
    }

    fn parent_id(&self) -> Option<NodeId> {
        self.doc.arena().get(self.id).and_then(|n| n.parent)
    }

    fn child_ids(self: &'a NodeHandle<'a>) -> &'a [NodeId] {
        self.doc
            .arena()
            .get(self.id)
            .map(|n| n.children.as_slice())
            .unwrap_or(&[])
    }

    fn sibling(self: &'a NodeHandle<'a>, offset: isize) -> Option<NodeW<'a>> {
        let parent = self.parent_id()?;
        let siblings = self
            .doc
            .arena()
            .get(parent)
            .map(|n| n.children.as_slice())?;
        let idx = siblings.iter().position(|&c| c == self.id)?;
        let next = idx.checked_add_signed(offset)?;
        let id = *siblings.get(next)?;
        node_from_id(self.handles(), id)
    }

    fn is_element(&self) -> bool {
        matches!(self.doc.node_data(self.id), Some(NodeData::Element { .. }))
    }

    fn tag(self: &'a NodeHandle<'a>) -> &'a str {
        self.world.tag(self.doc, self.id).unwrap_or("")
    }

    fn local(self: &'a NodeHandle<'a>) -> &'a StyloLocalName {
        self.world
            .local_names
            .get(&self.id)
            .expect("element has local name")
    }

    fn attr(self: &'a NodeHandle<'a>, name: &str) -> Option<&'a str> {
        self.world.attr(self.id, name)
    }

    fn element(self_ref: &'a NodeHandle<'a>) -> Option<ElementW<'a>> {
        self_ref
            .is_element()
            .then_some(ElementW { handle: self_ref })
    }
}

fn node_from_id<'a>(handles: &'a [Box<NodeHandle<'a>>], id: NodeId) -> Option<NodeW<'a>> {
    let handle = handles.get(id.index as usize)?;
    (handle.id == id).then_some(NodeW { handle })
}

/// Pointer-sized Stylo node wrapper.
#[derive(Clone, Copy)]
pub struct NodeW<'a> {
    handle: &'a NodeHandle<'a>,
}

impl fmt::Debug for NodeW<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.handle.doc.node_data(self.handle.id) {
            Some(NodeData::Element { tag, .. }) => {
                write!(f, "Element({tag}#{})", self.handle.id.index)
            }
            Some(NodeData::Text(t)) => write!(f, "Text({:?})", truncate(t)),
            Some(NodeData::Document) => write!(f, "Document"),
            Some(other) => write!(f, "{other:?}"),
            None => write!(f, "Invalid({})", self.handle.id.index),
        }
    }
}

impl style::dom::NodeInfo for NodeW<'_> {
    fn is_element(&self) -> bool {
        self.handle.is_element()
    }

    fn is_text_node(&self) -> bool {
        matches!(
            self.handle.doc.node_data(self.handle.id),
            Some(NodeData::Text(_))
        )
    }
}

impl PartialEq for NodeW<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.handle.id == other.handle.id
            && std::ptr::eq(self.handle.doc, other.handle.doc)
            && std::ptr::eq(self.handle.world, other.handle.world)
    }
}
impl Eq for NodeW<'_> {}

fn truncate(s: &str) -> &str {
    if s.len() > 24 {
        let mut end = 24;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        &s[..end]
    } else {
        s
    }
}

/// Pointer-sized Stylo element wrapper required by Stylo's style-sharing cache.
#[derive(Clone, Copy)]
pub struct ElementW<'a> {
    handle: &'a NodeHandle<'a>,
}

impl fmt::Debug for ElementW<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "SextantElement({}#{})",
            self.handle.tag(),
            self.handle.id.index
        )
    }
}

impl PartialEq for ElementW<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.handle.id == other.handle.id
            && std::ptr::eq(self.handle.doc, other.handle.doc)
            && std::ptr::eq(self.handle.world, other.handle.world)
    }
}
impl Eq for ElementW<'_> {}

impl Hash for ElementW<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.handle.id.hash(state);
    }
}

impl<'a> ElementW<'a> {
    fn node(&self) -> NodeW<'a> {
        self.handle.node()
    }

    fn world(&self) -> &'a StyleWorld {
        self.handle.world
    }

    fn id(&self) -> NodeId {
        self.handle.id
    }

    fn element_from_id(&self, id: NodeId) -> Option<ElementW<'a>> {
        let handle = self.handle.handles().get(id.index as usize)?;
        (handle.id == id && handle.is_element()).then_some(ElementW { handle })
    }
}

/// Pointer-sized Stylo document wrapper.
#[derive(Clone, Copy)]
pub struct DocumentW<'a> {
    root: NodeW<'a>,
}

impl fmt::Debug for DocumentW<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SextantDocument")
    }
}
impl PartialEq for DocumentW<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.root == other.root
    }
}
impl Eq for DocumentW<'_> {}

/// Pointer-sized Stylo shadow-root wrapper (shadow DOM is not implemented yet).
#[derive(Clone, Copy)]
pub struct ShadowW<'a> {
    root: NodeW<'a>,
}

impl fmt::Debug for ShadowW<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SextantShadowRoot")
    }
}
impl PartialEq for ShadowW<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.root == other.root
    }
}
impl Eq for ShadowW<'_> {}

impl<'a> TNode for NodeW<'a> {
    type ConcreteElement = ElementW<'a>;
    type ConcreteDocument = DocumentW<'a>;
    type ConcreteShadowRoot = ShadowW<'a>;

    fn parent_node(&self) -> Option<Self> {
        self.handle
            .parent_id()
            .and_then(|id| node_from_id(self.handle.handles(), id))
    }

    fn first_child(&self) -> Option<Self> {
        self.handle
            .child_ids()
            .first()
            .and_then(|&id| node_from_id(self.handle.handles(), id))
    }

    fn last_child(&self) -> Option<Self> {
        self.handle
            .child_ids()
            .last()
            .and_then(|&id| node_from_id(self.handle.handles(), id))
    }

    fn prev_sibling(&self) -> Option<Self> {
        self.handle.sibling(-1)
    }

    fn next_sibling(&self) -> Option<Self> {
        self.handle.sibling(1)
    }

    fn owner_doc(&self) -> Self::ConcreteDocument {
        DocumentW {
            root: self.handle.node(),
        }
    }

    fn is_in_document(&self) -> bool {
        true
    }

    fn traversal_parent(&self) -> Option<Self::ConcreteElement> {
        self.parent_node().and_then(|n| n.as_element())
    }

    fn opaque(&self) -> style::dom::OpaqueNode {
        style::dom::OpaqueNode(
            ((self.handle.id.index as usize) << 32) | self.handle.id.generation as usize,
        )
    }

    fn debug_id(self) -> usize {
        self.handle.id.index as usize
    }

    fn as_element(&self) -> Option<Self::ConcreteElement> {
        NodeHandle::element(self.handle)
    }

    fn as_document(&self) -> Option<Self::ConcreteDocument> {
        match self.handle.doc.node_data(self.handle.id) {
            Some(NodeData::Document) => Some(DocumentW {
                root: self.handle.node(),
            }),
            _ => None,
        }
    }

    fn as_shadow_root(&self) -> Option<Self::ConcreteShadowRoot> {
        None
    }
}

impl<'a> style::dom::TDocument for DocumentW<'a> {
    type ConcreteNode = NodeW<'a>;

    fn as_node(&self) -> Self::ConcreteNode {
        self.root
    }

    fn is_html_document(&self) -> bool {
        true
    }

    fn quirks_mode(&self) -> QuirksMode {
        match self.root.handle.doc.quirks_mode() {
            html5ever::tree_builder::QuirksMode::Quirks => QuirksMode::Quirks,
            html5ever::tree_builder::QuirksMode::LimitedQuirks => QuirksMode::LimitedQuirks,
            html5ever::tree_builder::QuirksMode::NoQuirks => QuirksMode::NoQuirks,
        }
    }

    fn shared_lock(&self) -> &SharedRwLock {
        &self.root.handle.world.shared_lock
    }
}

impl<'a> style::dom::TShadowRoot for ShadowW<'a> {
    type ConcreteNode = NodeW<'a>;

    fn as_node(&self) -> Self::ConcreteNode {
        self.root
    }

    fn host(&self) -> ElementW<'a> {
        ElementW {
            handle: self.root.handle,
        }
    }

    fn style_data<'b>(&self) -> Option<&'b style::stylist::CascadeData>
    where
        Self: 'b,
    {
        None
    }
}

impl<'a> SelectorsElement for ElementW<'a> {
    type Impl = StyloSelectorImpl;

    fn opaque(&self) -> selectors::OpaqueElement {
        let ptr = self
            .world()
            .opaque_ptrs
            .get(&self.id())
            .expect("element has opaque slot");
        selectors::OpaqueElement::new(&**ptr)
    }

    fn parent_element(&self) -> Option<Self> {
        let parent = self.handle.parent_id()?;
        self.element_from_id(parent)
    }

    fn parent_node_is_shadow_root(&self) -> bool {
        false
    }

    fn containing_shadow_host(&self) -> Option<Self> {
        None
    }

    fn is_pseudo_element(&self) -> bool {
        false
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        let mut cur = self.node().prev_sibling();
        while let Some(node) = cur {
            if let Some(el) = node.as_element() {
                return Some(el);
            }
            cur = node.prev_sibling();
        }
        None
    }

    fn next_sibling_element(&self) -> Option<Self> {
        let mut cur = self.node().next_sibling();
        while let Some(node) = cur {
            if let Some(el) = node.as_element() {
                return Some(el);
            }
            cur = node.next_sibling();
        }
        None
    }

    fn first_element_child(&self) -> Option<Self> {
        let mut cur = self.node().first_child();
        while let Some(node) = cur {
            if let Some(el) = node.as_element() {
                return Some(el);
            }
            cur = node.next_sibling();
        }
        None
    }

    fn is_html_element_in_html_document(&self) -> bool {
        true
    }

    fn has_local_name(
        &self,
        local_name: &<Self::Impl as selectors::SelectorImpl>::BorrowedLocalName,
    ) -> bool {
        &self.handle.local().0 == local_name
    }

    fn has_namespace(
        &self,
        ns: &<Self::Impl as selectors::SelectorImpl>::BorrowedNamespaceUrl,
    ) -> bool {
        self.world()
            .namespaces
            .get(&self.id())
            .is_some_and(|mine| &mine.0 == ns)
    }

    fn is_same_type(&self, other: &Self) -> bool {
        self.handle.tag() == other.handle.tag()
    }

    fn attr_matches(
        &self,
        ns: &NamespaceConstraint<&<Self::Impl as selectors::SelectorImpl>::NamespaceUrl>,
        local_name: &<Self::Impl as selectors::SelectorImpl>::LocalName,
        operation: &AttrSelectorOperation<&<Self::Impl as selectors::SelectorImpl>::AttrValue>,
    ) -> bool {
        match ns {
            NamespaceConstraint::Any => {}
            NamespaceConstraint::Specific(url) => {
                if **url != self.world().empty_ns {
                    return false;
                }
            }
        }
        let Some(attrs) = self.world().attr_values.get(&self.id()) else {
            return false;
        };
        let want: &str = AsRef::<str>::as_ref(&local_name.0);
        for (key, value) in attrs {
            if key.eq_ignore_ascii_case(want) {
                return operation.eval_str(value);
            }
        }
        false
    }

    fn match_non_ts_pseudo_class(
        &self,
        pc: &<Self::Impl as selectors::SelectorImpl>::NonTSPseudoClass,
        _context: &mut selectors::matching::MatchingContext<'_, Self::Impl>,
    ) -> bool {
        match pc {
            NonTSPseudoClass::Link | NonTSPseudoClass::AnyLink => {
                matches!(self.handle.tag(), "a" | "area") && self.handle.attr("href").is_some()
            }
            NonTSPseudoClass::Visited => false,
            _ => false,
        }
    }

    fn match_pseudo_element(
        &self,
        _pe: &<Self::Impl as selectors::SelectorImpl>::PseudoElement,
        _context: &mut selectors::matching::MatchingContext<'_, Self::Impl>,
    ) -> bool {
        false
    }

    fn apply_selector_flags(&self, flags: ElementSelectorFlags) {
        let mut map = self.world().selector_flags.borrow_mut();
        if let Some(entry) = map.get_mut(&self.id()) {
            entry.insert(flags);
        } else {
            map.insert(self.id(), flags);
        }
    }

    fn is_link(&self) -> bool {
        matches!(self.handle.tag(), "a" | "area") && self.handle.attr("href").is_some()
    }

    fn is_html_slot_element(&self) -> bool {
        self.handle.tag().eq_ignore_ascii_case("slot")
    }

    fn has_id(
        &self,
        id: &<Self::Impl as selectors::SelectorImpl>::Identifier,
        case_sensitivity: CaseSensitivity,
    ) -> bool {
        let Some(mine) = self.world().ids.get(&self.id()) else {
            return false;
        };
        let a: &str = AsRef::<str>::as_ref(mine);
        let b: &str = AsRef::<str>::as_ref(&id.0);
        match case_sensitivity {
            CaseSensitivity::CaseSensitive => a == b,
            CaseSensitivity::AsciiCaseInsensitive => a.eq_ignore_ascii_case(b),
        }
    }

    fn has_class(
        &self,
        name: &<Self::Impl as selectors::SelectorImpl>::Identifier,
        case_sensitivity: CaseSensitivity,
    ) -> bool {
        let Some(classes) = self.world().classes.get(&self.id()) else {
            return false;
        };
        let want: &str = AsRef::<str>::as_ref(&name.0);
        classes.iter().any(|class| {
            let mine: &str = AsRef::<str>::as_ref(&class.0);
            match case_sensitivity {
                CaseSensitivity::CaseSensitive => mine == want,
                CaseSensitivity::AsciiCaseInsensitive => mine.eq_ignore_ascii_case(want),
            }
        })
    }

    fn has_custom_state(
        &self,
        _name: &<Self::Impl as selectors::SelectorImpl>::Identifier,
    ) -> bool {
        false
    }

    fn imported_part(
        &self,
        _name: &<Self::Impl as selectors::SelectorImpl>::Identifier,
    ) -> Option<<Self::Impl as selectors::SelectorImpl>::Identifier> {
        None
    }

    fn is_part(&self, _name: &<Self::Impl as selectors::SelectorImpl>::Identifier) -> bool {
        false
    }

    fn is_empty(&self) -> bool {
        for &child in self.handle.child_ids() {
            match self.handle.doc.node_data(child) {
                Some(NodeData::Element { .. }) => return false,
                Some(NodeData::Text(t)) if !t.is_empty() => return false,
                _ => {}
            }
        }
        true
    }

    fn is_root(&self) -> bool {
        self.handle
            .parent_id()
            .is_some_and(|parent| parent == self.handle.doc.root())
    }

    fn add_element_unique_hashes(&self, filter: &mut BloomFilter) -> bool {
        each_relevant_element_hash(*self, |hash| filter.insert_hash(hash));
        true
    }
}

#[allow(unsafe_code)]
impl<'a> TElement for ElementW<'a> {
    type ConcreteNode = NodeW<'a>;
    type TraversalChildrenIterator = std::vec::IntoIter<NodeW<'a>>;

    fn as_node(&self) -> Self::ConcreteNode {
        self.node()
    }

    fn traversal_children(&self) -> style::dom::LayoutIterator<Self::TraversalChildrenIterator> {
        let children: Vec<NodeW<'a>> = self
            .handle
            .child_ids()
            .iter()
            .filter_map(|&id| node_from_id(self.handle.handles(), id))
            .collect();
        style::dom::LayoutIterator(children.into_iter())
    }

    fn is_html_element(&self) -> bool {
        true
    }

    fn is_mathml_element(&self) -> bool {
        false
    }

    fn is_svg_element(&self) -> bool {
        false
    }

    fn style_attribute(&self) -> Option<ArcBorrow<'_, Locked<PropertyDeclarationBlock>>> {
        self.world()
            .inline_styles
            .get(&self.id())
            .map(|slot| slot.borrow_arc())
    }

    fn animation_rule(
        &self,
        _: &SharedStyleContext<'_>,
    ) -> Option<ServoArc<Locked<PropertyDeclarationBlock>>> {
        None
    }

    fn transition_rule(
        &self,
        _: &SharedStyleContext<'_>,
    ) -> Option<ServoArc<Locked<PropertyDeclarationBlock>>> {
        None
    }

    fn state(&self) -> ElementState {
        ElementState::empty()
    }

    fn has_part_attr(&self) -> bool {
        false
    }

    fn exports_any_part(&self) -> bool {
        false
    }

    fn id(&self) -> Option<&stylo_atoms::Atom> {
        self.world().ids.get(&self.id())
    }

    fn each_class<F>(&self, mut callback: F)
    where
        F: FnMut(&AtomIdent),
    {
        if let Some(classes) = self.world().classes.get(&self.id()) {
            for class in classes {
                callback(class);
            }
        }
    }

    fn each_custom_state<F>(&self, _callback: F)
    where
        F: FnMut(&AtomIdent),
    {
    }

    fn each_attr_name<F>(&self, mut callback: F)
    where
        F: FnMut(&StyloLocalName),
    {
        if let Some(names) = self.world().attr_names.get(&self.id()) {
            for name in names {
                callback(name);
            }
        }
    }

    fn has_dirty_descendants(&self) -> bool {
        false
    }

    fn has_snapshot(&self) -> bool {
        false
    }

    fn handled_snapshot(&self) -> bool {
        true
    }

    /// # Safety
    ///
    /// Flags are not used by this sequential, single-threaded styling pass.
    unsafe fn set_handled_snapshot(&self) {}

    /// # Safety
    ///
    /// Flags are not used by this sequential, single-threaded styling pass.
    unsafe fn set_dirty_descendants(&self) {}

    /// # Safety
    ///
    /// Flags are not used by this sequential, single-threaded styling pass.
    unsafe fn unset_dirty_descendants(&self) {}

    fn store_children_to_process(&self, _n: isize) {}

    fn did_process_child(&self) -> isize {
        0
    }

    /// # Safety
    ///
    /// The wrapper is owned by the per-document style world and only borrowed for the duration
    /// of the single-threaded styling pass.
    unsafe fn ensure_data(&self) -> style::data::ElementDataMut<'_> {
        self.world()
            .element_data
            .get(&self.id())
            .expect("element has data slot")
            .borrow_mut()
    }

    /// # Safety
    ///
    /// The wrapper is owned by the per-document style world and only cleared at teardown.
    unsafe fn clear_data(&self) {}

    fn has_data(&self) -> bool {
        self.world().element_data.contains_key(&self.id())
    }

    fn borrow_data(&self) -> Option<style::data::ElementDataRef<'_>> {
        self.world()
            .element_data
            .get(&self.id())
            .map(|slot| slot.borrow())
    }

    fn mutate_data(&self) -> Option<style::data::ElementDataMut<'_>> {
        self.world()
            .element_data
            .get(&self.id())
            .map(|slot| slot.borrow_mut())
    }

    fn skip_item_display_fixup(&self) -> bool {
        false
    }

    fn may_have_animations(&self) -> bool {
        false
    }

    fn set_may_have_animations(&self) {}

    fn has_animations(&self, _context: &SharedStyleContext<'_>) -> bool {
        false
    }

    fn has_css_animations(
        &self,
        _context: &SharedStyleContext<'_>,
        _pseudo_element: Option<PseudoElement>,
    ) -> bool {
        false
    }

    fn has_css_transitions(
        &self,
        _context: &SharedStyleContext<'_>,
        _pseudo_element: Option<PseudoElement>,
    ) -> bool {
        false
    }

    fn shadow_root(&self) -> Option<<Self::ConcreteNode as TNode>::ConcreteShadowRoot> {
        None
    }

    fn containing_shadow(&self) -> Option<<Self::ConcreteNode as TNode>::ConcreteShadowRoot> {
        None
    }

    fn lang_attr(&self) -> Option<AttrValue> {
        self.handle.attr("lang").map(AttrValue::from)
    }

    fn match_element_lang(&self, override_lang: Option<Option<AttrValue>>, value: &Lang) -> bool {
        let lang: Option<String> = match override_lang {
            Some(Some(v)) => Some(v.as_ref().to_owned()),
            Some(None) => None,
            None => {
                let mut cur = Some(self.node());
                let mut found = None;
                while let Some(node) = cur {
                    if let Some(el) = node.as_element()
                        && let Some(v) = el.handle.attr("lang")
                    {
                        found = Some(v.to_owned());
                        break;
                    }
                    cur = node.parent_node();
                }
                found
            }
        };
        let Some(lang) = lang else {
            return false;
        };
        lang.eq_ignore_ascii_case(value)
            || (lang
                .get(..value.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(value))
                && lang.as_bytes().get(value.len()) == Some(&b'-'))
    }

    fn is_html_document_body_element(&self) -> bool {
        self.handle.tag().eq_ignore_ascii_case("body")
    }

    fn synthesize_presentational_hints_for_legacy_attributes<'b, V>(&self, _hints: &mut V)
    where
        V: selectors::sink::Push<style::applicable_declarations::ApplicableDeclarationBlock<'b>>,
        Self: 'b,
    {
    }

    fn local_name(&self) -> &<StyloSelectorImpl as selectors::SelectorImpl>::BorrowedLocalName {
        &self.handle.local().0
    }

    fn namespace(&self) -> &<StyloSelectorImpl as selectors::SelectorImpl>::BorrowedNamespaceUrl {
        &self
            .world()
            .namespaces
            .get(&self.id())
            .expect("element has namespace")
            .0
    }

    fn query_container_size(
        &self,
        _display: &Display,
    ) -> euclid::default::Size2D<Option<app_units::Au>> {
        Default::default()
    }

    fn has_selector_flags(&self, flags: ElementSelectorFlags) -> bool {
        self.world()
            .selector_flags
            .borrow()
            .get(&self.id())
            .is_some_and(|stored| stored.contains(flags))
    }

    fn relative_selector_search_direction(&self) -> ElementSelectorFlags {
        ElementSelectorFlags::empty()
    }

    fn get_attr(&self, attr: &StyloLocalName, namespace: &StyloNamespace) -> Option<String> {
        if !AsRef::<str>::as_ref(&namespace.0).is_empty() {
            return None;
        }
        let name: &str = AsRef::<str>::as_ref(&attr.0);
        self.handle.attr(name).map(ToOwned::to_owned)
    }
}

// ---------------------------------------------------------------------------
// Stylist construction and style resolution
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct SextantFontMetrics;

impl FontMetricsProvider for SextantFontMetrics {
    fn query_font_metrics(
        &self,
        _vertical: bool,
        _font: &Font,
        _base_size: style::values::computed::CSSPixelLength,
        _flags: style::values::specified::font::QueryFontMetricsFlags,
    ) -> FontMetrics {
        FontMetrics::default()
    }

    fn base_size_for_generic(
        &self,
        _generic: style::values::computed::font::GenericFontFamily,
    ) -> Length {
        Length::new(16.0)
    }
}

struct NoPainters;

impl RegisteredSpeculativePainters for NoPainters {
    fn get(&self, _name: &Atom) -> Option<&dyn style::context::RegisteredSpeculativePainter> {
        None
    }
}

fn initial_font() -> Font {
    Font {
        _moz_min_font_size_ratio: longhands::_moz_min_font_size_ratio::get_initial_value(),
        _x_lang: longhands::_x_lang::get_initial_value(),
        _x_text_scale: longhands::_x_text_scale::get_initial_value(),
        font_family: longhands::font_family::get_initial_value(),
        font_feature_settings: longhands::font_feature_settings::get_initial_value(),
        font_language_override: longhands::font_language_override::get_initial_value(),
        font_size: longhands::font_size::get_initial_value(),
        font_size_adjust: longhands::font_size_adjust::get_initial_value(),
        font_width: longhands::font_width::get_initial_value(),
        font_style: longhands::font_style::get_initial_value(),
        font_synthesis_position: longhands::font_synthesis_position::get_initial_value(),
        font_synthesis_small_caps: longhands::font_synthesis_small_caps::get_initial_value(),
        font_synthesis_style: longhands::font_synthesis_style::get_initial_value(),
        font_synthesis_weight: longhands::font_synthesis_weight::get_initial_value(),
        font_variant_alternates: longhands::font_variant_alternates::get_initial_value(),
        font_variant_east_asian: longhands::font_variant_east_asian::get_initial_value(),
        font_variant_ligatures: longhands::font_variant_ligatures::get_initial_value(),
        font_variant_numeric: longhands::font_variant_numeric::get_initial_value(),
        font_variation_settings: longhands::font_variation_settings::get_initial_value(),
        font_weight: longhands::font_weight::get_initial_value(),
        line_height: longhands::line_height::get_initial_value(),
        math_depth: longhands::math_depth::get_initial_value(),
        font_variant_caps: longhands::font_variant_caps::get_initial_value(),
        font_kerning: longhands::font_kerning::get_initial_value(),
        font_variant_emoji: longhands::font_variant_emoji::get_initial_value(),
        font_variant_position: longhands::font_variant_position::get_initial_value(),
        font_optical_sizing: longhands::font_optical_sizing::get_initial_value(),
        math_style: longhands::math_style::get_initial_value(),
        hash: 0,
    }
}

fn build_device(quirks: QuirksMode, viewport: [f32; 2]) -> Device {
    let default_values = ComputedValues::initial_values_with_font_override(initial_font());
    let media_data = MediaData {
        media_type: MediaType::screen(),
        viewport_size: euclid::Size2D::new(viewport[0], viewport[1]),
        device_size: euclid::Size2D::new(viewport[0], viewport[1]),
        device_pixel_ratio: euclid::Scale::new(1.0),
        quirks_mode: quirks,
        prefers_color_scheme: PrefersColorScheme::Light,
        prefers_contrast: PrefersContrast::NoPreference,
        prefers_reduced_motion: PrefersReducedMotion::NoPreference,
        prefers_reduced_transparency: PrefersReducedTransparency::NoPreference,
        primary_pointer_capabilities: PointerCapabilities::default(),
        all_pointer_capabilities: PointerCapabilities::default(),
    };
    Device::new(
        default_values,
        Box::new(SextantFontMetrics),
        "".into(),
        (0, 0),
        media_data,
    )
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

fn abs_color_to_rgba(color: &style::color::AbsoluteColor) -> [u8; 4] {
    let srgb = color.into_srgb_legacy();
    let comps = srgb.raw_components();
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        to_u8(comps[0]),
        to_u8(comps[1]),
        to_u8(comps[2]),
        to_u8(comps[3]),
    ]
}

fn computed_color_to_rgba(color: &ComputedColor, inherited: [u8; 4]) -> Option<[u8; 4]> {
    match color {
        GenericColor::Absolute(abs) => Some(abs_color_to_rgba(abs)),
        GenericColor::CurrentColor => Some(inherited),
        _ => None,
    }
}

fn margin_to_px(value: &Margin, basis: f32) -> f32 {
    match value {
        GenericMargin::LengthPercentage(lp) => resolve_lp(lp, basis),
        GenericMargin::AnchorContainingCalcFunction(lp) => resolve_lp(lp, basis),
        _ => 0.0,
    }
}

fn padding_to_px(value: &NonNegativeLengthPercentage, basis: f32) -> f32 {
    resolve_lp(&value.0, basis)
}

fn size_to_px(value: &Size, basis: f32) -> Option<f32> {
    match value {
        GenericSize::LengthPercentage(nlp) => Some(resolve_lp(&nlp.0, basis).max(0.0)),
        GenericSize::FitContentFunction(nlp) | GenericSize::AnchorContainingCalcFunction(nlp) => {
            Some(resolve_lp(&nlp.0, basis).max(0.0))
        }
        _ => None,
    }
}

fn inset_to_px(value: &Inset, basis: f32) -> Option<f32> {
    match value {
        Inset::LengthPercentage(lp) => Some(resolve_lp(lp, basis)),
        Inset::AnchorContainingCalcFunction(lp) => Some(resolve_lp(lp, basis)),
        _ => None,
    }
}

fn gap_to_px(
    value: &style::values::computed::length::NonNegativeLengthPercentageOrNormal,
    basis: f32,
) -> f32 {
    match value {
        GenericLengthPercentageOrNormal::LengthPercentage(nlp) => resolve_lp(&nlp.0, basis),
        GenericLengthPercentageOrNormal::Normal => 0.0,
    }
}

fn border_side_width(style_none: bool, width: &BorderSideWidth) -> f32 {
    if style_none {
        0.0
    } else {
        width.0.to_f32_px().max(0.0)
    }
}

fn display_mode(display: &Display) -> DisplayMode {
    use style::values::specified::box_::{DisplayInside, DisplayOutside};
    if *display == Display::None {
        return DisplayMode::None;
    }
    if *display == Display::Contents {
        return DisplayMode::Block;
    }
    match display.inside() {
        DisplayInside::Flex => return DisplayMode::Flex,
        DisplayInside::Grid => return DisplayMode::Grid,
        DisplayInside::Table => return DisplayMode::Table,
        DisplayInside::TableRow => return DisplayMode::TableRow,
        DisplayInside::TableCell => return DisplayMode::TableCell,
        DisplayInside::TableRowGroup
        | DisplayInside::TableHeaderGroup
        | DisplayInside::TableFooterGroup => return DisplayMode::TableRowGroup,
        DisplayInside::TableColumnGroup => return DisplayMode::TableColumnGroup,
        DisplayInside::TableColumn => return DisplayMode::TableColumn,
        _ => {}
    }
    if *display == Display::TableCaption {
        return DisplayMode::TableCaption;
    }
    match display.outside() {
        DisplayOutside::Inline => match display.inside() {
            DisplayInside::Flow => DisplayMode::Inline,
            _ => DisplayMode::InlineBlock,
        },
        _ => DisplayMode::Block,
    }
}

fn convert_style(
    values: &ComputedValues,
    _parent: &ComputedStyle,
    viewport: [f32; 2],
) -> ComputedStyle {
    let w = viewport[0];
    let h = viewport[1];
    let box_style = values.get_box();
    let position_style = values.get_position();
    let margin = values.get_margin();
    let padding = values.get_padding();
    let border = values.get_border();
    let background = values.get_background();
    let font = values.get_font();

    let display = display_mode(box_style.get_display());
    let position = match *box_style.get_position() {
        PositionProperty::Static => PositionMode::Static,
        PositionProperty::Relative | PositionProperty::Sticky => PositionMode::Relative,
        PositionProperty::Absolute => PositionMode::Absolute,
        PositionProperty::Fixed => PositionMode::Fixed,
    };
    let float = match *box_style.get_float() {
        Float::Left | Float::InlineStart => FloatMode::Left,
        Float::Right | Float::InlineEnd => FloatMode::Right,
        Float::None => FloatMode::None,
    };
    let clear = match *box_style.get_clear() {
        Clear::Left | Clear::InlineStart => ClearMode::Left,
        Clear::Right | Clear::InlineEnd => ClearMode::Right,
        Clear::Both => ClearMode::Both,
        Clear::None => ClearMode::None,
    };
    let flex_direction = match *position_style.get_flex_direction() {
        FlexDirection::Row => TaffyFlexDirection::Row,
        FlexDirection::RowReverse => TaffyFlexDirection::RowReverse,
        FlexDirection::Column => TaffyFlexDirection::Column,
        FlexDirection::ColumnReverse => TaffyFlexDirection::ColumnReverse,
    };

    let direction = match *values.get_inherited_box().get_direction() {
        DirectionProperty::Rtl => DirectionMode::Rtl,
        DirectionProperty::Ltr => DirectionMode::Ltr,
    };

    let color = abs_color_to_rgba(values.get_inherited_text().get_color());
    let font_size = font.font_size.computed_size().px();
    let font_bold = font.font_weight.is_bold();

    fn map_border_style(s: style::values::specified::BorderStyle) -> BorderStyleMode {
        use style::values::specified::BorderStyle;
        match s {
            BorderStyle::Hidden => BorderStyleMode::Hidden,
            BorderStyle::None => BorderStyleMode::None,
            BorderStyle::Inset => BorderStyleMode::Inset,
            BorderStyle::Groove => BorderStyleMode::Groove,
            BorderStyle::Outset => BorderStyleMode::Outset,
            BorderStyle::Ridge => BorderStyleMode::Ridge,
            BorderStyle::Dotted => BorderStyleMode::Dotted,
            BorderStyle::Dashed => BorderStyleMode::Dashed,
            BorderStyle::Solid => BorderStyleMode::Solid,
            BorderStyle::Double => BorderStyleMode::Double,
        }
    }
    let border_styles = [
        map_border_style(*border.get_border_top_style()),
        map_border_style(*border.get_border_right_style()),
        map_border_style(*border.get_border_bottom_style()),
        map_border_style(*border.get_border_left_style()),
    ];
    let border_top_none = border.get_border_top_style().none_or_hidden();
    let border_right_none = border.get_border_right_style().none_or_hidden();
    let border_bottom_none = border.get_border_bottom_style().none_or_hidden();
    let border_left_none = border.get_border_left_style().none_or_hidden();

    let overflow_x = match box_style.slow_clone_overflow_x() {
        style::values::computed::Overflow::Hidden => OverflowMode::Hidden,
        style::values::computed::Overflow::Clip => OverflowMode::Clip,
        style::values::computed::Overflow::Scroll => OverflowMode::Scroll,
        style::values::computed::Overflow::Auto => OverflowMode::Auto,
        style::values::computed::Overflow::Visible => OverflowMode::Visible,
    };
    let overflow_y = match box_style.slow_clone_overflow_y() {
        style::values::computed::Overflow::Hidden => OverflowMode::Hidden,
        style::values::computed::Overflow::Clip => OverflowMode::Clip,
        style::values::computed::Overflow::Scroll => OverflowMode::Scroll,
        style::values::computed::Overflow::Auto => OverflowMode::Auto,
        style::values::computed::Overflow::Visible => OverflowMode::Visible,
    };
    let background_clip = match background.background_clip.0.first() {
        Some(style::values::computed::background::BackgroundClip::PaddingBox) => {
            BackgroundClipMode::PaddingBox
        }
        Some(style::values::computed::background::BackgroundClip::ContentBox) => {
            BackgroundClipMode::ContentBox
        }
        _ => BackgroundClipMode::BorderBox,
    };
    let bg = computed_color_to_rgba(background.get_background_color(), color);
    let border_collapse = match *values.get_border_collapse() {
        style::values::computed::BorderCollapse::Collapse => BorderCollapseMode::Collapse,
        style::values::computed::BorderCollapse::Separate => BorderCollapseMode::Separate,
    };
    let caption_side = match *values.get_caption_side() {
        style::values::computed::table::CaptionSide::Bottom => CaptionSideMode::Bottom,
        style::values::computed::table::CaptionSide::Top => CaptionSideMode::Top,
    };
    let border_spacing = {
        let bs = values.get_border_spacing();
        [bs.0.width.px(), bs.0.height.px()]
    };
    let border_colors = [
        computed_color_to_rgba(border.get_border_top_color(), color).unwrap_or([0, 0, 0, 255]),
        computed_color_to_rgba(border.get_border_right_color(), color).unwrap_or([0, 0, 0, 255]),
        computed_color_to_rgba(border.get_border_bottom_color(), color).unwrap_or([0, 0, 0, 255]),
        computed_color_to_rgba(border.get_border_left_color(), color).unwrap_or([0, 0, 0, 255]),
    ];
    let border_color = border_colors[0];

    let grid_template_columns = convert_grid_tracks(position_style.get_grid_template_columns());
    let grid_template_rows = convert_grid_tracks(position_style.get_grid_template_rows());
    ComputedStyle {
        display,
        position,
        float,
        clear,
        flex_direction,
        direction,
        width: size_to_px(position_style.get_width(), w),
        height: size_to_px(position_style.get_height(), h),
        inset: [
            inset_to_px(position_style.get_top(), h),
            inset_to_px(position_style.get_right(), w),
            inset_to_px(position_style.get_bottom(), h),
            inset_to_px(position_style.get_left(), w),
        ],
        margin: [
            margin_to_px(margin.get_margin_top(), w),
            margin_to_px(margin.get_margin_right(), w),
            margin_to_px(margin.get_margin_bottom(), w),
            margin_to_px(margin.get_margin_left(), w),
        ],
        padding: [
            padding_to_px(padding.get_padding_top(), w),
            padding_to_px(padding.get_padding_right(), w),
            padding_to_px(padding.get_padding_bottom(), w),
            padding_to_px(padding.get_padding_left(), w),
        ],
        gap: [
            gap_to_px(position_style.get_column_gap(), w),
            gap_to_px(position_style.get_row_gap(), h),
        ],
        grid_template_columns,
        grid_template_rows,
        border_collapse,
        caption_side,
        border_spacing,
        border_width: [
            border_side_width(border_top_none, border.get_border_top_width()),
            border_side_width(border_right_none, border.get_border_right_width()),
            border_side_width(border_bottom_none, border.get_border_bottom_width()),
            border_side_width(border_left_none, border.get_border_left_width()),
        ],
        border_color,
        border_colors,
        border_styles,
        overflow_x,
        overflow_y,
        background_clip,
        background: bg.filter(|c| c[3] > 0),
        color,
        font_size,
        font_bold,
    }
}

fn convert_grid_track_breadth(breadth: &style::values::computed::TrackBreadth) -> GridTrack {
    use style::values::generics::grid::GenericTrackBreadth;
    match breadth {
        GenericTrackBreadth::Breadth(lp) => {
            if let Some(len) = lp.to_length() {
                GridTrack::Px(len.px())
            } else if let Some(pct) = lp.to_percentage() {
                GridTrack::Percent(pct.0)
            } else {
                GridTrack::Auto
            }
        }
        GenericTrackBreadth::Flex(flex) => GridTrack::Fr(flex.0.max(0.0)),
        GenericTrackBreadth::Auto
        | GenericTrackBreadth::MinContent
        | GenericTrackBreadth::MaxContent => GridTrack::Auto,
    }
}

fn convert_grid_track_size(size: &style::values::computed::TrackSize) -> GridTrack {
    use style::values::generics::grid::GenericTrackSize;
    match size {
        GenericTrackSize::Breadth(b) => convert_grid_track_breadth(b),
        GenericTrackSize::Minmax(_, max) => convert_grid_track_breadth(max),
        GenericTrackSize::FitContent(b) => convert_grid_track_breadth(b),
    }
}

fn convert_grid_tracks(comp: &style::values::computed::GridTemplateComponent) -> Vec<GridTrack> {
    use style::values::generics::grid::{
        GenericGridTemplateComponent, GenericTrackListValue, RepeatCount,
    };
    const MAX_GRID_TRACKS: usize = 128;
    let mut out = Vec::new();
    if let GenericGridTemplateComponent::TrackList(list) = comp {
        for value in list.values.iter() {
            if out.len() >= MAX_GRID_TRACKS {
                break;
            }
            match value {
                GenericTrackListValue::TrackSize(size) => {
                    out.push(convert_grid_track_size(size));
                }
                GenericTrackListValue::TrackRepeat(repeat) => {
                    if let RepeatCount::Number(n) = repeat.count {
                        let count = usize::try_from(n).unwrap_or(0).min(64);
                        'outer: for _ in 0..count {
                            for size in repeat.track_sizes.iter() {
                                if out.len() >= MAX_GRID_TRACKS {
                                    break 'outer;
                                }
                                out.push(convert_grid_track_size(size));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

fn lp_auto_to_px(value: &GenericLengthPercentageOrAuto<LengthPercentage>, basis: f32) -> f32 {
    match value {
        GenericLengthPercentageOrAuto::LengthPercentage(lp) => resolve_lp(lp, basis),
        GenericLengthPercentageOrAuto::Auto => 0.0,
    }
}

fn resolve_lp(lp: &LengthPercentage, basis: f32) -> f32 {
    lp.resolve(Length::new(basis)).px()
}

#[allow(dead_code)]
fn _keep_lp_auto_used() {
    let _ = lp_auto_to_px;
}

fn resolve_children<'a, 'ctx>(
    world: &'a StyleWorld,
    handles: &'a [Box<NodeHandle<'a>>],
    ctx: &mut StyleContext<'ctx, ElementW<'a>>,
    parent_id: NodeId,
    parent_cv: Option<&ServoArc<ComputedValues>>,
    parent_computed: &ComputedStyle,
    out: &mut HashMap<NodeId, ComputedStyle>,
) {
    let Some(parent) = node_from_id(handles, parent_id) else {
        return;
    };
    let children: Vec<NodeId> = parent.handle.child_ids().to_vec();
    for child_id in children {
        let Some(node) = node_from_id(handles, child_id) else {
            continue;
        };
        match node.handle.doc.node_data(child_id) {
            Some(NodeData::Element { .. }) => {
                let element = ElementW {
                    handle: node.handle,
                };
                ctx.thread_local.current_dom_depth = element.as_node().depth();
                ctx.thread_local.bloom_filter.rebuild(element);
                let parent_style = parent_cv.map(|a| &**a);
                let resolved = StyleResolverForElement::new(
                    element,
                    ctx,
                    RuleInclusion::All,
                    PseudoElementResolution::IfApplicable,
                )
                .resolve_primary_style(parent_style, parent_style);
                let style = resolved.style.0;
                {
                    let data_slot = world
                        .element_data
                        .get(&child_id)
                        .expect("element data slot exists");
                    let mut data = data_slot.borrow_mut();
                    data.styles = ElementStyles {
                        primary: Some(style.clone()),
                        pseudos: Default::default(),
                    };
                }
                let computed = convert_style(&style, parent_computed, world.viewport);
                out.insert(child_id, computed.clone());
                resolve_children(world, handles, ctx, child_id, Some(&style), &computed, out);
            }
            Some(NodeData::Text(_)) => {
                let mut inherited = parent_computed.clone();
                inherited.display = DisplayMode::Inline;
                out.insert(child_id, inherited);
            }
            _ => {
                out.insert(child_id, parent_computed.clone());
            }
        }
    }
}

/// Runs Stylo stylesheet parsing, selector matching, and the cascade over `doc`.
#[must_use]
pub fn style_document(doc: &ParsedDocument) -> StyledDocument {
    style_document_with_viewport(doc, 800.0, 600.0)
}

/// Runs Stylo stylesheet parsing, selector matching, and the cascade with a viewport used to
/// resolve viewport-relative and percentage lengths.
#[must_use]
pub fn style_document_with_viewport(
    doc: &ParsedDocument,
    viewport_width: f32,
    viewport_height: f32,
) -> StyledDocument {
    let world = StyleWorld::new(doc, viewport_width, viewport_height);
    let quirks = match doc.quirks_mode() {
        html5ever::tree_builder::QuirksMode::Quirks => QuirksMode::Quirks,
        html5ever::tree_builder::QuirksMode::LimitedQuirks => QuirksMode::LimitedQuirks,
        html5ever::tree_builder::QuirksMode::NoQuirks => QuirksMode::NoQuirks,
    };
    let device = build_device(quirks, world.viewport);
    let mut stylist = Stylist::new(device, quirks);

    let url = ServoArc::new(
        "about:blank"
            .parse::<url::Url>()
            .expect("static valid URL for Stylo stylesheet"),
    );
    let media = ServoArc::new(world.shared_lock.wrap(MediaList::empty()));

    let make_sheet = |css: &str, origin: Origin| {
        let sheet = Stylesheet::from_str(
            css,
            UrlExtraData(url.clone()),
            origin,
            media.clone(),
            world.shared_lock.clone(),
            None,
            None,
            quirks,
            AllowImportRules::No,
        );
        DocumentStyleSheet(ServoArc::new(sheet))
    };

    let guard: SharedRwLockReadGuard<'_> = world.shared_lock.read();
    let guards = StylesheetGuards::same(&guard);
    stylist.append_stylesheet(make_sheet(UA_CSS, Origin::UserAgent), &guard);
    let mut author_sheets = Vec::new();
    collect_style_text(doc, doc.root(), &mut author_sheets);
    for css in &author_sheets {
        stylist.append_stylesheet(make_sheet(css, Origin::Author), &guard);
    }
    stylist.flush(&guards);

    let stylo_rule_count = stylist.num_selectors();

    // Build one handle per DOM slot, then give every handle a view of the whole handle slice.
    let mut ids_by_index: Vec<NodeId> = Vec::new();
    for (id, _) in doc.all_nodes() {
        let idx = id.index as usize;
        if ids_by_index.len() <= idx {
            ids_by_index.resize(
                idx + 1,
                NodeId {
                    index: 0,
                    generation: 0,
                },
            );
        }
        ids_by_index[idx] = id;
    }
    let root_id = doc.root();
    let root_idx = root_id.index as usize;
    if ids_by_index.len() <= root_idx {
        ids_by_index.resize(
            root_idx + 1,
            NodeId {
                index: 0,
                generation: 0,
            },
        );
    }
    ids_by_index[root_idx] = root_id;

    let mut handles_vec: Vec<Box<NodeHandle<'_>>> = Vec::with_capacity(ids_by_index.len());
    for (idx, id) in ids_by_index.into_iter().enumerate() {
        debug_assert_eq!(idx as u32, id.index);
        handles_vec.push(Box::new(NodeHandle {
            doc,
            world: &world,
            id,
            handles: RefCell::new(&[]),
        }));
    }
    let handles_slice: &[Box<NodeHandle<'_>>] = &handles_vec;
    for handle in &handles_vec {
        *handle.handles.borrow_mut() = handles_slice;
    }

    let snapshot_map = SnapshotMap::new();
    let painters = NoPainters;
    let shared = SharedStyleContext {
        stylist: &stylist,
        visited_styles_enabled: false,
        options: StyleSystemOptions {
            disable_style_sharing_cache: true,
            ..StyleSystemOptions::default()
        },
        guards,
        current_time_for_animations: 0.0,
        traversal_flags: TraversalFlags::empty(),
        snapshot_map: &snapshot_map,
        animations: DocumentAnimationSet::default(),
        registered_speculative_painters: &painters,
    };
    let mut thread_local: ThreadLocalStyleContext<ElementW<'_>> = ThreadLocalStyleContext::new();
    let mut ctx = StyleContext {
        shared: &shared,
        thread_local: &mut thread_local,
    };

    let mut styles = HashMap::new();
    let root_default = ComputedStyle::default();
    styles.insert(root_id, root_default.clone());
    resolve_children(
        &world,
        handles_slice,
        &mut ctx,
        root_id,
        None,
        &root_default,
        &mut styles,
    );

    StyledDocument {
        styles,
        stylo_rule_count,
    }
}
