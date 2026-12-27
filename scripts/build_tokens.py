#!/usr/bin/env python3
"""Generate theme artifacts from the single source of truth `assets/themes/tokens.json`.

Outputs:
  assets/themes/tokens.css  — CSS custom properties for the Tauri desktop app and compiled HTML decks
  assets/themes/tokens.typ  — Typst dictionary for the Doc/Sheet PDF pipeline (ADR-0004)
  docs/**/*.html            — in-place sync of embedded `[data-rf-theme="<id>"] { ... }` blocks in
                              design prototypes (values updated, missing tokens inserted; extra
                              prototype-only variables such as --rf-paper-* are left untouched)

Usage:
    python3 scripts/build_tokens.py           # write files
    python3 scripts/build_tokens.py --check   # exit 1 if generated files are stale (CI)
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
THEMES = ROOT / "assets" / "themes"
SRC = THEMES / "tokens.json"

# Deprecated CSS names kept as aliases for one major version (ADR-0009).
LEGACY_ALIASES = {
    "--rf-mcp-bg": "--rf-topbar-mcp-bg",
    "--rf-mcp-fg": "--rf-topbar-mcp-fg",
}


def kebab(name: str) -> str:
    return re.sub(r"(?<!^)(?=[A-Z])", "-", name).lower()


def css_vars(tokens: dict) -> list[tuple[str, str]]:
    out: list[tuple[str, str]] = []
    for key, value in tokens.items():
        if key == "chart":
            out.extend((f"--rf-chart-{i + 1}", v) for i, v in enumerate(value))
        else:
            out.append((f"--rf-{kebab(key)}", value))
    return out


def build_css(data: dict) -> str:
    default_dark = data["defaults"]["dark"]
    lines = [
        "/*",
        f" * RabenFolio Official Theme Design Tokens v{data['version']}",
        " * GENERATED FILE — do not edit by hand. Source: assets/themes/tokens.json",
        " * Regenerate: python3 scripts/build_tokens.py",
        " * Shared by the Tauri v2 desktop workbench and compiled offline HTML decks.",
        f" * Default Dark: {default_dark} | Default Light: {data['defaults']['light']}",
        " * Accessibility: every theme passes scripts/check_contrast.py (WCAG 2.x AA, ADR-0009).",
        " */",
        "",
    ]
    for theme_id, theme in data["themes"].items():
        selector = f':root[data-theme="{theme_id}"],\n[data-rf-theme="{theme_id}"]'
        if theme_id == default_dark:
            selector = f":root,\n{selector}"
        lines.append(f"{selector} {{")
        for name, value in css_vars(theme["tokens"]):
            lines.append(f"  {name}: {value};")
        lines.append("}")
        lines.append("")
    lines.append("/* Deprecated aliases (remove in tokens v2.0) */")
    lines.append(":root {")
    for old, new in LEGACY_ALIASES.items():
        lines.append(f"  {old}: var({new});")
    lines.append("}")
    return "\n".join(lines) + "\n"


def typst_value(value: str) -> str:
    m = re.fullmatch(r"rgba\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*([\d.]+)\s*\)", value)
    if m:
        r, g, b, a = m.groups()
        return f"rgb({r}, {g}, {b}, {round(float(a) * 100)}%)"
    return f'rgb("{value}")'


def build_typ(data: dict) -> str:
    lines = [
        f"// RabenFolio Theme Tokens v{data['version']} for Typst (ADR-0004)",
        "// GENERATED FILE — do not edit by hand. Source: assets/themes/tokens.json",
        "#let rf-themes = (",
    ]
    for theme_id, theme in data["themes"].items():
        lines.append(f'  "{theme_id}": (')
        lines.append(f'    mode: "{theme["mode"]}",')
        for key, value in theme["tokens"].items():
            name = kebab(key)
            if key == "chart":
                items = ", ".join(typst_value(v) for v in value)
                lines.append(f"    chart: ({items},),")
            else:
                lines.append(f"    {name}: {typst_value(value)},")
        lines.append("  ),")
    lines.append(")")
    return "\n".join(lines) + "\n"


HTML_SYNC = [
    ROOT / "docs" / "prototypes" / "desktop-ui-preview.html",
    ROOT / "docs" / "prototypes" / "architecture-diagram.html",
]
BLOCK = re.compile(r'(\[data-rf-theme="([a-z-]+)"\]\s*\{)(.*?)(\n\s*\})', re.S)
DECL = re.compile(r"^(\s*)(--rf-[a-z0-9-]+):\s*([^;]+);", re.M)


def sync_block(body: str, wanted: list[tuple[str, str]]) -> str:
    lines = body.split("\n")
    index = {}
    indent = "      "
    for i, line in enumerate(lines):
        m = DECL.match(line)
        if m:
            indent = m.group(1)
            index[m.group(2)] = i
    values = dict(wanted)
    for name, i in index.items():
        if name in values:
            lines[i] = f"{indent}{name}: {values[name]};"
    prev = None
    for name, value in wanted:  # insert missing tokens after their predecessor in SSOT order
        if name not in index:
            at = index[prev] + 1 if prev in index else len(lines)
            lines.insert(at, f"{indent}{name}: {value};")
            index = {n: (j + 1 if j >= at else j) for n, j in index.items()}
            index[name] = at
        prev = name
    return "\n".join(lines)


def sync_html(text: str, data: dict) -> str:
    def repl(m: re.Match) -> str:
        theme = data["themes"].get(m.group(2))
        if not theme:
            return m.group(0)
        return m.group(1) + sync_block(m.group(3), css_vars(theme["tokens"])) + m.group(4)

    text = BLOCK.sub(repl, text)
    return re.sub(r"design tokens v[\d.]+ \(values synced", f"design tokens v{data['version']} (values synced", text)


def main() -> int:
    data = json.loads(SRC.read_text(encoding="utf-8"))
    css_text = build_css(data)
    outputs = {
        THEMES / "tokens.css": css_text,
        THEMES / "tokens.typ": build_typ(data),
    }
    pipeline_css = ROOT / "crates" / "raben-core" / "src" / "pipeline" / "generated_tokens.css"
    if pipeline_css.parent.exists():
        outputs[pipeline_css] = css_text
    for page in HTML_SYNC:
        if page.exists():
            outputs[page] = sync_html(page.read_text(encoding="utf-8"), data)
    if "--check" in sys.argv:
        stale = [p for p, c in outputs.items() if not p.exists() or p.read_text(encoding="utf-8") != c]
        for p in stale:
            print(f"STALE: {p.relative_to(ROOT)} — run python3 scripts/build_tokens.py")
        return 1 if stale else 0
    for path, content in outputs.items():
        path.write_text(content, encoding="utf-8")
        print(f"wrote {path.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
