---
description: Gemini CLI and Google Antigravity workspace rules for RabenFolio
---

# GEMINI.md — RabenFolio Gemini & Antigravity Workspace Guide

Canonical architecture invariants, Open-Core boundaries, security sandboxes, progressive documentation map, and verification gates are maintained in **[`AGENTS.md`](./AGENTS.md)** as the single source of truth (kept separate rather than duplicated so Antigravity does not double-load rule tokens, and kept as a regular UTF-8 file rather than a symlink for Windows Git compatibility).

- **Google Antigravity**: Loads [`AGENTS.md`](./AGENTS.md) automatically alongside this file.
- **Standalone Gemini CLI (`gemini`)**: Read and strictly follow [`AGENTS.md`](./AGENTS.md) before modifying any file in this repository.

## Gemini & Antigravity Operational Conventions

1. **Progressive Spec Reading**: Start at [`docs/README.md`](./docs/README.md) and load only the specific contract (`docs/contracts/01..04-*.md`), [`docs/design-system.md`](./docs/design-system.md), or `#adr-00XX` anchor in [`docs/adr.md`](./docs/adr.md) relevant to the current task.
2. **No Bytecode or Temp Pollution**: Always run Python gate scripts with `-B` (`python3 -B scripts/build_tokens.py --check`, `python3 -B scripts/check_contrast.py`, `python3 -B scripts/check_doc_links.py`) so `scripts/__pycache__/` is never generated in the working tree.
3. **Generated Files**: Never edit [`assets/themes/tokens.css`](./assets/themes/tokens.css) or [`assets/themes/tokens.typ`](./assets/themes/tokens.typ) directly; edit [`assets/themes/tokens.json`](./assets/themes/tokens.json) and run `python3 -B scripts/build_tokens.py`.
4. **Git Discipline**: Never execute `git commit` or `git push` unless the user explicitly asks in the current turn; always verify gate outputs fresh before claiming completion.
