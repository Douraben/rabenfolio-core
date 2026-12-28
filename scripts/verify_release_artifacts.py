#!/usr/bin/env python3
"""Verify release artifact size envelopes, CycloneDX 1.5 SBOM integrity, and SHA-256 sums.

Enforces Contract 03 §2.2 & ADR-0013:
- `raben` CLI binary: Stretch <= 35 MiB, Ceiling <= 60 MiB
- Single-arch desktop installers (`.msi`, `.exe`, `.deb`, `.dmg`): Stretch <= 45 MiB, Ceiling <= 60 MiB (macOS Universal <= 110 MiB via `--desktop-ceiling-mb`)
- Self-contained Linux `.AppImage` (bundles GTK/WebKit runtime libs): Ceiling <= 140 MiB
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path

MIB = 1024 * 1024
DESKTOP_EXTENSIONS = {".dmg", ".msi", ".exe", ".appimage", ".deb", ".rpm", ".flatpak"}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def validate_sbom(path: Path) -> dict:
    if not path.exists():
        raise ValueError(f"SBOM file not found: {path}")
    data = json.loads(path.read_text(encoding="utf-8"))
    if data.get("bomFormat") != "CycloneDX":
        raise ValueError(f"invalid bomFormat: {data.get('bomFormat')!r}")
    if data.get("specVersion") != "1.5":
        raise ValueError(f"invalid specVersion: {data.get('specVersion')!r}")
    comp = data.get("metadata", {}).get("component", {})
    if comp.get("name") != "RabenFolio":
        raise ValueError(f"unexpected metadata.component.name: {comp.get('name')!r}")
    components = data.get("components")
    if not isinstance(components, list) or len(components) < 10:
        count = len(components) if isinstance(components, list) else 0
        raise ValueError(f"SBOM appears empty or placeholder (components={count} < 10)")
    refs = [c.get("bom-ref") for c in components if isinstance(c, dict)]
    if len(refs) != len(set(refs)):
        raise ValueError("SBOM contains duplicate bom-ref values")
    return {
        "path": str(path),
        "components": len(components),
        "sha256": sha256_file(path),
    }


def check_artifact(
    path: Path,
    kind: str,
    stretch_mb: float,
    ceiling_mb: float,
    errors: list[str],
    warnings: list[str],
) -> dict:
    if not path.exists():
        errors.append(f"missing {kind} artifact: {path}")
        return {"path": str(path), "kind": kind, "error": "missing"}
    size_bytes = path.stat().st_size
    size_mb = size_bytes / MIB
    status = "PASS"
    if size_mb > ceiling_mb:
        status = "FAIL"
        errors.append(
            f"{kind} artifact {path.name} is {size_mb:.2f} MiB, exceeding ceiling {ceiling_mb:.2f} MiB"
        )
    elif size_mb > stretch_mb:
        status = "WARN"
        warnings.append(
            f"{kind} artifact {path.name} is {size_mb:.2f} MiB (above stretch target {stretch_mb:.2f} MiB, within ceiling {ceiling_mb:.2f} MiB)"
        )
    return {
        "path": str(path),
        "name": path.name,
        "kind": kind,
        "size_bytes": size_bytes,
        "size_mib": round(size_mb, 2),
        "status": status,
        "sha256": sha256_file(path),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli-bin", action="append", type=Path, default=[])
    parser.add_argument("--desktop-artifact", action="append", type=Path, default=[])
    parser.add_argument("--desktop-dir", type=Path, default=None)
    parser.add_argument("--sbom", type=Path, default=None)
    parser.add_argument("--checksums-out", type=Path, default=None)
    parser.add_argument("--cli-stretch-mb", type=float, default=35.0)
    parser.add_argument("--cli-ceiling-mb", type=float, default=60.0)
    parser.add_argument("--desktop-stretch-mb", type=float, default=45.0)
    parser.add_argument("--desktop-ceiling-mb", type=float, default=60.0)
    parser.add_argument("--appimage-ceiling-mb", type=float, default=140.0)
    args = parser.parse_args()

    errors: list[str] = []
    warnings: list[str] = []
    checked: list[dict] = []
    sbom_result: dict | None = None

    for cli_path in args.cli_bin:
        checked.append(
            check_artifact(
                cli_path,
                "cli",
                args.cli_stretch_mb,
                args.cli_ceiling_mb,
                errors,
                warnings,
            )
        )

    desktop_paths = list(args.desktop_artifact)
    if args.desktop_dir and args.desktop_dir.exists():
        for entry in sorted(args.desktop_dir.rglob("*")):
            if entry.is_file() and entry.suffix.lower() in DESKTOP_EXTENSIONS:
                desktop_paths.append(entry)

    for art_path in desktop_paths:
        is_appimage = art_path.suffix.lower() == ".appimage"
        ceiling = args.appimage_ceiling_mb if is_appimage else args.desktop_ceiling_mb
        stretch = min(args.desktop_stretch_mb, ceiling)
        checked.append(
            check_artifact(
                art_path,
                "desktop",
                stretch,
                ceiling,
                errors,
                warnings,
            )
        )

    if args.sbom is not None:
        try:
            sbom_result = validate_sbom(args.sbom)
        except Exception as exc:
            errors.append(f"SBOM validation failed: {exc}")

    checksum_lines: list[str] = []
    for item in checked:
        if "sha256" in item:
            checksum_lines.append(f"{item['sha256']}  {item['name']}")
    if sbom_result is not None:
        checksum_lines.append(f"{sbom_result['sha256']}  {args.sbom.name}")

    if args.checksums_out is not None and checksum_lines and not errors:
        args.checksums_out.parent.mkdir(parents=True, exist_ok=True)
        args.checksums_out.write_text("\n".join(checksum_lines) + "\n", encoding="utf-8")

    report = {
        "status": "PASS" if not errors else "FAIL",
        "artifacts": checked,
        "sbom": sbom_result,
        "warnings": warnings,
        "errors": errors,
    }
    print(json.dumps(report, indent=2))
    return 0 if not errors else 1


if __name__ == "__main__":
    raise SystemExit(main())
