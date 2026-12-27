# RabenFolio Branding Assets

- **Official Identity (Locked 2026-12-25)**: **曜石折纸渡鸦 · 黑曜晶体棱光（Obsidian Crystal Origami Raven）**
- **Design Rationale**: Multi-layered dark volcanic-glass folded paper facets form a right-facing soaring raven whose raised wing consists of **three stepped folded sheets** (symbolizing `Doc .md`, `Sheet .csv`, and `Deck .html`), with restrained violet → indigo → ice-blue optical refraction leaking cleanly from inside the creases (benchmarked against Obsidian / Linear / Raycast).

## Directory Layout

### `master/` — Locked Master Render
- `rabenfolio-obsidian-crystal-master.jpg` — Official 1024×1024 high-resolution master render.

### `icons/` — Production Desktop & Web Icons (Transparent Corners)
- `icon-1024.png` — Full-bleed 1024×1024 RGBA squircle master (superellipse alpha mask, clean transparent corners).
- `icon-macos-1024.png` — macOS HIG-padded 1024×1024 RGBA icon (`824×824` squircle centered with subtle Dock drop shadow).
- `icon-512.png`, `icon-256.png`, `icon-128.png`, `icon-64.png`, `icon-32.png`, `icon-16.png` — Standard PNG sizes.
- `icon.ico` — Windows multi-resolution icon (`16`, `32`, `48`, `64`, `128`, `256`).
- `icon.icns` — macOS multi-resolution icon bundle generated from `icon-macos-1024.png`.

### `svg/` — Clean Hand-Crafted Vector Assets
- `logo-mark.svg` — Full-color Obsidian Crystal geometric vector mark with dark obsidian squircle tile (`512×512`).
- `logo-glyph.svg` — Full-color Obsidian Crystal raven emblem on a **transparent background** (no squircle tile, `512×512`) for dark splash screens, hero headers, and cover templates.
- `logo-mono.svg` — Single-color (`currentColor`) negative-space silhouette for 16px tray icons, CLI docs, and PDF colophons.
- `wordmark-dark.svg` — Horizontal lockup for dark backgrounds (`Raben` Bold `#EDEBE6` + `Folio` Regular `#A6A8B1`, typography converted to closed `<path>` outlines for zero local font dependency).
- `wordmark-light.svg` — Horizontal lockup for light backgrounds (`Raben` Bold `#162638` + `Folio` Regular `#5A6775`, typography converted to closed `<path>` outlines for zero local font dependency).

### `concepts/` — Archived Early Explorations
- `raben-black-thangka-concept.jpg` — Early Black Thangka gold-foil concept.
- `raben-crimson-seal-concept.jpg` — Early Monastic Crimson seal concept.

## Color Relationship with UI Themes
- The violet → indigo → ice-blue refraction is **brand identity color** used only in the logo, splash screen, and marketing materials. It is **not** an interface color.
- The 8 UI themes (`assets/themes/tokens.json`, documented in [`../../docs/design-system.md`](../../docs/design-system.md#theme-tokens)) are **functional interface colors**. The logo never recolors per theme; monochrome contexts always use `svg/logo-mono.svg` with `currentColor`.
- Official pairing: the cool crystal refraction of the logo complements the warm gilded accent (`#D4A24C`) of the default dark theme `black-thangka`.

## Small-Size Rendering
- `svg/logo-mark.svg` relies on subtle gradients and fine facets meant for `≥ 48px`. Inline UI / monochrome contexts at `16–32px` use `svg/logo-mono.svg`.
- `icons/icon-16.png` and `icons/icon-32.png` (and the corresponding `16/32` slots inside `icons/icon.ico` and `icp4/icp5/ic11` inside `icons/icon.icns`) use a dedicated high-contrast simplified 3-wing-facet render with boosted facet luminance, crisp rim border, and thickened crystal crease lines so the raven silhouette remains legible on both dark and light OS taskbars/tabs.

## Usage Rules & SVG `<defs>` Namespace Isolation
- **Desktop Dock / Taskbar / Tauri Bundle**: Use `icons/icon.icns` (macOS), `icons/icon.ico` (Windows), and `icons/icon-512.png` / `icon-256.png` / `icon-32.png` / `icon-16.png` (Linux `hicolor`).
- **Dark Splash / Frameless Hero Covers**: Use `svg/logo-glyph.svg` when floating directly on dark surfaces without a tile box.
- **Menu Bar Tray / Favicon / CLI / Print Watermarks**: Use `svg/logo-mono.svg` with `currentColor` (zero gradients/blur filters).
- **Website Header / Docs / Deck Covers**: Pair `svg/wordmark-dark.svg` or `svg/wordmark-light.svg` to match surface polarity; maintain at least `0.25×` icon-width clear space around the emblem.
- **Global Naming Invariant**: The product name is uniformly **`RabenFolio`** across all languages and locales; never create or display translated per-language product names.
- **SVG `<defs>` ID Isolation**: Every vector file under `svg/` uses file-scoped `<defs>` prefixes (`rfMark-*`, `rfGlyph-*`, `wmDark*`, `wmLight*`) so multiple brand SVGs can be safely inlined into the same React/HTML DOM without gradient or filter `url(#...)` collisions (enforced in CI by `scripts/check_doc_links.py`).

## Trademark & Copyright Reservation (Open-Core Read-Only Mirror)
All visual assets in `assets/branding/` and the **RabenFolio** name and marks are proprietary brand assets owned by **Raben (`Douraben`)**. This directory is mirrored read-only in the official public GitHub repository solely so official `README.md` and architecture specifications render intact; it is excluded from `crates.io` packages (`Cargo.toml` `exclude`) and is **not** licensed under MIT or Apache-2.0 for rebranding or derivative redistribution. See [`../../NOTICE`](../../NOTICE) for full Open-Core licensing and trademark terms.

