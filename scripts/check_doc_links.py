#!/usr/bin/env python3
"""CI gate for relative links + #anchor fragments (Markdown & HTML) and brand SVG hygiene/ID isolation."""
from __future__ import annotations

import re
import sys
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MD_LINK = re.compile(r"\[[^\]]*\]\(([^)\s]+)\)")
HTML_TAG_ATTR = re.compile(
    r"<(?:img|script|link|a|source)\b[^>]*?\b(?:src|href)\s*=\s*[\"']([^\"']+)[\"']",
    re.I | re.S,
)
HTML_ID_ATTR = re.compile(r"\bid\s*=\s*[\"']([^\"']+)[\"']", re.I)
MD_HEADING = re.compile(r"^\s{0,3}#{1,6}\s+(.+?)\s*$", re.M)
SCRIPT_BODY = re.compile(r"(<script\b[^>]*>).*?(</script>)", re.I | re.S)
STYLE_BLOCK = re.compile(r"<style\b[^>]*>.*?</style>", re.I | re.S)
SVG_ID = re.compile(r"\bid\s*=\s*[\"']([^\"']+)[\"']")
SVG_TEXT = re.compile(r"<text\b", re.I)
SCHEME = re.compile(r"^[a-z][a-z0-9+.-]*:", re.I)
SKIP_DIRS = {".git", "node_modules", "target", "__pycache__"}

_ANCHOR_CACHE: dict[Path, set[str]] = {}


def github_slug(heading: str) -> str:
    """Approximate GitHub Markdown heading slug (preserving Unicode letters/marks/digits)."""
    text = re.sub(r"<[^>]+>", "", heading)
    text = re.sub(r"`([^`]*)`", r"\1", text).strip().lower()
    out: list[str] = []
    for ch in text:
        if ch in (" ", "-"):
            out.append("-")
        elif ch == "_":
            out.append("_")
        else:
            cat = unicodedata.category(ch)
            if cat[0] in ("L", "M", "N"):
                out.append(ch)
    return "".join(out).strip("-")


def collect_anchors(target_file: Path) -> set[str]:
    cached = _ANCHOR_CACHE.get(target_file)
    if cached is not None:
        return cached
    raw = target_file.read_text(encoding="utf-8")
    anchors = set(HTML_ID_ATTR.findall(raw))
    if target_file.suffix.lower() == ".md":
        no_fenced = re.sub(r"```.*?```", "", raw, flags=re.S)
        counts: dict[str, int] = {}
        for h in MD_HEADING.findall(no_fenced):
            slug = github_slug(h)
            if not slug:
                continue
            idx = counts.get(slug, 0)
            counts[slug] = idx + 1
            anchors.add(slug if idx == 0 else f"{slug}-{idx}")
    _ANCHOR_CACHE[target_file] = anchors
    return anchors


def parse_relative_target(raw: str) -> tuple[str | None, str | None]:
    """Return (rel_file_path_or_empty_for_same_file, fragment_or_None)."""
    target = raw.strip()
    if (
        not target
        or target.startswith("//")
        or "${" in target
        or "{{" in target
        or SCHEME.match(target)
    ):
        return None, None
    path_part, sep, frag_part = target.partition("#")
    clean_path = path_part.split("?", 1)[0].strip()
    frag = frag_part.strip() if sep and frag_part.strip() else None
    return clean_path, frag


def verify_target(src_file: Path, raw: str, kind: str) -> str | None:
    rel, frag = parse_relative_target(raw)
    if rel is None and frag is None:
        return None
    dest = src_file if not rel else (src_file.parent / rel).resolve()
    if not dest.exists():
        return f"{src_file.relative_to(ROOT)}: broken {kind} -> {raw}"
    if frag and dest.is_file() and dest.suffix.lower() in {".md", ".html"}:
        if frag not in collect_anchors(dest):
            return f"{src_file.relative_to(ROOT)}: missing #{frag} anchor in {dest.relative_to(ROOT)} ({raw})"
    return None


def check_markdown_files() -> list[str]:
    errors: list[str] = []
    for md in sorted(ROOT.rglob("*.md")):
        if SKIP_DIRS & set(md.relative_to(ROOT).parts):
            continue
        raw = md.read_text(encoding="utf-8")
        no_fenced = re.sub(r"```.*?```", "", raw, flags=re.S)
        for target in MD_LINK.findall(no_fenced):
            err = verify_target(md, target, "Markdown link")
            if err:
                errors.append(err)
        no_inline_code = re.sub(r"`[^`\n]*`", "", no_fenced)
        for target in HTML_TAG_ATTR.findall(no_inline_code):
            err = verify_target(md, target, "HTML asset/link")
            if err:
                errors.append(err)
    return errors


def check_html_files() -> list[str]:
    errors: list[str] = []
    docs_dir = ROOT / "docs"
    if not docs_dir.exists():
        return errors
    for html in sorted(docs_dir.rglob("*.html")):
        if SKIP_DIRS & set(html.relative_to(ROOT).parts):
            continue
        raw = html.read_text(encoding="utf-8")
        stripped = SCRIPT_BODY.sub(r"\1\2", raw)
        stripped = STYLE_BLOCK.sub("", stripped)
        for target in HTML_TAG_ATTR.findall(stripped):
            if target.strip().startswith("#"):
                # Allow internal SVG <use href="#..."> or intra-prototype hashes verified against full HTML
                frag = target.strip()[1:]
                if frag and frag not in collect_anchors(html):
                    errors.append(f"{html.relative_to(ROOT)}: missing internal #{frag} id")
                continue
            err = verify_target(html, target, "HTML src/href")
            if err:
                errors.append(err)
    return errors


def check_brand_svgs() -> list[str]:
    errors: list[str] = []
    svg_dir = ROOT / "assets" / "branding" / "svg"
    if not svg_dir.exists():
        return errors
    seen_ids: dict[str, str] = {}
    for svg in sorted(svg_dir.glob("*.svg")):
        rel_name = str(svg.relative_to(ROOT))
        text = svg.read_text(encoding="utf-8")
        if svg.name.startswith("wordmark-") and SVG_TEXT.search(text):
            errors.append(f"{rel_name}: wordmark SVG must use outlined <path>, found <text>")
        local_ids: set[str] = set()
        for svg_id in SVG_ID.findall(text):
            if svg_id in local_ids:
                errors.append(f"{rel_name}: duplicate internal SVG id='{svg_id}'")
            local_ids.add(svg_id)
            prev = seen_ids.get(svg_id)
            if prev and prev != rel_name:
                errors.append(
                    f"{rel_name}: SVG id='{svg_id}' collides with {prev} (namespace <defs> IDs)"
                )
            else:
                seen_ids[svg_id] = rel_name
    return errors


def main() -> int:
    errors = [*check_markdown_files(), *check_html_files(), *check_brand_svgs()]
    for err in errors:
        print(err)
    if errors:
        print(f"FAIL: {len(errors)} link/anchor/SVG hygiene issue(s) found.")
        return 1
    print("All Markdown/HTML relative links & #anchors resolve and brand SVG IDs are globally isolated.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
