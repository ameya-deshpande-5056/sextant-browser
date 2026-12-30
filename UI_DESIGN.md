# Sextant UI and UX design brief

You are the product designer and UI engineer for Sextant, a lightweight browser people use all day. Aim for the finish of a mature product: calm, precise and fast. The web page is the content; the interface stays out of its way.

## Principles

1. Familiar first. Follow established browser behaviour, shortcuts and placement. Invent only where it solves a real problem.
2. Density with clarity. Compact controls, consistent spacing, no oversized padding.
3. Instant feedback. Input responds within 100 ms. Loading never blocks the interface.
4. Native manners. Respect each platform's window controls, menus, shortcuts, scrolling, fonts, theme and text input.
5. Quiet hierarchy. Use spacing and tone before borders, shadows or colour.
6. Trust is visible. Site security, permissions, downloads and extension access are clear and truthful.

## Avoid

- Gradients, glows, glass effects and decorative animation
- Emoji as icons, or icons from mixed sets
- Large rounded cards around everything, or pill shapes everywhere
- The toolkit's default theme
- Marketing copy, exclamation marks and developer jargon
- Controls that do nothing, placeholder data or "coming soon" items

## Design system (build this first)

Define tokens for colour, type, spacing (4 px grid), radius, elevation, icon size and motion. No hard-coded values in components. Provide light, dark and high-contrast themes, one accent colour, the system UI font and one icon set with a compatible license. Motion lasts 100–200 ms, shows what changed and respects reduced motion.

Every component needs default, hover, pressed, focused, disabled, loading and error states where relevant.

## Screens

- Desktop: tab strip, toolbar, address bar with suggestions, menus, new tab page, downloads, history, bookmarks, settings, extensions, permission prompts, find in page, error pages
- Phone: design separately, not as a shrunk desktop. Put main controls within thumb reach, use a tab overview, and respect safe areas and the system back gesture.

## Hard cases

Design for 1 and 100 tabs, very long titles and URLs, narrow windows, 200% scaling, right-to-left text, offline, certificate errors, crashed tabs and unloaded tabs.

## Accessibility

Full keyboard use, visible focus, screen reader labels through AccessKit, text contrast of at least 4.5:1, touch targets of at least 44 pt on iOS and 48 dp on Android. Never rely on colour alone.

## Process

1. Study how Firefox, Safari, Chrome and Edge handle each flow. Learn from them; copy no assets or branding.
2. Make tokens and mockups of the main window in three states. Have a separate reviewer score two or three options against this brief, pick the best and record why. Do not wait for approval: add the screenshots to `NEEDS_HUMAN.md` as optional feedback and continue.
3. Build a component gallery, then the screens. Keep visual choices in tokens so my later feedback is cheap to apply.

This brief follows `AUTONOMY.md`, including its milestone order and permission rules. It adds no new approval gates. If UI work is blocked, record why and continue other unblocked work.
4. Take screenshots of real builds in both themes and several sizes. Have a separate reviewer check them against this brief.
5. Add screenshot tests for approved screens.

Performance and memory budgets still apply. If egui cannot meet this brief (text input, accessibility, native feel or idle power use), show evidence and propose an alternative.