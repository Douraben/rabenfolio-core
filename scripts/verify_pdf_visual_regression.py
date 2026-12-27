#!/usr/bin/env python3
"""Verify PDF -> PNG visual regression for deterministic Typst exports (Contract 04 §3).

Rasterizes reproducible `doc_report` and `sheet_table` PDFs with `pdftoppm` and compares
RGB pixel differences against committed golden PNG baselines (default threshold: 0.5%).
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image

SOURCE_DATE_EPOCH = "1700000000"
MIN_NON_WHITE_RATIO = 0.003


def run_cmd(cmd: list[str], env: dict[str, str]) -> subprocess.CompletedProcess[str]:
    proc = subprocess.run(cmd, env=env, text=True, capture_output=True)
    if proc.returncode != 0:
        raise RuntimeError(
            f"command failed ({proc.returncode}): {' '.join(cmd)}\n"
            f"stdout:\n{proc.stdout}\nstderr:\n{proc.stderr}"
        )
    return proc


def check_pdftoppm() -> str:
    pdftoppm = shutil.which("pdftoppm")
    if not pdftoppm:
        raise RuntimeError(
            "pdftoppm is required for PDF visual regression (install poppler / poppler-utils)."
        )
    return pdftoppm


def rasterize_pdf(pdftoppm: str, pdf_path: Path, out_prefix: Path, dpi: int) -> list[Path]:
    run_cmd([pdftoppm, "-png", "-r", str(dpi), str(pdf_path), str(out_prefix)], dict(os.environ))
    pages = sorted(out_prefix.parent.glob(f"{out_prefix.name}-*.png"))
    if not pages:
        raise RuntimeError(f"pdftoppm produced no PNG pages for {pdf_path}")
    return pages


def rgb_pixels(img: Image.Image):
    rgb = img.convert("RGB")
    # Pillow 12+ deprecates getdata() in favor of get_flattened_data(); Ubuntu 24.04 apt ships older Pillow.
    getter = getattr(rgb, "get_flattened_data", None)
    return getter() if getter is not None else rgb.getdata()


def non_white_ratio(img: Image.Image) -> float:
    data = rgb_pixels(img)
    total = len(data)
    if total == 0:
        return 0.0
    non_white = sum(1 for r, g, b in data if r < 245 or g < 245 or b < 245)
    return non_white / total


def pixel_diff_ratio(
    img_a: Image.Image,
    img_b: Image.Image,
    channel_tolerance: int,
) -> float:
    if img_a.size != img_b.size:
        raise RuntimeError(f"PNG dimension mismatch: {img_a.size} != {img_b.size}")
    data_a = rgb_pixels(img_a)
    data_b = rgb_pixels(img_b)
    total = len(data_a)
    if total == 0:
        return 0.0
    diff_pixels = 0
    for (r1, g1, b1), (r2, g2, b2) in zip(data_a, data_b):
        if (
            abs(r1 - r2) > channel_tolerance
            or abs(g1 - g2) > channel_tolerance
            or abs(b1 - b2) > channel_tolerance
        ):
            diff_pixels += 1
    return diff_pixels / total


def setup_workspace(raben_bin: Path, ws: Path, env: dict[str, str]) -> dict[str, str]:
    (ws / "data").mkdir(parents=True, exist_ok=True)
    (ws / "out").mkdir(parents=True, exist_ok=True)
    run_cmd([str(raben_bin), "init", "--workspace", str(ws)], env)

    sales_csv = (
        "region,label,revenue,units\n"
        "APAC,亚太 / ཨེ་ཤེ་ཡ,1200,12\n"
        "EMEA,欧洲 / ཡོ་རོབ,800,8\n"
        "AMER,美洲 / ཨ་མེ་རི་ཀ,650,7\n"
    )
    (ws / "data" / "sales.csv").write_text(sales_csv, encoding="utf-8", newline="\n")

    report_md = """---
title: Visual Regression Sample
author: RabenFolio CI
date: 2026-12-26
---

# Summary / 摘要 / བོད་ཡིག

Tibetan typography sample: ཨོཾ་མ་ཎི་པདྨེ་ཧཱུྃ

APAC revenue: {{raben: data/sales.csv | SELECT SUM(revenue) FROM self WHERE region = 'APAC' | format=currency:USD }}

```raben-view
source: data/sales.csv
sql: SELECT region, revenue FROM self ORDER BY revenue DESC
render: chart:bar
title: "Revenue by Region"
```
"""
    (ws / "report.md").write_text(report_md, encoding="utf-8", newline="\n")

    return {
        "doc_report": "report.md",
        "sheet_table": "data/sales.csv",
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    default_bin = Path("target/debug") / ("raben.exe" if os.name == "nt" else "raben")
    parser.add_argument(
        "--raben-bin",
        type=Path,
        default=default_bin,
        help="Path to the compiled raben CLI binary.",
    )
    parser.add_argument(
        "--baselines-dir",
        type=Path,
        default=Path("scripts/visual-baselines"),
        help="Directory storing golden PNG baseline images.",
    )
    parser.add_argument(
        "--threshold",
        type=float,
        default=0.005,
        help="Maximum allowed differing pixel ratio per page (default: 0.005 = 0.5%%).",
    )
    parser.add_argument(
        "--channel-tolerance",
        type=int,
        default=16,
        help="Per-channel RGB tolerance for anti-aliasing (0-255, default: 16).",
    )
    parser.add_argument(
        "--dpi",
        type=int,
        default=150,
        help="Rasterization DPI for pdftoppm (default: 150).",
    )
    parser.add_argument(
        "--update-baselines",
        action="store_true",
        help="Write newly rendered PNGs as the golden baselines.",
    )
    args = parser.parse_args()

    raben_bin = args.raben_bin.resolve()
    if not raben_bin.exists():
        print(
            f"ERROR: raben binary not found at {raben_bin}. Run `cargo build -p raben-cli` first.",
            file=sys.stderr,
        )
        return 2

    pdftoppm = check_pdftoppm()
    baselines_dir = args.baselines_dir.resolve()
    env = dict(os.environ)
    env["SOURCE_DATE_EPOCH"] = SOURCE_DATE_EPOCH

    pages_checked = 0
    max_diff = 0.0
    fixture_results: dict[str, dict] = {}

    with tempfile.TemporaryDirectory(prefix="raben-pdf-vis-") as tmp:
        ws = Path(tmp)
        fixtures = setup_workspace(raben_bin, ws, env)

        for name, input_rel in fixtures.items():
            pdf_1 = ws / "out" / f"{name}-1.pdf"
            pdf_2 = ws / "out" / f"{name}-2.pdf"
            for pdf_out in (pdf_1, pdf_2):
                rel_out = pdf_out.relative_to(ws).as_posix()
                run_cmd(
                    [
                        str(raben_bin),
                        "deck",
                        "--workspace",
                        str(ws),
                        "export-pdf",
                        input_rel,
                        rel_out,
                        "--reproducible",
                        "--strict",
                    ],
                    env,
                )

            pages_1 = rasterize_pdf(pdftoppm, pdf_1, ws / "out" / f"{name}-r1", args.dpi)
            pages_2 = rasterize_pdf(pdftoppm, pdf_2, ws / "out" / f"{name}-r2", args.dpi)
            if len(pages_1) != len(pages_2):
                raise RuntimeError(
                    f"{name}: non-deterministic page count ({len(pages_1)} != {len(pages_2)})"
                )

            page_diffs: list[float] = []
            for idx, (p1, p2) in enumerate(zip(pages_1, pages_2), start=1):
                with Image.open(p1) as img1, Image.open(p2) as img2:
                    self_diff = pixel_diff_ratio(img1, img2, channel_tolerance=0)
                    if self_diff > 0.0:
                        raise RuntimeError(
                            f"{name} page {idx}: self-determinism pixel diff {self_diff:.6%}"
                        )
                    ink = non_white_ratio(img1)
                    if ink < MIN_NON_WHITE_RATIO:
                        raise RuntimeError(
                            f"{name} page {idx}: page looks blank (non-white ratio {ink:.4%} < {MIN_NON_WHITE_RATIO:.4%})"
                        )

                    baseline_path = baselines_dir / f"{name}-page-{idx}.png"
                    if args.update_baselines:
                        baselines_dir.mkdir(parents=True, exist_ok=True)
                        shutil.copy2(p1, baseline_path)
                        page_diffs.append(0.0)
                    else:
                        if not baseline_path.exists():
                            raise RuntimeError(
                                f"missing golden baseline {baseline_path}; run with --update-baselines"
                            )
                        with Image.open(baseline_path) as golden:
                            diff = pixel_diff_ratio(img1, golden, args.channel_tolerance)
                        page_diffs.append(diff)
                        max_diff = max(max_diff, diff)
                        if diff > args.threshold:
                            print(
                                f"FAIL: {name} page {idx} diff {diff:.4%} exceeds threshold {args.threshold:.4%}",
                                file=sys.stderr,
                            )
                            return 1

                pages_checked += 1

            if not args.update_baselines:
                extra = sorted(baselines_dir.glob(f"{name}-page-*.png"))
                if len(extra) != len(pages_1):
                    raise RuntimeError(
                        f"{name}: baseline page count {len(extra)} != rendered {len(pages_1)}"
                    )

            fixture_results[name] = {
                "pages": len(pages_1),
                "max_diff_ratio": max(page_diffs, default=0.0),
            }

    summary = {
        "status": "UPDATED" if args.update_baselines else "PASS",
        "fixtures": fixture_results,
        "pages_checked": pages_checked,
        "max_diff_ratio": round(max_diff, 6),
        "threshold": args.threshold,
        "channel_tolerance": args.channel_tolerance,
        "dpi": args.dpi,
    }
    print(json.dumps(summary, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
