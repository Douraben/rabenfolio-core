#!/usr/bin/env python3
"""Verify reproducible cross-platform export consistency for RabenFolio CLI (Phase 1.5).

Uses only the Python standard library so it runs identically on Linux, macOS, and Windows.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import subprocess
import sys
import tempfile
from pathlib import Path

SOURCE_DATE_EPOCH = "1700000000"


def run_cmd(cmd: list[str], env: dict[str, str]) -> subprocess.CompletedProcess[str]:
    proc = subprocess.run(cmd, env=env, text=True, capture_output=True)
    if proc.returncode != 0:
        raise RuntimeError(
            f"command failed ({proc.returncode}): {' '.join(cmd)}\n"
            f"stdout:\n{proc.stdout}\nstderr:\n{proc.stderr}"
        )
    return proc


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def parse_last_json(text: str) -> dict:
    for line in reversed(text.strip().splitlines()):
        line = line.strip()
        if line.startswith("{") and line.endswith("}"):
            return json.loads(line)
    return json.loads(text)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    default_bin = Path("target/debug") / ("raben.exe" if os.name == "nt" else "raben")
    parser.add_argument(
        "--raben-bin",
        type=Path,
        default=default_bin,
        help="Path to the compiled raben CLI binary.",
    )
    args = parser.parse_args()

    raben_bin = args.raben_bin.resolve()
    if not raben_bin.exists():
        print(
            f"ERROR: raben binary not found at {raben_bin}. Run `cargo build -p raben-cli` first.",
            file=sys.stderr,
        )
        return 2

    env = dict(os.environ)
    env["SOURCE_DATE_EPOCH"] = SOURCE_DATE_EPOCH

    with tempfile.TemporaryDirectory(prefix="raben-xplat-") as tmp:
        ws = Path(tmp)
        (ws / "data").mkdir(parents=True, exist_ok=True)
        (ws / "out").mkdir(parents=True, exist_ok=True)

        run_cmd([str(raben_bin), "init", "--workspace", str(ws)], env)

        (ws / "data" / "sales.csv").write_text(
            "region,revenue\nAPAC,1200\nEMEA,800\nAMER,650\n",
            encoding="utf-8",
            newline="\n",
        )

        report_md = """---
title: Cross-Platform Export Sample
author: RabenFolio CI
date: 2026-12-26
params:
  region: "APAC"
---

# Summary / 摘要 / བོད་ཡིག

Tibetan sample: ཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ

APAC revenue: {{raben: data/sales.csv | SELECT SUM(revenue) FROM self WHERE region = $region | format=currency:USD }}

```raben-view
source: data/sales.csv
sql: SELECT region, revenue FROM self ORDER BY revenue DESC
render: chart:bar
title: "Revenue by Region"
```
"""
        (ws / "report.md").write_text(report_md, encoding="utf-8", newline="\n")

        slides_md = """---
title: Cross-Platform Slides
mode: slides
---

# Slide One

Quarterly Overview

---

# Slide Two

Next Steps
"""
        (ws / "slides.md").write_text(slides_md, encoding="utf-8", newline="\n")

        # 1. Reproducible HTML report built twice -> byte-for-byte identical SHA-256.
        out_html_1 = ws / "out" / "report.html"
        out_html_2 = ws / "out" / "report-2.html"
        run_cmd(
            [
                str(raben_bin),
                "deck",
                "--workspace",
                str(ws),
                "build",
                "report.md",
                "out/report.html",
                "--reproducible",
                "--strict",
            ],
            env,
        )
        run_cmd(
            [
                str(raben_bin),
                "deck",
                "--workspace",
                str(ws),
                "build",
                "report.md",
                "out/report-2.html",
                "--reproducible",
                "--strict",
            ],
            env,
        )
        html_1_sha = sha256_file(out_html_1)
        html_2_sha = sha256_file(out_html_2)
        if html_1_sha != html_2_sha:
            raise RuntimeError(
                f"non-deterministic HTML export: {html_1_sha} != {html_2_sha}"
            )
        html_text = out_html_1.read_text(encoding="utf-8")
        if "data-raben-cite=" not in html_text:
            raise RuntimeError("report.html missing data-raben-cite lineage attribute")
        if "default-src 'none'" not in html_text:
            raise RuntimeError("report.html missing strict default-src 'none' CSP")

        # 2. Slides HTML with nonce-protected offline runtime.
        out_slides = ws / "out" / "slides.html"
        run_cmd(
            [
                str(raben_bin),
                "deck",
                "--workspace",
                str(ws),
                "build",
                "slides.md",
                "out/slides.html",
                "--reproducible",
                "--strict",
            ],
            env,
        )
        slides_text = out_slides.read_text(encoding="utf-8")
        if "rf-slide" not in slides_text:
            raise RuntimeError("slides.html missing .rf-slide sections")
        if "<script nonce=" not in slides_text:
            raise RuntimeError("slides.html missing nonce-protected runtime script")
        slides_sha = sha256_file(out_slides)

        # 3. Embedded Typst PDF export run twice -> verify %PDF-, page count, and byte size stability.
        pdf_1 = run_cmd(
            [
                str(raben_bin),
                "deck",
                "--workspace",
                str(ws),
                "export-pdf",
                "report.md",
                "out/report.pdf",
                "--reproducible",
                "--strict",
            ],
            env,
        )
        pdf_2 = run_cmd(
            [
                str(raben_bin),
                "deck",
                "--workspace",
                str(ws),
                "export-pdf",
                "report.md",
                "out/report-2.pdf",
                "--reproducible",
                "--strict",
            ],
            env,
        )
        pdf_path_1 = ws / "out" / "report.pdf"
        pdf_path_2 = ws / "out" / "report-2.pdf"
        pdf_bytes_1 = pdf_path_1.read_bytes()
        pdf_bytes_2 = pdf_path_2.read_bytes()
        if not pdf_bytes_1.startswith(b"%PDF-"):
            raise RuntimeError("report.pdf does not start with %PDF- header")
        meta_1 = parse_last_json(pdf_1.stdout)
        meta_2 = parse_last_json(pdf_2.stdout)
        pages_1 = meta_1.get("page_count")
        pages_2 = meta_2.get("page_count")
        if not isinstance(pages_1, int) or pages_1 < 1:
            raise RuntimeError(f"invalid PDF page_count: {meta_1}")
        if pages_1 != pages_2:
            raise RuntimeError(
                f"PDF page count diverged across runs: {pages_1} != {pages_2}"
            )
        if len(pdf_bytes_1) != len(pdf_bytes_2):
            raise RuntimeError(
                f"PDF byte length diverged across runs: {len(pdf_bytes_1)} != {len(pdf_bytes_2)}"
            )

        # 4. Workspace lineage check (strict JSON).
        out_html_2.unlink(missing_ok=True)
        check_proc = run_cmd(
            [
                str(raben_bin),
                "check",
                "--workspace",
                str(ws),
                "--strict",
                "--json",
            ],
            env,
        )
        check_json = json.loads(check_proc.stdout)
        report = check_json.get("report", check_json)
        citations_checked = report.get("citations_checked")
        is_clean = bool(check_json.get("ok", len(report.get("issues", [])) == 0))
        if not is_clean:
            raise RuntimeError(f"raben check failed: {check_json}")
        if not isinstance(citations_checked, int) or citations_checked < 2:
            raise RuntimeError(
                f"expected >= 2 citations checked, got {citations_checked}: {check_json}"
            )

        summary = {
            "platform": platform.system(),
            "arch": platform.machine(),
            "source_date_epoch": SOURCE_DATE_EPOCH,
            "report_html_sha256": html_1_sha,
            "slides_html_sha256": slides_sha,
            "pdf_bytes": len(pdf_bytes_1),
            "pdf_pages": pages_1,
            "citations_checked": citations_checked,
            "is_clean": is_clean,
        }
        print(json.dumps(summary, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
