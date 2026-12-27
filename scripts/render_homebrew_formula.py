#!/usr/bin/env python3
"""Render Homebrew Formula/raben.rb for Douraben/homebrew-tap."""

from __future__ import annotations

import argparse
import re
from pathlib import Path

DEFAULT_REPO = "Douraben/rabenfolio-core"
SHA256_RE = re.compile(r"^[0-9a-f]{64}$")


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


def parse_checksums(path: Path) -> dict[str, str]:
    mapping: dict[str, str] = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        parts = stripped.split()
        if len(parts) >= 2:
            digest = parts[0].lower()
            filename = Path(parts[-1].lstrip("*")).name
            if SHA256_RE.match(digest):
                mapping[filename] = digest
    return mapping


def render_formula(
    version: str,
    macos_arm64_sha256: str,
    linux_x64_sha256: str,
    repo: str = DEFAULT_REPO,
) -> str:
    macos_archive = f"raben-{version}-aarch64-apple-darwin.tar.gz"
    linux_archive = f"raben-{version}-x86_64-unknown-linux-gnu.tar.gz"
    placeholder_note = ""
    if macos_arm64_sha256.startswith("REPLACE_") or linux_x64_sha256.startswith("REPLACE_"):
        placeholder_note = (
            f"# Bootstrap formula for v{version}: replace SHA-256 placeholders after\n"
            f"# {repo} v{version} GitHub Release publishes SHA256SUMS.txt.\n"
        )
    return (
        f"{placeholder_note}"
        "class Raben < Formula\n"
        '  desc "Headless local-first AI-native office MCP engine (Doc .md, Sheet .csv, Deck .html)"\n'
        f'  homepage "https://github.com/{repo}"\n'
        f'  version "{version}"\n'
        '  license any_of: ["MIT", "Apache-2.0"]\n'
        "\n"
        "  on_macos do\n"
        "    if Hardware::CPU.arm?\n"
        f'      url "https://github.com/{repo}/releases/download/v{version}/{macos_archive}"\n'
        f'      sha256 "{macos_arm64_sha256}"\n'
        "    end\n"
        "  end\n"
        "\n"
        "  on_linux do\n"
        "    if Hardware::CPU.intel?\n"
        f'      url "https://github.com/{repo}/releases/download/v{version}/{linux_archive}"\n'
        f'      sha256 "{linux_x64_sha256}"\n'
        "    end\n"
        "  end\n"
        "\n"
        "  def install\n"
        '    bin.install "raben"\n'
        "  end\n"
        "\n"
        "  test do\n"
        '    assert_match version.to_s, shell_output("#{bin}/raben --version")\n'
        '    schema = shell_output("#{bin}/raben --schema")\n'
        '    assert_match "doc_read", schema\n'
        "  end\n"
        "end\n"
    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", default=None, help="Release semver without leading v.")
    parser.add_argument("--cargo-toml", type=Path, default=Path("Cargo.toml"))
    parser.add_argument("--repo", default=DEFAULT_REPO)
    parser.add_argument("--checksums", type=Path, default=None, help="Path to SHA256SUMS.txt.")
    parser.add_argument("--macos-arm64-sha256", default=None)
    parser.add_argument("--linux-x64-sha256", default=None)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()

    version = args.version or read_workspace_version(args.cargo_toml)
    tag_token = version.upper().replace(".", "_").replace("-", "_")
    macos_sha = args.macos_arm64_sha256
    linux_sha = args.linux_x64_sha256

    if args.checksums is not None:
        table = parse_checksums(args.checksums)
        macos_archive = f"raben-{version}-aarch64-apple-darwin.tar.gz"
        linux_archive = f"raben-{version}-x86_64-unknown-linux-gnu.tar.gz"
        macos_sha = macos_sha or table.get(macos_archive)
        linux_sha = linux_sha or table.get(linux_archive)
        if not macos_sha or not linux_sha:
            raise RuntimeError(
                f"missing archive SHA-256 in {args.checksums} (need {macos_archive} and {linux_archive})"
            )

    macos_sha = macos_sha or f"REPLACE_WITH_V{tag_token}_MACOS_ARM64_SHA256"
    linux_sha = linux_sha or f"REPLACE_WITH_V{tag_token}_LINUX_X64_SHA256"

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(
        render_formula(version, macos_sha, linux_sha, repo=args.repo),
        encoding="utf-8",
    )
    print(f"Wrote {args.output} (version={version})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
