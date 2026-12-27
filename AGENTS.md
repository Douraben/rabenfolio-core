# AGENTS.md — RabenFolio Engineering & AI Agent Rules

> Canonical workspace instructions for AI coding agents (Antigravity, Gemini CLI, Codex, Claude Code, Cursor, Windsurf, Copilot) and contributors working in `Douraben/RabenFolio`.

## 1. Project Identity & Current Baseline

- **Product**: **RabenFolio** (unified global product name across all locales — never localized) — Local-first AI-native office workbench (`Doc .md`, `Sheet .csv`, `Deck .html`) and headless Rust Office MCP engine (`raben`).
- **Sealed Design Baseline**: `Architecture & Contracts v1.0` · `Theme Tokens v1.4.1 (64 checks/theme = 512 checks)` · `Desktop UI Blueprint v1.5`.
- **Stage**: **Phase 0 Track A + Phase 1 + Phase 1.5 Complete → Ready for Phase 2.0** ([`docs/implementation-plan.md`](docs/implementation-plan.md) · [`docs/release-readiness.md`](docs/release-readiness.md) · [`docs/architecture.md#phase-0-spike`](docs/architecture.md#phase-0-spike)) with pinned toolchain ([`rust-toolchain.toml`](rust-toolchain.toml): `rustc 1.100.0` / MSRV `1.98.0`, [`.nvmrc`](.nvmrc): Node `22`). `P0-T0`–`P0-T5` Track A (`ADR-0003` & `ADR-0005` `Accepted`, `opt-level = "z"` 4-in-1 `musl` binary `49.91 MB`), Phase 1 (`P1-T1`–`P1-T9`, 3/3 MCP host E2E verified, [`server.json`](server.json) ready), and Phase 1.5 (21-function formula DAG, `.xlsx ↔ .csv` round-trip, `raben-view` SVG + `data-raben-cite` lineage, embedded Typst PDF with bundled OFL-1.1 `Jomolhari-Regular.ttf`, Deck `slides` offline runtime, header/footer/logo primitives, and `raben-ipc` bridge) are complete. Track B cross-platform GPU/read-aloud & native Tibetan font sign-off remains tracked for `ADR-0004`, `ADR-0008`, and `ADR-0012` prior to Phase 2.0 desktop release.

---

## 2. Progressive Context Loading (Read Only What Your Task Needs)

Do **not** load every document into context at once. Start from [`docs/README.md`](docs/README.md) and load only the slice matching your task:

| Task Domain | Authoritative Specs to Read |
|---|---|
| **Architecture overview, roadmap & Phase 0 Spikes** | [`docs/architecture.md`](docs/architecture.md) (see [`#phase-0-spike`](docs/architecture.md#phase-0-spike) for S1–S4) |
| **Phase 0 & Phase 1 implementation plan, WBS & spike reports** | [`docs/implementation-plan.md`](docs/implementation-plan.md) · [`s1`](spikes/s1-report.md) · [`s2`](spikes/s2-report.md) · [`s3`](spikes/s3-report.md) · [`s4`](spikes/s4-report.md) |
| **Workspace `.raben/`, CSV encodings, `.xlsx` interop, snapshots, A1 formulas** | [`docs/contracts/01-storage-and-formula-contract.md`](docs/contracts/01-storage-and-formula-contract.md) · [`docs/adr.md#adr-0002`](docs/adr.md#adr-0002) · [`#adr-0005`](docs/adr.md#adr-0005) |
| **ChangeSet journal, locks, 16 MCP tools/resources, `raben --schema`, SQL sandbox, IPC, `27` error + `7` warning codes** | [`docs/contracts/02-mcp-changeset-ipc-contract.md`](docs/contracts/02-mcp-changeset-ipc-contract.md) · [`docs/adr.md#adr-0006`](docs/adr.md#adr-0006) · [`#adr-0010`](docs/adr.md#adr-0010) |
| **HTML/Typst PDF pipeline, `data-raben-cite` lineage, 11-lang i18n, Tibetan (`bo`), Tauri desktop, Ed25519 licensing** | [`docs/contracts/03-pipeline-i18n-shipping-contract.md`](docs/contracts/03-pipeline-i18n-shipping-contract.md) · [`docs/adr.md#adr-0004`](docs/adr.md#adr-0004) · [`#adr-0011`](docs/adr.md#adr-0011) · [`#adr-0012`](docs/adr.md#adr-0012) |
| **Dual Cargo Workspace, Open-Core mirror, CI matrix, testing, supply-chain security** | [`docs/contracts/04-engineering-and-release-contract.md`](docs/contracts/04-engineering-and-release-contract.md) · [`NOTICE`](NOTICE) |
| **8 official themes, CSS/Typst tokens, UI layout, ARIA accessibility & prototypes** | [`docs/design-system.md`](docs/design-system.md) · [`assets/themes/tokens.json`](assets/themes/tokens.json) · [`docs/adr.md#adr-0009`](docs/adr.md#adr-0009) |

---

## 3. Non-Negotiable Architecture & Security Invariants

Changing any invariant below requires a new superseding ADR in [`docs/adr.md`](docs/adr.md) and explicit user approval:

1. **Open-Core Dual Cargo Workspace Isolation ([`ADR-0001`](docs/adr.md#adr-0001), [`ADR-0011`](docs/adr.md#adr-0011), [`Contract 04 §1.1`](docs/contracts/04-engineering-and-release-contract.md))**:
   - Root `Cargo.toml` / `Cargo.lock` must contain **only** pure open-source `crates/*` (`MIT OR Apache-2.0`), and each open-source crate must set `exclude = ["../../assets/branding/**"]` so proprietary trademarks never ship to `crates.io`.
   - `apps/desktop/src-tauri/` is a **standalone Cargo `[workspace]`** with its own `Cargo.lock`, referencing `../../crates/raben-core` via path dependency.
   - `raben-core` must have **zero GUI dependencies, zero license/entitlement checks, and zero watermark logic**. Pro features (`ThemeProvider`, `BrandProvider`, `DeliveryHook`) inject strictly via traits from `apps/desktop`.
   - `raben-core` public APIs stay synchronous and FFI-friendly; `doc_md` and `formula` modules must compile to `wasm32-unknown-unknown`.

2. **Plain-Text Disk Purity & `.raben/` Split ([`ADR-0002`](docs/adr.md#adr-0002), [`Contract 01 §1–§2`](docs/contracts/01-storage-and-formula-contract.md))**:
   - User `.md`, `.csv`, and `.html` files on disk remain 100% clean standard formats. Disk `.csv` files **always store evaluated result values** (never raw `=SUM(...)` formula strings) and preserve existing encoding, BOM, delimiter, and `line_ending` (`lf` | `crlf`).
   - `.raben/workspace.toml` and `.raben/meta/` store **only declarative semantics** (formulas, formats, charts, W3C `TextQuoteSelector` comments, workbook mappings) with deterministic key ordering so they commit cleanly to Git.
   - Volatile fields (`last_csv_sha256`, `content_fingerprint`, `formula_cache`, `formula-deps.json`, `last_slide`) **never** go into `meta/`; they live exclusively under gitignored `.raben/cache/state/`.
   - Never run automatic commits against the user's own `.git` repository; undo/rollback uses `.raben/snapshots/` (BLAKE3 + FastCDC + zstd).

3. **Workspace Trust, Control-Path Denylist & Zero-PII Mode ([`ADR-0010`](docs/adr.md#adr-0010), [`Contract 01 §1.2–§1.4`](docs/contracts/01-storage-and-formula-contract.md))**:
   - For `raben mcp`, `auto` write policy (whether from `workspace.toml` or CLI `--write-mode auto` in `.mcp.json`) **must downgrade to `review`** with `W_UNTRUSTED_AUTO_POLICY_DOWNGRADED` unless the canonical workspace path is authorized in machine-local `trusted_workspaces.json` (`0600`).
   - External `[mounts]` in `workspace.toml` pointing outside the workspace root are ignored by default with `W_UNTRUSTED_MOUNT_IGNORED` unless authorized in `trusted_workspaces.json`; MCP `roots/list` blocks sensitive OS/credential paths (`/`, bare `$HOME`, `~/.ssh`, `~/.aws`, `~/.gnupg`, `~/.config/raben`), and all mounts are permanently read-only (`ERR_WRITE_MODE_READONLY`).
   - External write/delete tools must **unconditionally reject** workspace-internal protected control paths (`.git/**`, raw `.raben/**`, `.mcp.json`, `.gitattributes`, `.gitignore`, `.cursor/**`, `.claude/**`, `.vscode/**`, `.github/**`) with `ERR_PATH_ESCAPE` (`protected_control_path`).
   - Respect `[privacy]` (`allow_sample_rows`, `redact_columns`) in `csv_profile` and `raben://sheet/{+path}/profile`.

4. **Crash-Safe ChangeSet Commit Journal & Cross-Platform Hashing ([`ADR-0006`](docs/adr.md#adr-0006), [`Contract 02 §1`](docs/contracts/02-mcp-changeset-ipc-contract.md))**:
   - Multi-file `Accept` uses the 4-phase `commit.journal` (`PREPARE` → `COMMIT` → `FINALIZE` → `RECOVERY`) with lock-outside snapshot compression and temp-file `fsync`; `(data_file, paired .meta.json)` are coupled as a single atomic unit, and new target paths record `base_hashes[path] = "absent"` against TOCTOU races.
   - Local optimistic concurrency (`base_hashes`, `last_csv_sha256`) hashes raw disk bytes; Git-committed cross-machine digests (`data-raben-cite` `source_sha12` and Markdown `section_sha`) hash UTF-8 text after `\r\n → \n` logical normalization.

5. **SQL, Formula, XLSX, HTML & PDF Sandboxes ([`ADR-0004`](docs/adr.md#adr-0004), [`ADR-0005`](docs/adr.md#adr-0005), [`ADR-0010`](docs/adr.md#adr-0010))**:
   - **SQL**: Parse via `sqlparser` AST whitelist — single read-only `Query`, registered sandboxed table aliases only, typed scalar literal binding for `$param`, **ban all table functions (`read_csv`, etc.) and unguarded `CROSS JOIN`s**.
   - **Formulas & European CSV**: Scalar Excel evaluator is the sole semantic authority (`ROUND*` half-away-from-zero); Polars pushdown requires `proptest` zero-divergence proof; `TODAY()/NOW()` stay frozen on read/cache-rebuild; European `;` thousands-dot stripping matches whole-cell `^[+-]?\d{1,3}(\.\d{3})+(,\d+)?$` only.
   - **XLSX**: Quarantine external URL / UNC / DDE / `WEBSERVICE` formulas into `disabled_formulas` (`W_ACTIVE_CONTENT`); force `write_string` on non-formula cells starting with `=`, `+`, `-`, `@`.
   - **HTML & PDF**: Default-strip `<script>`, `<svg><foreignObject>`, `on*=`, and external CSS `url()`, injecting `default-src 'none'` CSP (`raben://changeset/{id}/preview/{op_id}` strips scripts unconditionally even on `--allow-scripts` blobs); `deck export-pdf` inlines sandboxed local images/fonts as `data:` URIs before sanitization and runs Chromium with `--block-new-web-contents --host-resolver-rules="MAP * ~NOTFOUND , EXCLUDE 127.0.0.1"`; `TypstWorld` enforces workspace path sandboxing, full markup escaping, and `15 s` / `2,000`-page limits (`ERR_TYPST_SANDBOX_VIOLATION`); support `--reproducible` / `SOURCE_DATE_EPOCH` deterministic `BLAKE3_keyed("raben-csp-nonce", ...)` builds.
   - **IPC & HTTP**: Externalize IPC runtime tokens to user-private `0700` runtime dirs (`lstat` + `O_NOFOLLOW`); `--http` binds `127.0.0.1`/`::1` only and validates Bearer + `Origin` + `Host`.

6. **First-Class Tibetan (`bo`) & Global 11-Language Rules ([`ADR-0012`](docs/adr.md#adr-0012), [`Contract 03 §2`](docs/contracts/03-pipeline-i18n-shipping-contract.md))**:
   - Trigger Tibetan typography whenever text contains `U+0F00–U+0FFF` or `lang="bo"` regardless of UI locale: **never NFC-rewrite document/CSV body text** (apply NFC only to index/slug side while preserving `\p{L}\p{M}\p{N}` combining marks and tsheg `་`), keep Tibetan digits `༠–༩` as text, enforce `line-height: 1.7` / `≥ 32px` Sheet row height, bundle full-block OFL Tibetan font with `ToUnicode` PDF copy fidelity, and use CSS logical properties (`margin-inline-start`, etc.) for RTL readiness.
   - Keep the product name **`RabenFolio`** (and CLI/engine `raben`) strictly invariant across all 11 UI locales — never translate or set per-language product names. Phase 2.0 ships initial UI locales `en`, `zh-CN`, and `es`; the remaining 7 UI locales ship in Phase 2.1+, and `bo` UI translation follows as resources allow with `zh-CN` / `en` fallback (Tibetan content typesetting stays first-class from day one). Keep all MCP tool names, parameter names, `raben --schema` schemas, and error/warning codes strictly in stable English.

7. **Design Tokens SSOT & Accessibility Gate ([`ADR-0009`](docs/adr.md#adr-0009), [`docs/design-system.md`](docs/design-system.md))**:
   - [`assets/themes/tokens.json`](assets/themes/tokens.json) is the sole SSOT. **Never hand-edit** generated [`assets/themes/tokens.css`](assets/themes/tokens.css), [`assets/themes/tokens.typ`](assets/themes/tokens.typ), or `[data-rf-theme]` blocks inside `docs/prototypes/*.html` — always run `python3 -B scripts/build_tokens.py`.
   - `--rf-accent`, `--rf-fmt-*`, and `--rf-chart-*` are **fill/dot/mark tokens only** — never use them for text `color`, SVG `<text fill>`, or unfilled active selection borders (use `--rf-accent-text` for text/active borders, `--rf-on-accent` on `--rf-accent` fills, `--rf-border-control` for interactive controls, minimum font size `12px`, `tabular-nums` for numbers, and remap dark-theme paper charts/semantic tables to `data-rf-theme="lapis-sand"`).

---

## 4. Mandatory Verification & Repository Hygiene

Before claiming any task is complete:

1. **Design, Contrast, Link & Anchor Gates** (must exit `0` whenever `assets/`, `docs/`, `scripts/`, `README.md`, `AGENTS.md`, or `GEMINI.md` change; always pass `-B` to `python3` so `scripts/__pycache__` is never created):
   ```bash
   python3 -B scripts/build_tokens.py --check
   python3 -B scripts/check_contrast.py
   python3 -B scripts/check_doc_links.py
   ```
2. **Prototype JS Syntax Check** (whenever `docs/prototypes/*.html` changes): validate inline `<script>` blocks with `node --check`.
3. **Rust / Frontend Gates** (toolchain pinned by [`rust-toolchain.toml`](rust-toolchain.toml) and [`.nvmrc`](.nvmrc); `spikes/` prototypes stay isolated and are never merged directly into `crates/`):
   - Spike crates (`spikes/<id>/`): `cargo fmt --manifest-path ... --check`, `cargo clippy --manifest-path ... --all-targets -- -D warnings`, `cargo test --manifest-path ...`
   - Workspace crates (once `crates/` and `apps/desktop/` code exists in Phase 1+):
     - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
     - `cargo build -p raben-core --target wasm32-unknown-unknown --no-default-features --features doc_md,formula`
   - Zero runtime external CDN dependencies and zero telemetry by default.
4. **Git, Code Conventions & Brand Safety**:
   - Do **not** run `git commit`, `git push`, or destructive git commands unless explicitly requested by the user.
   - **Commit Messages**: Use Conventional Commits with an **English subject line** (`type(scope): English subject`, compatible with `release-please`) and a **Chinese body** summarizing the change context and key details.
   - **Git Worktree**: Do **not** use `git worktree` by default; use it only when the user requests parallel/isolated work or when uncommitted working-tree changes would conflict.
   - **Code Comments & Docstrings**: Write code comments, docstrings, `TODO`, and `FIXME` in **English** (explaining *why*) to match the repository baseline and open-source (`MIT OR Apache-2.0`) conventions.
   - Respect [`NOTICE`](NOTICE): `apps/` and `assets/branding/` (`RabenFolio` marks) are proprietary/trademark-reserved (`assets/branding/` is read-only in the public GitHub mirror and excluded from `crates.io`).
5. **Mandatory Delivery & Review Loop**: Before reporting any code implementation or milestone task as complete, automatically finish the full loop: **Implementation → Automated Gates → Independent Line-by-Line Source Code Review** (verifying real call chains, non-trivial assertions, zero dead code, zero report/code contradictions, and no shortcut fallbacks masking unverified fast paths) **→ Fix Review Findings → Full Re-verification**.
