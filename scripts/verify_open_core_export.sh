#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
EXPORT_DIR=""
STAGE_ONLY=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --export-dir)
      EXPORT_DIR="${2:-}"
      if [[ -z "$EXPORT_DIR" ]]; then
        echo "ERROR: --export-dir requires a path argument" >&2
        exit 1
      fi
      shift 2
      ;;
    --stage-only)
      STAGE_ONLY=1
      shift
      ;;
    *)
      echo "ERROR: unknown argument: $1" >&2
      exit 1
      ;;
  esac
done

if [[ -n "$EXPORT_DIR" ]]; then
  rm -rf "$EXPORT_DIR"
  mkdir -p "$EXPORT_DIR"
  TMP_EXPORT="$EXPORT_DIR"
else
  TMP_EXPORT="$(mktemp -d "${TMPDIR:-/tmp}/raben-open-core-XXXXXX")"
  trap 'rm -rf "$TMP_EXPORT"' EXIT
fi

echo "[open-core-export] staging whitelist tree -> $TMP_EXPORT"

for f in \
  .gitignore \
  Cargo.toml \
  Cargo.lock \
  rust-toolchain.toml \
  .nvmrc \
  deny.toml \
  README.md \
  AGENTS.md \
  GEMINI.md \
  LICENSE-MIT \
  LICENSE-APACHE \
  NOTICE \
  server.json; do
  if [[ -f "$ROOT/$f" ]]; then
    cp "$ROOT/$f" "$TMP_EXPORT/$f"
  fi
done

mkdir -p "$TMP_EXPORT/crates" "$TMP_EXPORT/assets" "$TMP_EXPORT/.github/workflows" "$TMP_EXPORT/spikes"
cp -R "$ROOT"/crates/raben-* "$TMP_EXPORT/crates/"
cp -R "$ROOT/assets/themes" "$TMP_EXPORT/assets/"
cp -R "$ROOT/assets/branding" "$TMP_EXPORT/assets/"
cp -R "$ROOT/scripts" "$TMP_EXPORT/scripts"
cp -R "$ROOT/docs" "$TMP_EXPORT/docs"
cp "$ROOT/.github/workflows/design-gates.yml" "$TMP_EXPORT/.github/workflows/"
cp "$ROOT/.github/workflows/rust-ci.yml" "$TMP_EXPORT/.github/workflows/"
cp "$ROOT/.github/workflows/open-core-mirror.yml" "$TMP_EXPORT/.github/workflows/"
cp "$ROOT/.github/workflows/open-core-release.yml" "$TMP_EXPORT/.github/workflows/"
rsync -a --exclude target --exclude node_modules --exclude dist --exclude gen --exclude sales_1m.csv --exclude '*.ttf' --exclude '*.otf' "$ROOT/spikes/" "$TMP_EXPORT/spikes/"

if [[ -d "$TMP_EXPORT/apps/desktop" ]]; then
  echo "ERROR: proprietary apps/desktop leaked into export tree!" >&2
  exit 1
fi

if [[ "$STAGE_ONLY" -eq 1 ]]; then
  echo "[open-core-export] staged whitelist tree (stage-only)"
  exit 0
fi

echo "[open-core-export] verifying cargo check --locked"
(cd "$TMP_EXPORT" && cargo check --workspace --locked)

echo "[open-core-export] verifying open-source crates exclude assets/branding/**"
for crate in raben-core raben-ipc raben-mcp raben-cli; do
  PKG_LIST="$(cd "$TMP_EXPORT" && cargo package --list -p "$crate" --allow-dirty)"
  if echo "$PKG_LIST" | grep -q "assets/branding"; then
    echo "ERROR: assets/branding leaked into $crate crate package!" >&2
    exit 1
  fi
done

if rustup target list --installed | grep -q "^wasm32-unknown-unknown$"; then
  echo "[open-core-export] verifying wasm32-unknown-unknown (doc_md, formula)"
  (cd "$TMP_EXPORT" && cargo build -p raben-core --target wasm32-unknown-unknown --no-default-features --features doc_md,formula)
fi

echo "[open-core-export] verifying MCP Registry manifest"
(cd "$TMP_EXPORT" && python3 -B scripts/verify_mcp_registry.py)

echo "[open-core-export] running design, contrast, and link gates"
(cd "$TMP_EXPORT" && python3 -B scripts/build_tokens.py --check && python3 -B scripts/check_contrast.py && python3 -B scripts/check_doc_links.py)

echo "[open-core-export] PASS"
