<p align="center">
  <img src="assets/branding/icons/icon-128.png" width="96" height="96" alt="RabenFolio Logo" />
</p>

<h1 align="center">RabenFolio Core</h1>

<p align="center">
  <strong>Open-source, local-first Rust office engine (CLI &amp; MCP server) for Markdown, CSV, and HTML.</strong>
</p>

<p align="center">
  <a href="docs/README.md">Documentation</a> ·
  <a href="https://github.com/Douraben/rabenfolio-core/releases">Releases</a> ·
  <a href="NOTICE">License &amp; Notice</a>
</p>

---

**RabenFolio Core** (`rabenfolio-core`) powers the headless `raben` CLI, the standard MCP server (`raben mcp`), and the pure-Rust `raben-core` library. It keeps your files in standard plain-text and open web formats (`.md`, `.csv`, `.html`) so AI agents, Git diffs, and humans can work on the same workspace without opaque binary lock-in.

> The commercial Tauri desktop workbench (**RabenFolio**) is developed separately outside this open-source mirror.

## What It Does

| Pillar | Format | Capabilities |
|---|---|---|
| **Doc** | `.md` + YAML Frontmatter | Structured Markdown parsing/patching, offline math, Mermaid/SVG embedding, and section-level diffs. |
| **Sheet** | `.csv` / `.tsv` + sidecar | Polars-backed profiling & read-only SQL queries, Excel-compatible A1 formula DAG (21 functions, cross-CSV cascade, clean evaluated CSV on disk), and `.xlsx ↔ .csv` round-trip. |
| **Deck** | `.html` / PDF | Offline HTML bundles, embedded Typst PDF export (including bundled OFL Tibetan font support), `data-raben-cite` source lineage, and deterministic builds via `--reproducible`. |
| **CLI & MCP** | `raben` / `raben mcp` | 16 MCP tools, 2 static resources, 3 RFC 6570 resource templates, and `raben --schema` introspection from one shared registry. |

## Quickstart

### Install

Download a prebuilt archive (with `SHA256SUMS.txt` and CycloneDX SBOMs) from [GitHub Releases](https://github.com/Douraben/rabenfolio-core/releases), or build from source (Rust `1.98.0+`, pinned to `1.100.0` in [`rust-toolchain.toml`](rust-toolchain.toml)):

```bash
cargo build --release --locked -p raben-cli
./target/release/raben --schema
```

### Run as an MCP Server

Start the MCP server in safe human-review mode (default):

```bash
raben mcp --workspace . --write-mode review
```

Example `.mcp.json` entry:

```json
{
  "mcpServers": {
    "rabenfolio": {
      "command": "raben",
      "args": ["mcp", "--workspace", ".", "--write-mode", "review"]
    }
  }
}
```

- MCP Registry: `mcp-name: io.github.Douraben/rabenfolio`

## Security & Privacy

- **Human-in-the-loop by default**: `raben mcp` stages edits inside a ChangeSet and stays in `review` mode unless the canonical workspace path is explicitly trusted on the local machine.
- **Workspace & sandbox guardrails**: Protected control paths (`.git/**`, raw `.raben/**`, `.mcp.json`, IDE configs) reject external writes; SQL runs through a read-only AST whitelist; HTML/PDF exports strip active scripts and block external network fetches.
- **Offline & Zero-PII**: Zero telemetry and zero runtime CDN dependencies. `[privacy]` rules (`allow_sample_rows = false`, `redact_columns`) let LLMs work from schemas and statistics without seeing raw rows.

## Repository Layout

```text
rabenfolio-core/
├── crates/              # Open-source Rust workspace (raben-core, raben-cli, raben-mcp, raben-ipc)
├── assets/
│   ├── themes/          # Official theme tokens SSOT (tokens.json -> tokens.css / tokens.typ)
│   └── branding/        # Read-only brand assets for docs display (excluded from crates.io)
├── docs/                # Architecture specs, contracts, design system & ADRs
├── scripts/             # Build, contrast, link & release verification scripts
├── spikes/              # Isolated Phase 0 benchmarks & fixtures
├── server.json          # MCP Registry manifest
├── LICENSE-MIT / LICENSE-APACHE
└── NOTICE               # Open-Core scope & trademark notice
```

## Current Status

- [x] **Open-Source Engine (`raben-core`, `raben-cli`, `raben-mcp`)** — Workspace storage, ChangeSet journal, snapshots, Workspace Trust, Zero-PII mode, 16 MCP tools, and `server.json` manifest.
- [x] **Delivery Pipeline** — 21-function formula DAG, `.xlsx ↔ .csv` round-trip, SVG charts with `data-raben-cite` lineage, embedded Typst PDF with Tibetan typesetting, and `raben-ipc` bridge.
- [ ] **Cross-Platform Desktop Sign-Off & Commercial App** — Tracked separately for the proprietary RabenFolio desktop workbench.

For architecture specs and engineering contracts, start at [`docs/README.md`](docs/README.md). Contributors and AI coding agents should read [`AGENTS.md`](AGENTS.md) before making changes.

## License & Trademark Notice

Copyright © 2026 **Raben (Douraben)**.

- **Open-Source Core (`crates/`, `assets/themes/`, `scripts/`, `docs/`, `AGENTS.md`, `GEMINI.md`)**: Dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE) (`MIT OR Apache-2.0`).
- **Brand Trademarks (`RabenFolio`, `assets/branding/`)**: All rights reserved. Included read-only here for documentation display and excluded from `crates.io` packages. See [`NOTICE`](NOTICE) for full terms.
