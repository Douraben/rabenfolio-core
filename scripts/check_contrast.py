#!/usr/bin/env python3
"""WCAG 2.x contrast + chart distinguishability gate for RabenFolio theme tokens (ADR-0009).

Checks per theme:
  * text tokens >= 4.5:1, non-text marks >= 3:1 (WCAG 1.4.3 / 1.4.11)
  * borderControl >= 3:1 on every surface (input / control boundaries, WCAG 1.4.11)
  * categorical chart colors: every pair CIE76 dE >= 10, and >= 8 under
    protanopia / deuteranopia simulation (Machado et al. 2009, severity 1.0)

Usage:
    python3 scripts/check_contrast.py [path/to/tokens.json] [--report]

Exit code 0 when every theme passes, 1 otherwise. Zero third-party dependencies.
"""
from __future__ import annotations

import itertools
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_TOKENS = ROOT / "assets" / "themes" / "tokens.json"

TEXT = 4.5  # WCAG 1.4.3 normal text (AA)
NON_TEXT = 3.0  # WCAG 1.4.11 non-text contrast (icons, dots, chart marks)
CHART_DE = 10.0  # min CIE76 dE between any two categorical chart colors
CHART_DE_CVD = 8.0  # same, under protan / deutan simulation

CVD = {
    "protan": ((0.152286, 1.052583, -0.204868), (0.114503, 0.786281, 0.099216), (-0.003882, -0.048116, 1.051998)),
    "deutan": ((0.367322, 0.860646, -0.227968), (0.280085, 0.672501, 0.047413), (-0.011820, 0.042940, 0.968881)),
}


def parse_color(value: str) -> tuple[float, float, float, float]:
    """Return (r, g, b, a) with channels in 0..1."""
    value = value.strip()
    if value.startswith("#"):
        h = value[1:]
        if len(h) == 3:
            h = "".join(c * 2 for c in h)
        if len(h) not in (6, 8):
            raise ValueError(f"bad hex color: {value}")
        r, g, b = (int(h[i : i + 2], 16) / 255 for i in (0, 2, 4))
        a = int(h[6:8], 16) / 255 if len(h) == 8 else 1.0
        return r, g, b, a
    m = re.fullmatch(r"rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*(?:,\s*([\d.]+)\s*)?\)", value)
    if not m:
        raise ValueError(f"unsupported color: {value}")
    r, g, b = (float(m.group(i)) / 255 for i in (1, 2, 3))
    a = float(m.group(4)) if m.group(4) is not None else 1.0
    return r, g, b, a


def composite(fg: str, bg: str) -> tuple[float, float, float]:
    """Alpha-composite fg over an opaque bg."""
    fr, fg_, fb, fa = parse_color(fg)
    br, bg_, bb, _ = parse_color(bg)
    return (fr * fa + br * (1 - fa), fg_ * fa + bg_ * (1 - fa), fb * fa + bb * (1 - fa))


def luminance(rgb: tuple[float, float, float]) -> float:
    def ch(v: float) -> float:
        return v / 12.92 if v <= 0.03928 else ((v + 0.055) / 1.055) ** 2.4

    r, g, b = (ch(v) for v in rgb)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def ratio(fg: str, bg: str, base: str | None = None) -> float:
    """Contrast of fg on bg. If bg is translucent it is composited over `base` first."""
    bg_rgb = composite(bg, base) if base else parse_color(bg)[:3]
    bg_hex = "#%02X%02X%02X" % tuple(round(c * 255) for c in bg_rgb)
    fg_rgb = composite(fg, bg_hex)
    la, lb = sorted((luminance(fg_rgb), luminance(bg_rgb)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


def rules(t: dict, mode: str = "light") -> list[tuple[str, str, str | None, float, str]]:
    """(fg_key, bg_key, base_key, threshold, label) for one theme's tokens."""
    out: list[tuple[str, str, str | None, float, str]] = []
    surfaces = ["bgCanvas", "bgSidebar", "bgElevated"]
    for fg in ("textPrimary", "textSecondary", "accentText"):
        for bg in surfaces:
            out.append((fg, bg, None, TEXT, "text"))
        for bg in surfaces:
            out.append((fg, "accentSoft", bg, TEXT, "text"))
    out.append(("topbarText", "topbarBg", None, TEXT, "text"))
    out.append(("onAccent", "accent", None, TEXT, "text"))
    out.append(("diffAddFg", "diffAddBg", "bgElevated", TEXT, "text"))
    out.append(("diffDelFg", "diffDelBg", "bgElevated", TEXT, "text"))
    for fg in ("diffAddFg", "diffDelFg"):
        for bg in surfaces:
            out.append((fg, bg, None, TEXT, "text"))
    out.append(("topbarMcpFg", "topbarMcpBg", "topbarBg", TEXT, "text"))
    out.append(("paperInk", "paperBg", None, TEXT, "text"))
    out.append(("paperMuted", "paperBg", None, TEXT, "text"))
    for bg in surfaces:
        out.append(("borderControl", bg, None, NON_TEXT, "non-text"))
    for fg in ("fmtDoc", "fmtSheet", "fmtDeck"):
        for bg in surfaces:
            out.append((fg, bg, None, NON_TEXT, "non-text"))
    for i in range(len(t.get("chart", []))):
        out.append((f"chart[{i}]", "bgElevated", None, NON_TEXT, "non-text"))
        out.append((f"chart[{i}]", "bgCanvas", None, NON_TEXT, "non-text"))
    return out


def get(t: dict, key: str) -> str:
    m = re.fullmatch(r"(\w+)\[(\d+)\]", key)
    if m:
        return t[m.group(1)][int(m.group(2))]
    return t[key]


def _lin(v: float) -> float:
    return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4


def lab(color: str, sim: str | None = None) -> tuple[float, float, float]:
    """CIE L*a*b* (D65) of an opaque color, optionally after color-vision-deficiency simulation."""
    r, g, b, _ = parse_color(color)
    v = [_lin(r), _lin(g), _lin(b)]
    if sim:
        m = CVD[sim]
        v = [max(0.0, min(1.0, sum(m[i][j] * v[j] for j in range(3)))) for i in range(3)]
    r, g, b = v
    x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047
    y = (0.2126 * r + 0.7152 * g + 0.0722 * b)
    z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883

    def f(t: float) -> float:
        return t ** (1 / 3) if t > 0.008856 else 7.787 * t + 16 / 116

    return 116 * f(y) - 16, 500 * (f(x) - f(y)), 200 * (f(y) - f(z))


def chart_checks(chart: list[str]) -> list[tuple[bool, str, float, float]]:
    """(ok, label, worst dE, threshold) for normal vision and each CVD simulation."""
    out = []
    for sim, thr in ((None, CHART_DE), ("protan", CHART_DE_CVD), ("deutan", CHART_DE_CVD)):
        labs = [lab(c, sim) for c in chart]
        worst, i, j = min(
            (sum((p - q) ** 2 for p, q in zip(labs[a], labs[b])) ** 0.5, a, b)
            for a, b in itertools.combinations(range(len(chart)), 2)
        )
        out.append((worst >= thr, f"chart dE {sim or 'normal'} (worst chart[{i}]/chart[{j}])", worst, thr))
    return out


FORBIDDEN_PROTOTYPE_RES = (
    ("CSS text color uses fill-only --rf-accent instead of --rf-accent-text", re.compile(r"(?<![-\w])color\s*:[^;<>]*var\(--rf-accent\)")),
    ("SVG <text> fill uses fill-only --rf-accent instead of --rf-accent-text", re.compile(r"<text\b[^>]*\bfill=[^>]*var\(--rf-accent\)")),
    ("CSS text color uses non-text --rf-fmt-*/--rf-chart-* (<4.5:1); use dot + --rf-text-primary", re.compile(r"(?<![-\w])color\s*:[^;<>]*var\(--rf-(?:fmt|chart)-[a-z0-9-]+\)")),
    ("SVG <text> fill uses non-text --rf-fmt-*/--rf-chart-* (<4.5:1); use --rf-text-primary", re.compile(r"<text\b[^>]*\bfill=[^>]*var\(--rf-(?:fmt|chart)-[a-z0-9-]+\)")),
    ("Dynamic JS var(${...}) on text color/fill risks non-text token bypass", re.compile(r"(?:(?<![-\w])color\s*:|<text\b[^>]*\bfill=)[^;<>]*var\(\s*\$\{")),
    ("Font size below 12px minimum invariant (UI blueprint §4)", re.compile(r"\btext-\[(?:[0-9]|1[01])px\]|font-size\s*:\s*(?:[0-9]|1[01])px\b")),
)


def check_html_prototypes(root: Path) -> int:
    """Fail if any docs/**/*.html prototype violates text-token contrast, min 12px, active selection ring, or WAI-ARIA dialog/tablist invariants."""
    failures = 0
    docs_dir = root / "docs"
    if not docs_dir.exists():
        return 0
    for html_path in sorted(docs_dir.rglob("*.html")):
        txt = html_path.read_text(encoding="utf-8")
        for lineno, line in enumerate(txt.splitlines(), start=1):
            for label, pattern in FORBIDDEN_PROTOTYPE_RES:
                if pattern.search(line):
                    failures += 1
                    print(f"[FAIL] {html_path.relative_to(root)}:{lineno} — {label}")
        if re.search(r"\.rf-(?:cell-selected|node-active|inspect-outline)\b[^}]*var\(--rf-accent\)", txt, flags=re.S):
            failures += 1
            print(f"[FAIL] {html_path.relative_to(root)} — active selection ring/border uses fill-only --rf-accent (<3:1 on light themes); use --rf-accent-text")
        tablists = len(re.findall(r'role="tablist"', txt))
        tabs = len(re.findall(r'role="tab"', txt))
        if tablists and tabs < tablists:
            failures += 1
            print(f"[FAIL] {html_path.relative_to(root)} — {tablists} role='tablist' container(s) but only {tabs} role='tab' item(s)")
        for modal_fn in re.findall(r"function\s+(render(?:DiffModal|BrandModal|PrintModal|PresentationOverlay))\s*\(", txt):
            fn_pos = txt.find(f"function {modal_fn}")
            next_fn = txt.find("\n    function ", fn_pos + 1)
            fn_body = txt[fn_pos : next_fn if next_fn != -1 else len(txt)]
            if 'role="dialog"' not in fn_body or 'aria-modal="true"' not in fn_body:
                failures += 1
                print(f"[FAIL] {html_path.relative_to(root)} — {modal_fn}() missing role='dialog' aria-modal='true'")
    if not failures:
        print("[PASS] HTML prototypes — 0 forbidden/dynamic non-text token usages, 0 <12px fonts & valid ARIA tablist/dialog roles")
    return failures


def check(tokens_path: Path, report: bool = False, check_html: bool = True) -> int:
    data = json.loads(tokens_path.read_text(encoding="utf-8"))
    failures = 0
    default_light_id = data.get("defaults", {}).get("light", "lapis-sand")
    default_light_chart = data["themes"].get(default_light_id, {}).get("tokens", {}).get("chart", [])
    for theme_id, theme in data["themes"].items():
        t = theme["tokens"]
        rows = []
        for fg, bg, base, thr, kind in rules(t, theme.get("mode", "light")):
            try:
                r = ratio(get(t, fg), get(t, bg), get(t, base) if base else None)
            except KeyError as e:
                print(f"[FAIL] {theme_id}: missing token {e}")
                failures += 1
                continue
            ok = r >= thr
            if not ok:
                failures += 1
            bg_label = f"{bg} over {base}" if base else bg
            rows.append((ok, fg, bg_label, r, thr, kind))
        # Paper chart contrast: light themes verify own chart[i] on paperBg; dark themes remap to defaults.light chart[i] on paperBg (Contract 03 §1.2)
        paper_chart = default_light_chart if theme.get("mode") == "dark" else t.get("chart", [])
        for i, c_val in enumerate(paper_chart):
            r = ratio(c_val, t["paperBg"])
            ok = r >= NON_TEXT
            if not ok:
                failures += 1
            lbl = f"print-remap({default_light_id}).chart[{i}]" if theme.get("mode") == "dark" else f"chart[{i}]"
            rows.append((ok, lbl, "paperBg", r, NON_TEXT, "non-text"))
        for ok, label, de, thr in chart_checks(t.get("chart", [])):
            if not ok:
                failures += 1
            rows.append((ok, label, "-", de, thr, "dE"))
        bad = [x for x in rows if not x[0]]
        status = "PASS" if not bad else "FAIL"
        print(f"[{status}] {theme_id} ({theme.get('mode')}, {theme.get('tier')}) — {len(rows) - len(bad)}/{len(rows)} checks")
        for ok, fg, bg, r, thr, kind in rows:
            if not ok or report:
                mark = "  ok " if ok else "  !! "
                where = fg if kind == "dE" else f"{fg} on {bg}"
                print(f"{mark}{where}: {r:.2f} (min {thr}, {kind})")
    if check_html and tokens_path.resolve() == DEFAULT_TOKENS.resolve():
        failures += check_html_prototypes(ROOT)
    if failures:
        print(f"\n{failures} check(s) failed (WCAG 2.x AA / chart dE / prototype tokens, ADR-0009).")
        return 1
    print("\nAll themes and HTML prototypes pass WCAG 2.x AA contrast and chart distinguishability checks.")
    return 0


if __name__ == "__main__":
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    path = Path(args[0]) if args else DEFAULT_TOKENS
    sys.exit(check(path, report="--report" in sys.argv, check_html="--tokens-only" not in sys.argv))

