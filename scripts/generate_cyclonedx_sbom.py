#!/usr/bin/env python3
"""Generate a deterministic CycloneDX 1.5 JSON SBOM for RabenFolio lockfiles.

Pure Python 3.11+ standard library implementation parsing:
- Root `Cargo.lock` (always)
- `apps/desktop/src-tauri/Cargo.lock` (when `--scope desktop`)
- `apps/desktop/package-lock.json` lockfile v3 (when `--scope desktop`)
"""

from __future__ import annotations

import argparse
import base64
import datetime as dt
import hashlib
import json
import os
import sys
import tomllib
import uuid
from pathlib import Path
from urllib.parse import quote


def resolve_timestamp() -> str:
    raw = os.environ.get("SOURCE_DATE_EPOCH", "").strip()
    if raw:
        secs = int(raw)
        return dt.datetime.fromtimestamp(secs, tz=dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    return dt.datetime.now(tz=dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def read_workspace_version(root: Path) -> str:
    cargo_toml = root / "Cargo.toml"
    if cargo_toml.exists():
        data = tomllib.loads(cargo_toml.read_text(encoding="utf-8"))
        ver = data.get("workspace", {}).get("package", {}).get("version")
        if isinstance(ver, str) and ver.strip():
            return ver.strip()
    return "0.1.0"


def cargo_purl(name: str, version: str) -> str:
    return f"pkg:cargo/{quote(name, safe='-_.')}@{quote(version, safe='-_.+')}"


def npm_purl(name: str, version: str) -> str:
    if name.startswith("@") and "/" in name:
        scope, pkg = name.split("/", 1)
        encoded = f"{quote(scope, safe='-_.')}/{quote(pkg, safe='-_.')}"
    else:
        encoded = quote(name, safe="-_.")
    return f"pkg:npm/{encoded}@{quote(version, safe='-_.+')}"


def parse_cargo_lock(path: Path, seen: dict[str, dict]) -> int:
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    added = 0
    for pkg in data.get("package", []):
        name = pkg.get("name")
        version = pkg.get("version")
        if not name or not version:
            continue
        purl = cargo_purl(name, version)
        if purl in seen:
            continue
        comp: dict = {
            "type": "library",
            "bom-ref": purl,
            "name": name,
            "version": version,
            "purl": purl,
        }
        checksum = pkg.get("checksum")
        if isinstance(checksum, str) and len(checksum) == 64:
            comp["hashes"] = [{"alg": "SHA-256", "content": checksum.lower()}]
        seen[purl] = comp
        added += 1
    return added


def decode_npm_sha512(integrity: str) -> str | None:
    if not integrity.startswith("sha512-"):
        return None
    b64 = integrity.removeprefix("sha512-").strip()
    try:
        return base64.b64decode(b64).hex()
    except Exception:
        return None


def parse_npm_lock(path: Path, seen: dict[str, dict], include_dev: bool) -> int:
    data = json.loads(path.read_text(encoding="utf-8"))
    packages = data.get("packages", {})
    if not isinstance(packages, dict):
        return 0
    added = 0
    for key, meta in packages.items():
        if not key or not isinstance(meta, dict):
            continue
        if not include_dev and meta.get("dev") is True:
            continue
        version = meta.get("version")
        if not isinstance(version, str) or not version:
            continue
        name = meta.get("name")
        if not isinstance(name, str) or not name:
            marker = "node_modules/"
            idx = key.rfind(marker)
            name = key[idx + len(marker) :] if idx != -1 else key
        purl = npm_purl(name, version)
        if purl in seen:
            continue
        comp: dict = {
            "type": "library",
            "bom-ref": purl,
            "name": name,
            "version": version,
            "purl": purl,
        }
        if isinstance(meta.get("license"), str) and meta["license"]:
            comp["licenses"] = [{"expression": meta["license"]}]
        integrity = meta.get("integrity")
        if isinstance(integrity, str):
            sha512 = decode_npm_sha512(integrity)
            if sha512:
                comp["hashes"] = [{"alg": "SHA-512", "content": sha512}]
        seen[purl] = comp
        added += 1
    return added


def deterministic_serial(components: list[dict], scope: str, version: str) -> str:
    digest = hashlib.sha256()
    digest.update(f"rabenfolio:{scope}:{version}\n".encode("utf-8"))
    for comp in components:
        digest.update(comp["bom-ref"].encode("utf-8"))
        digest.update(b"\n")
    return f"urn:uuid:{uuid.UUID(bytes=digest.digest()[:16])}"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--scope",
        choices=["open-core", "desktop"],
        default="desktop",
        help="Lockfile scope to include (default: desktop).",
    )
    parser.add_argument(
        "--version",
        default=None,
        help="Application version for metadata.component.version.",
    )
    parser.add_argument(
        "--output",
        type=Path,
        required=True,
        help="Destination path for CycloneDX 1.5 JSON output.",
    )
    parser.add_argument(
        "--include-dev",
        action="store_true",
        help="Include npm devDependencies in desktop SBOM.",
    )
    args = parser.parse_args()

    root = Path(__file__).resolve().parent.parent
    version = args.version or read_workspace_version(root)
    seen: dict[str, dict] = {}

    root_lock = root / "Cargo.lock"
    if not root_lock.exists():
        print(f"ERROR: missing {root_lock}", file=sys.stderr)
        return 2
    cargo_count = parse_cargo_lock(root_lock, seen)

    npm_count = 0
    if args.scope == "desktop":
        desktop_lock = root / "apps" / "desktop" / "src-tauri" / "Cargo.lock"
        if desktop_lock.exists():
            cargo_count += parse_cargo_lock(desktop_lock, seen)
        pkg_lock = root / "apps" / "desktop" / "package-lock.json"
        if pkg_lock.exists():
            npm_count = parse_npm_lock(pkg_lock, seen, include_dev=args.include_dev)

    components = sorted(seen.values(), key=lambda c: c["bom-ref"])
    if not components:
        print("ERROR: generated SBOM has zero components", file=sys.stderr)
        return 1
    bom_refs = [c["bom-ref"] for c in components]
    if len(bom_refs) != len(set(bom_refs)):
        print("ERROR: duplicate bom-ref detected in SBOM", file=sys.stderr)
        return 1
    if args.scope == "desktop" and (cargo_count == 0 or npm_count == 0):
        print(
            f"ERROR: desktop SBOM must include both cargo and npm components (got cargo={cargo_count}, npm={npm_count})",
            file=sys.stderr,
        )
        return 1

    bom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": deterministic_serial(components, args.scope, version),
        "version": 1,
        "metadata": {
            "timestamp": resolve_timestamp(),
            "tools": [
                {
                    "vendor": "RabenFolio",
                    "name": "generate_cyclonedx_sbom.py",
                    "version": "1.0.0",
                }
            ],
            "component": {
                "type": "application",
                "name": "RabenFolio",
                "version": version,
            },
        },
        "components": components,
    }

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(bom, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    print(
        json.dumps(
            {
                "status": "OK",
                "scope": args.scope,
                "version": version,
                "cargo_components": cargo_count,
                "npm_components": npm_count,
                "total_components": len(components),
                "output": str(args.output),
            },
            indent=2,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
