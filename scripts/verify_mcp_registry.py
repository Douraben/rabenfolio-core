#!/usr/bin/env python3
"""Validate MCP Registry manifest (`server.json`) against Cargo.toml and `raben --schema`."""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

REQUIRED_KEYS = (
    "name",
    "description",
    "version",
    "repository",
    "protocols",
    "command",
    "args",
)


def read_workspace_version(cargo_toml: Path) -> str:
    text = cargo_toml.read_text(encoding="utf-8")
    in_ws_pkg = False
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("[") and stripped.endswith("]"):
            in_ws_pkg = stripped == "[workspace.package]"
            continue
        if in_ws_pkg:
            m = re.match(r'^version\s*=\s*"([^"]+)"', stripped)
            if m:
                return m.group(1)
    raise RuntimeError(f"failed to find [workspace.package].version in {cargo_toml}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--manifest",
        type=Path,
        default=Path("server.json"),
        help="Path to server.json manifest.",
    )
    parser.add_argument(
        "--cargo-toml",
        type=Path,
        default=Path("Cargo.toml"),
        help="Path to root Cargo.toml.",
    )
    parser.add_argument(
        "--raben-bin",
        type=Path,
        default=None,
        help="Optional path to compiled raben CLI binary for --schema parity checks.",
    )
    args = parser.parse_args()

    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    for key in REQUIRED_KEYS:
        if key not in manifest:
            raise RuntimeError(f"server.json missing required field: {key}")

    ws_version = read_workspace_version(args.cargo_toml)
    if manifest["version"] != ws_version:
        raise RuntimeError(
            f"server.json version ({manifest['version']}) != Cargo.toml workspace version ({ws_version})"
        )

    cli_args = manifest["args"]
    if not isinstance(cli_args, list) or "--write-mode" not in cli_args:
        raise RuntimeError("server.json args must explicitly include '--write-mode'")
    wm_idx = cli_args.index("--write-mode")
    if wm_idx + 1 >= len(cli_args) or cli_args[wm_idx + 1] != "review":
        raise RuntimeError(
            "server.json args must default '--write-mode' to 'review' (never 'auto')"
        )

    default_bin = Path("target/debug") / ("raben.exe" if os.name == "nt" else "raben")
    raben_bin = args.raben_bin if args.raben_bin is not None else (default_bin if default_bin.exists() else None)
    schema_stats = None
    if raben_bin is not None:
        proc = subprocess.run(
            [str(raben_bin), "--schema"],
            text=True,
            capture_output=True,
        )
        if proc.returncode != 0:
            raise RuntimeError(
                f"raben --schema failed ({proc.returncode}): {proc.stderr}"
            )
        schema = json.loads(proc.stdout)
        tools_count = len(schema.get("tools", []))
        err_count = len(schema.get("error_codes", []))
        warn_count = len(schema.get("warning_codes", []))
        if tools_count != 16:
            raise RuntimeError(f"expected 16 MCP tools in --schema, got {tools_count}")
        if err_count != 27:
            raise RuntimeError(f"expected 27 error_codes in --schema, got {err_count}")
        if warn_count != 7:
            raise RuntimeError(f"expected 7 warning_codes in --schema, got {warn_count}")
        schema_stats = {
            "tools": tools_count,
            "error_codes": err_count,
            "warning_codes": warn_count,
        }

    print(
        json.dumps(
            {
                "ok": True,
                "name": manifest["name"],
                "version": manifest["version"],
                "write_mode": cli_args[wm_idx + 1],
                "schema": schema_stats,
            },
            indent=2,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
