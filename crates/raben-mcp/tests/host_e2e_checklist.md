# MCP Host End-to-End Verification Checklist (Phase 1 Exit Gate · `P1-T9`)

## Target Hosts (≥ 3 required prior to Phase 1 public release — **3/3 met**)
- [x] **Claude Code** (`2.1.334`, `deepseek-v4-pro`, `2026-12-26`): registered `raben mcp --workspace <tmp> --write-mode review` via `--strict-mcp-config`; verified `mcp_servers: connected` and `16/16` tools visible; ran chained `csv_profile` → `md_get_outline` → `md_propose_patch` → `deck_build_and_export(html)` (`cs_18f4daaa6adc4ae0`, `md_18f4daaa6adc5a80`, `deck_18f4daaade4e9550`, `31.5s`, `num_turns: 6`); verified `raben://changeset/cs_18f4daaa6adc4ae0/preview/deck_18f4daaade4e9550` (`has_script=False`, `default-src 'none'` CSP, overlay content present) and accepted via `raben changeset accept` (`report.md` & `deck.html` updated on disk).
- [x] **Codex CLI** (`0.180.0`, `2026-12-26`): verified isolated `CODEX_HOME` `codex mcp add/list/get` (`enabled`, `stdio`); ran `codex exec` with inline `-c` MCP override (`cs_18f4d95f96838a10`, `deck_18f4d96039f93258`, `48s`); verified preview resource (`has_script=False`, `default-src 'none'` CSP) and `raben changeset accept` disk update.
- [x] **Antigravity CLI (`agy`)** (`1.6.1`, `2026-12-26`): registered temporary `rabenfolio-e2e` via `agy mcp add` (`enabled`, `stdio`); ran `agy --no-server -p` chained workflow (`cs_18f4da0d42151f08`, `md_18f4da0d421522f0`, `deck_18f4da0e30309898`, `54s`); verified preview resource (`has_script=False`, `default-src 'none'` CSP, overlay content present) and `raben changeset accept` disk update; removed temporary MCP entry afterward.
- [ ] **Cursor** (`cursor-agent 2026.12.23-045d656`, optional follow-up): real-binary CLI contract verified (`raben init --agent-skill` emits `"--write-mode": "review"`, untrusted `auto` emits `W_UNTRUSTED_AUTO_POLICY_DOWNGRADED`). **Finding**: `cursor-agent` reads `.cursor/mcp.json` (not root `.mcp.json`). Layer 2 blocked pending `agent login` / `CURSOR_API_KEY`.
- [ ] **Gemini CLI** (`0.74.1`, optional follow-up): real-binary CLI contract verified (`raben --schema` matches `tools/list` `16/16` with `0` mismatches; authorized `@shared/notes.md` mount included and `.raben/` excluded). Layer 1 recognized `.gemini/settings.json`; Layer 2 blocked upstream (`Gemini Code Assist for individuals` deprecated in favor of Antigravity; requires `GEMINI_API_KEY` or `GOOGLE_CLOUD_PROJECT`).

## MCP Registry Manifest Template
> Canonical manifest lives at repository root [`server.json`](../../../server.json) and is validated by [`scripts/verify_mcp_registry.py`](../../../scripts/verify_mcp_registry.py). Release steps are tracked in [`docs/release-readiness.md`](../../../docs/release-readiness.md).
```json
{
  "name": "io.github.Douraben/rabenfolio",
  "description": "Local-first AI-native office workbench MCP engine (Doc .md, Sheet .csv, Deck .html)",
  "version": "0.1.0",
  "repository": {
    "url": "https://github.com/Douraben/RabenFolio",
    "source": "github"
  },
  "protocols": ["2025-06-18", "2025-03-26"],
  "command": "raben",
  "args": ["mcp", "--workspace", ".", "--write-mode", "review"]
}
```
