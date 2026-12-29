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
    "$schema",
    "name",
    "description",
    "version",
    "repository",
)
PUBLISHER_META_KEY = "io.modelcontextprotocol.registry/publisher-provided"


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


def extract_write_mode_from_cli_args(cli_args: object, source: str) -> str | None:
    if not isinstance(cli_args, list) or "--write-mode" not in cli_args:
        return None
    wm_idx = cli_args.index("--write-mode")
    if wm_idx + 1 >= len(cli_args) or cli_args[wm_idx + 1] != "review":
        raise RuntimeError(
            f"{source} must default '--write-mode' to 'review' (never 'auto')"
        )
    return "review"


def extract_write_mode_from_package_args(pkg_args: object, source: str) -> str | None:
    if not isinstance(pkg_args, list):
        return None
    found: str | None = None
    positional_values: list[str] = []
    for item in pkg_args:
        if not isinstance(item, dict):
            continue
        arg_type = item.get("type")
        if arg_type == "named" and item.get("name") == "--write-mode":
            val = item.get("value", item.get("default"))
            if val != "review":
                raise RuntimeError(
                    f"{source} must default '--write-mode' to 'review' (never 'auto'), got {val!r}"
                )
            found = "review"
        elif arg_type == "positional":
            val = item.get("value", item.get("default"))
            if isinstance(val, str):
                positional_values.append(val)
    if "--write-mode" in positional_values:
        wm_idx = positional_values.index("--write-mode")
        if wm_idx + 1 >= len(positional_values) or positional_values[wm_idx + 1] != "review":
            raise RuntimeError(
                f"{source} positional args must default '--write-mode' to 'review' (never 'auto')"
            )
        found = "review"
    return found


def validate_write_mode(manifest: dict[str, object]) -> str:
    declared_modes: list[str] = []

    meta = manifest.get("_meta")
    if isinstance(meta, dict):
        pub_meta = meta.get(PUBLISHER_META_KEY)
        if isinstance(pub_meta, dict) and "args" in pub_meta:
            mode = extract_write_mode_from_cli_args(
                pub_meta["args"], f"server.json _meta['{PUBLISHER_META_KEY}'].args"
            )
            if mode is not None:
                declared_modes.append(mode)

    packages = manifest.get("packages")
    if isinstance(packages, list):
        for idx, pkg in enumerate(packages):
            if not isinstance(pkg, dict):
                continue
            mode = extract_write_mode_from_package_args(
                pkg.get("packageArguments"),
                f"server.json packages[{idx}].packageArguments",
            )
            if mode is not None:
                declared_modes.append(mode)

    if not declared_modes:
        raise RuntimeError(
            "server.json must declare '--write-mode review' in _meta publisher args or packages[*].packageArguments"
        )
    return declared_modes[0]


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

    description = manifest["description"]
    if not isinstance(description, str) or not (1 <= len(description) <= 100):
        raise RuntimeError(
            f"server.json description must be a string between 1 and 100 characters (got {len(description) if isinstance(description, str) else type(description).__name__})"
        )

    repository = manifest["repository"]
    if not isinstance(repository, dict) or not repository.get("url") or not repository.get("source"):
        raise RuntimeError("server.json repository must include non-empty 'url' and 'source'")

    packages = manifest.get("packages")
    remotes = manifest.get("remotes")
    website_url = manifest.get("websiteUrl")
    has_packages = isinstance(packages, list) and len(packages) > 0
    has_remotes = isinstance(remotes, list) and len(remotes) > 0
    has_https_website = isinstance(website_url, str) and website_url.startswith("https://")
    if not (has_packages or has_remotes or has_https_website):
        raise RuntimeError(
            "server.json must provide at least one of 'packages', 'remotes', or an https:// 'websiteUrl'"
        )

    ws_version = read_workspace_version(args.cargo_toml)
    if manifest["version"] != ws_version:
        raise RuntimeError(
            f"server.json version ({manifest['version']}) != Cargo.toml workspace version ({ws_version})"
        )

    if has_packages:
        for idx, pkg in enumerate(packages):
            if not isinstance(pkg, dict):
                raise RuntimeError(f"server.json packages[{idx}] must be an object")
            if pkg.get("version") != manifest["version"]:
                raise RuntimeError(
                    f"server.json packages[{idx}].version ({pkg.get('version')}) != server.json version ({manifest['version']})"
                )
            if not pkg.get("registryType") or not pkg.get("identifier"):
                raise RuntimeError(
                    f"server.json packages[{idx}] must declare non-empty 'registryType' and 'identifier'"
                )
            transport = pkg.get("transport")
            if not isinstance(transport, dict) or not transport.get("type"):
                raise RuntimeError(
                    f"server.json packages[{idx}].transport must include non-empty 'type'"
                )

    write_mode = validate_write_mode(manifest)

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
        if tools_count != 17:
            raise RuntimeError(f"expected 17 MCP tools in --schema, got {tools_count}")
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
                "write_mode": write_mode,
                "schema": schema_stats,
            },
            indent=2,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
