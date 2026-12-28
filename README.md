<p align="center">
  <img src="assets/branding/icons/icon-128.png" width="96" height="96" alt="RabenFolio Logo" />
</p>

<h1 align="center">RabenFolio</h1>

<p align="center">
  <strong>Local-first AI-native office workbench and headless Rust MCP engine for Markdown, CSV, and HTML.</strong>
</p>

<p align="center">
  <a href="docs/README.md">Documentation Hub</a> ·
  <a href="docs/architecture.md">Architecture Spec v1.0</a> ·
  <a href="docs/implementation-plan.md">Implementation Plan v1.1</a> ·
  <a href="docs/design-system.md">Design System &amp; Tokens v1.4.1</a> ·
  <a href="docs/prototypes/desktop-ui-preview.html">UI Prototype v1.5</a> ·
  <a href="docs/prototypes/architecture-diagram.html">Architecture Diagram</a> ·
  <a href="NOTICE">License &amp; Trademark Notice</a>
</p>

---

## Why RabenFolio?

Traditional office suites revolve around opaque `.docx` / `.xlsx` / `.pptx` archives that fight LLMs, semantic diffs, and Git version control — while cloud-only AI coworking tools force sensitive spreadsheets off your machine and lack a high-density local review workbench.

**RabenFolio** makes plain-text and open web formats first-class office citizens, powered by a zero-GUI Rust core (`raben-core`) that simultaneously drives a single-binary CLI, a standard MCP Server, and a Tauri v2 desktop workbench:

| Pillar | Native Format | Core Capabilities |
|---|---|---|
| **Doc** | `.md` + YAML Frontmatter | Word-grade authoring with GFM tables, pre-rendered vector Mermaid SVGs, offline KaTeX / Typst math, Flow & A4/Letter Page views, cross-engine `<!-- page: landscape -->` breaks, W3C `TextQuoteSelector` non-intrusive sidecar comments, and section-level diff/patch. |
| **Sheet** | `.csv` / `.tsv` + Sidecar | Million-row Polars analytical engine + sparse mutable cell overlay (`60fps` binary-channel Canvas grid with ARIA `role="grid"` mirror), Excel-compatible A1 formula parser & DAG evaluator (40+ functions, `row_key` anchoring, cross-CSV topological cascade recalc, frozen `TODAY()/NOW()`), and formula-preserving `.xlsx ↔ .csv` round-trip. |
| **Deck** | `.html` (Offline Bundle) | PowerPoint-grade interactive reports and slide decks (`16:9` / `4:3`) with Slide Sorter reorder, fullscreen presentation runtime (`F5`, `B`/`W` blackout, `G` grid, `S` dual-screen dark-studio Presenter View), sandboxed Click-to-Inspect, and zero-CDN HTML / vector PDF export. |
| **CLI & MCP** | `raben` / `raben mcp` | 16 token-efficient MCP tools, 2 static resources, 3 RFC 6570 resource templates (including sandboxed `text/html` chat preview), and `raben --schema` CLI JSON Schema introspection sharing one `ToolRegistry`. |

---

## Key Architectural Guarantees

- **Human-in-the-Loop ChangeSet Review (`Staged Overlay VFS`)**: External AI agents propose multi-step workflows (`CSV transform → SQL query → MD patch → HTML/PDF build`) inside a single staged ChangeSet with read-your-own-writes isolation. Nothing overwrites user files until human `Accept`, committed via a crash-recoverable 4-phase `commit.journal` pairing `(data_file, .meta.json)` with BLAKE3 + FastCDC + zstd snapshots.
- **Verifiable Data Lineage (`data-raben-cite`) & Reproducible Builds**: Compiled `{{raben: ...}}` metrics and pure-Rust `raben-view` SVG charts embed LF-normalized `source_sha12` provenance (clickable in the desktop app to jump straight to the source cell, and lintable in CI via `raben check --strict`) and support byte-for-byte deterministic builds via `--reproducible` / `SOURCE_DATE_EPOCH`.
- **Defense-in-Depth Local Sandbox & Zero-PII Mode**:
  - **Workspace Trust**: `raben mcp` enforces `review` mode regardless of committed `workspace.toml` or `.mcp.json` `--write-mode auto` unless locally trusted in `trusted_workspaces.json`; external `[mounts]` require explicit local trust, and `.git/**` / `.raben/**` / `.mcp.json` / IDE control paths are write-protected.
  - **Zero-PII Schema Mode**: `[privacy]` (`allow_sample_rows = false`, `redact_columns`) lets cloud LLMs author local `$param` SQL and report templates from column schemas and quantiles without ever seeing raw customer rows.
  - **Sandboxed Execution**: `sqlparser` AST SQL whitelist (zero table functions, `CROSS JOIN` OOM guard), `.xlsx` external/DDE formula quarantine, `TypstWorld` path/resource caps, and offline Chromium `--host-resolver-rules` network lockdown.
- **Global 11-Language & First-Class Tibetan (`bo`) Typesetting**: Designed for `en`, `zh-CN`, `zh-TW`, `bo`, `ja`, `ko`, `es`, `fr`, `de`, `pt`, `ru` (Phase 2.0 ships initial UI locales `en`, `zh-CN`, `es`; remaining 7 UI locales in Phase 2.1+; `bo` UI follows as resources allow with `zh-CN`/`en` fallback) — featuring bundled full-block OFL Tibetan typography (index-only NFC preserving `\p{L}\p{M}\p{N}`, tsheg `་` line-breaking, ICU4X `bo` root-letter collation, adaptive `≥ 32px` row height, and `ToUnicode` copyable PDFs) plus 8 official themes gated by **512 automated WCAG 2.x AA & color-blindness ΔE checks**.
- **Zero Telemetry & Zero Runtime CDN**: 100% offline-capable deliverables and Ed25519 offline Pro licensing with permanent fallback.

---

## Install & MCP Quickstart

Install the `raben` headless CLI / MCP engine via:

```bash
# Homebrew (macOS / Linux)
brew tap Douraben/tap && brew install raben

# Cargo (crates.io)
cargo install raben-cli
```

Prebuilt release archives (`SHA256SUMS.txt` + CycloneDX SBOMs) are published at [Douraben/rabenfolio-core Releases](https://github.com/Douraben/rabenfolio-core/releases).

Run the MCP server in safe human-review mode (default):

```bash
raben mcp --workspace . --write-mode review
```

- MCP Registry: `mcp-name: io.github.Douraben/rabenfolio`

---

## Repository Layout

```text
RabenFolio/
├── AGENTS.md / GEMINI.md          # Canonical AI coding agent rules, invariants & progressive context map
├── rust-toolchain.toml / .nvmrc   # Pinned Rust stable 1.100.0 (MSRV 1.98.0) & Node 22 LTS
├── LICENSE-MIT / LICENSE-APACHE   # Dual open-source licenses for crates/, assets/themes/, scripts/, docs/
├── NOTICE                         # Open-Core scope & RabenFolio / Obsidian Raven trademark reservation
├── docs/
│   ├── README.md                  # Unified Documentation Hub & role-based reading guide
│   ├── architecture.md            # Master Product & Architecture Spec v1.0 (+ §13 Phase 0 Spike Plan)
│   ├── implementation-plan.md     # Phase 0 & Phase 1 WBS, task boundaries & acceptance gates (v1.1)
│   ├── contracts/                 # 01 Storage/Formula · 02 MCP/ChangeSet/IPC · 03 Pipeline/i18n · 04 CI/Release
│   ├── design-system.md           # Brand color isolation, 8 Theme Tokens v1.4.1 & Desktop UI Blueprint v1.5
│   ├── adr.md                     # Consolidated Architecture Decision Records (ADR-0001 ~ ADR-0012)
│   ├── CHANGELOG.md               # Spec evolution history & archived Token v1.0 -> v1.4.1 color deltas
│   └── prototypes/                # Offline interactive HTML prototypes (architecture-diagram & desktop-ui-preview)
├── assets/
│   ├── branding/                  # Locked Obsidian Crystal Origami Raven master, icons (.icns/.ico/PNG) & SVGs
│   └── themes/                    # tokens.json (SSOT) -> generated tokens.css & tokens.typ
├── scripts/                       # Zero-dependency token builder, 512-check WCAG/ARIA gate & link/#anchor verifier
├── spikes/                        # Isolated Phase 0 benchmarks, deterministic fixtures & ADR validation prototypes
├── crates/                        # Pure open-source Rust workspace (Phase 1: raben-core, raben-cli, raben-mcp, raben-ipc)
└── apps/                          # Proprietary Tauri v2 desktop workbench (Phase 2.0: standalone Cargo workspace)
```

---

## Roadmap & Current Status

Start exploring from **[`docs/README.md`](docs/README.md)**:

- [x] **Sealed v1.0 Design & Contract Baseline** — [`docs/architecture.md`](docs/architecture.md) · [`docs/contracts/`](docs/contracts/01-storage-and-formula-contract.md) · [`docs/adr.md`](docs/adr.md)
- [x] **Design System (Tokens v1.4.1 · UI v1.5 · Brand Identity)** — [`docs/design-system.md`](docs/design-system.md) · [`desktop-ui-preview.html`](docs/prototypes/desktop-ui-preview.html) · [`architecture-diagram.html`](docs/prototypes/architecture-diagram.html)
- [ ] **Phase 0 · Technical Spikes (2 Weeks, Track A Complete)** — [`Implementation Plan v1.1`](docs/implementation-plan.md) · [`Spike Plan`](docs/architecture.md#phase-0-spike)
  - [x] `P0-T0` Toolchain pinning (`rustc 1.100.0` / MSRV `1.98.0`, Node `22`) & deterministic fixtures (`spikes/fixtures/`)
  - [x] `P0-T1` Spike S1 — Trimmed Polars `musl + mimalloc` (`39.03 MB`, `456.8 ms` 1M×18 profile, `19/20` SQL compat, `17/17` sandbox blocks; DataFusion rejected at `70.90 MB`) · [`s1-report.md`](spikes/s1-report.md)
  - [x] `P0-T2` Spike S4 — Excel 21 functions (`529/529`), `150k` `proptest` zero-divergence, `0.53 ms` 1M pushdown · [`s4-report.md`](spikes/s4-report.md)
  - [x] `P0-T3` Spike S3 — Embedded Typst PDF (`17.6 ms` / 24 pp, `200/200` LaTeX→Typst), `opt-level = "z"` 4-in-1 `musl` binary (`49.91 MB`), `Jomolhari` `ToUnicode` match · [`s3-report.md`](spikes/s3-report.md)
  - [x] `P0-T4` Spike S2 — Tauri v2 Canvas virtual grid (`60.04 FPS` on macOS WKWebView, `1 ms` p95 RTT, `34px` Tibetan row height, ARIA `role="grid"` mirror) · [`s2-report.md`](spikes/s2-report.md) *(Windows/Linux pending Track B)*
  - [ ] `P0-T5` Exit review — Track A complete (`ADR-0003` & `ADR-0005` `Accepted`, Phase 1 unlocked); Track B cross-platform GPU/read-aloud & native Tibetan font review pending for `ADR-0004` / `ADR-0008` / `ADR-0012`
- [ ] **Phase 1 · Open-Source Headless Engine (6 Weeks)** — `raben-core`, `raben-cli` (`raben --schema`), `raben-mcp` (16 tools + 3 resource templates), Workspace Trust, Zero-PII mode, ChangeSet journal & snapshots
- [ ] **Phase 1.5 · Delivery Pipeline (6 Weeks)** — 21-function formula DAG + cross-CSV cascade, `.xlsx ↔ .csv` formulas, `MD + CSV → HTML / Typst PDF` (`data-raben-cite`, `--reproducible`, Tibetan typesetting), `raben check`, `raben-ipc`
- [ ] **Phase 2.0 · Desktop Review Workbench (12 Weeks)** — Tauri v2 app (macOS / Windows / Linux), Start Center one-click MCP registration, structured ChangeSet Diff review, unified print preview, Pro **Brand Kit**, offline Ed25519 licensing, initial UI locales (`en` / `zh-CN` / `es`)
- [ ] **Phase 2.1+ · Deep Authoring & Pro Pipelines** — TipTap visual editor, W3C comments, 40+ formulas, AutoFilter/freeze/conditional formats, Slide Sorter & Presenter View, pure-Rust `.docx ↔ .md`, batch parameterized delivery

---

## Verification & Design CI Gates

All theme tokens, interactive HTML prototypes, relative links, `#anchor` fragments, and brand SVG `<defs>` namespaces are enforced by zero-dependency Python 3.12 gates (matching [`.github/workflows/design-gates.yml`](.github/workflows/design-gates.yml)):

```bash
python3 -B scripts/build_tokens.py --check   # Verify tokens.css, tokens.typ & prototype HTML blocks match tokens.json
python3 -B scripts/check_contrast.py         # Run 64 checks × 8 themes (512 WCAG AA / ΔE checks) + HTML/ARIA static lint
python3 -B scripts/check_doc_links.py        # Verify all Markdown/HTML relative links, #anchors & global SVG ID isolation
```

> Working with an AI coding agent? See [`AGENTS.md`](AGENTS.md) (and [`GEMINI.md`](GEMINI.md)) for repository invariants and progressive context loading rules.

---

## License & Brand Notice

Copyright © 2026 **Raben (Douraben)**.

- **Open-Source Core, Themes, Scripts & Specs (`crates/`, `assets/themes/`, `scripts/`, `docs/`, `AGENTS.md`, `GEMINI.md`)**: Dual-licensed under either [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE) (`MIT OR Apache-2.0`), at your option.
- **Proprietary Commercial Clients (`apps/`) & Brand Trademarks (`RabenFolio`, `assets/branding/`)**: All rights reserved and excluded from the open-source license (`assets/branding/` is mirrored read-only in the official public GitHub repository solely for documentation display and is excluded from `crates.io` packages). See [`NOTICE`](NOTICE) and [`assets/branding/README.md`](assets/branding/README.md) for full terms.
