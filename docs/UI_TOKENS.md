# Sextant UI Design Tokens (`docs/UI_TOKENS.md`)

Derived from [UI_DESIGN.md](../UI_DESIGN.md). No hard-coded values should appear in UI components once browser chrome is built. All text/surface pairs target **≥ 4.5:1 WCAG contrast** (and high-contrast targets **≥ 7:1**).

## 1. Spacing Grid (4 px base)
| Token | Value | Use |
|---|---|---|
| `space.0` | `0 px` | None |
| `space.1` | `4 px` | Icon-to-label gap, tight padding |
| `space.2` | `8 px` | Control padding, toolbar gap |
| `space.3` | `12 px` | Panel padding, tab inner padding |
| `space.4` | `16 px` | Dialog/section gap |
| `space.6` | `24 px` | Empty-state/page gutter |
| `space.8` | `32 px` | Major section separation |

## 2. Radius & Elevation
| Token | Value | Use |
|---|---|---|
| `radius.none` | `0 px` | Page viewport |
| `radius.sm` | `4 px` | Buttons, inputs, focus ring |
| `radius.md` | `6 px` | Popovers, menus, dialogs |
| `elevation.0` | `none` | Flat surfaces (toolbar, tab strip) |
| `elevation.1` | `0 1px 2px rgba(0,0,0,0.12)` | Menus, autocomplete dropdown |
| `elevation.2` | `0 4px 12px rgba(0,0,0,0.18)` | Permission prompts, modals |

## 3. Typography (system UI font)
| Token | Size | Line height | Weight | Use |
|---|---|---|---|---|
| `type.caption` | `12 px` | `16 px` | `400` | Status hints, timestamps |
| `type.ui` | `13 px` | `18 px` | `400` | Tabs, address bar, menus |
| `type.uiStrong` | `13 px` | `18 px` | `600` | Active tab, dialog buttons |
| `type.heading` | `16 px` | `22 px` | `600` | Settings/panel titles |
| `type.pageTitle` | `22 px` | `28 px` | `600` | New tab / error pages |
| `type.mono` | `12 px` | `16 px` | `400` | URLs (optional), devtools |

## 4. Icon Size & Touch Targets
| Token | Size | Use |
|---|---|---|
| `icon.sm` | `16 px` | Toolbar buttons, tab close, lock indicator |
| `icon.md` | `20 px` | Menus, mobile controls |
| `target.desktop` | `28 px` min | Desktop toolbar/tab controls |
| `target.ios` | `44 pt` min | iOS touch targets |
| `target.android` | `48 dp` min | Android touch targets |

## 5. Motion (respects `prefers-reduced-motion`)
| Token | Duration | Easing | Use |
|---|---|---|---|
| `motion.fast` | `100 ms` | `ease-out` | Hover, press, focus ring |
| `motion.normal` | `160 ms` | `ease-out` | Menu/tab open & close |
| `motion.reduced` | `0 ms` | linear | When OS reduced-motion is enabled |

## 6. Themes (one accent colour: restrained cobalt `#1d4ed8` / `#60a5fa`)

| Token | Light | Dark | High-Contrast |
|---|---|---|---|
| `bg.chrome` | `#f1f5f9` | `#0f172a` | `#000000` |
| `bg.surface` | `#ffffff` | `#1e293b` | `#000000` |
| `bg.surfaceHover` | `#e2e8f0` | `#334155` | `#1f2937` |
| `bg.surfaceActive` | `#cbd5e1` | `#475569` | `#374151` |
| `border.subtle` | `#cbd5e1` | `#334155` | `#ffffff` |
| `border.strong` | `#64748b` | `#94a3b8` | `#ffffff` |
| `text.primary` | `#0f172a` | `#f8fafc` | `#ffffff` |
| `text.secondary` | `#475569` | `#cbd5e1` | `#f3f4f6` |
| `text.disabled` | `#64748b` | `#94a3b8` | `#9ca3af` |
| `accent.primary` | `#1d4ed8` | `#60a5fa` | `#ffff00` |
| `accent.onPrimary` | `#ffffff` | `#0f172a` | `#000000` |
| `focus.ring` | `#1d4ed8` | `#93c5fd` | `#ffff00` |
| `status.danger` | `#b91c1c` | `#f87171` | `#ff5555` |
| `status.success` | `#047857` | `#34d399` | `#4ade80` |
| `status.warning` | `#b45309` | `#fbbf24` | `#ffff00` |

## 7. Component State Matrix
Every interactive component defines: `default`, `hover`, `pressed`, `focused`, `disabled`, `loading`, and `error` (where relevant). State is never conveyed by colour alone (pair with icon, underline, border weight, or label).

## 8. Hard Cases Covered by Tokens
- 1 to 100 tabs (tab strip scrolls/collapses; title truncates with ellipsis + tooltip).
- Long URLs & RTL text (address bar preserves domain visibility, supports bidi isolation).
- Narrow windows & 200% scaling (all sizes scale linearly from `4 px` grid).
- Offline, certificate error, crashed tab, and unloaded tab states use dedicated non-colour-only indicators.
