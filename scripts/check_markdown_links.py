#!/usr/bin/env python3
"""Verify zero broken local markdown links across README, docs, and blind benchmarks.

Cross-platform replacement for inline shell heredocs so Ubuntu and Windows CI
run the exact same check identically.
"""
from __future__ import annotations

from pathlib import Path
import re
import sys

LINK_RE = re.compile(r"(!?)\[([^\]]+)\]\(([^)\s]+)\)")
FENCED_CODE_RE = re.compile(r"```.*?```", re.DOTALL)


def collect_markdown_files(root: Path) -> list[Path]:
    files: list[Path] = []
    for name in ("README.md", "CHANGELOG.md", "CONSTITUTION.md"):
        candidate = root / name
        if candidate.is_file():
            files.append(candidate)
    docs_dir = root / "docs"
    if docs_dir.is_dir():
        files.extend(sorted(docs_dir.rglob("*.md")))
    bench_dir = root / "benchmarks" / "blind_novel_briefs"
    if bench_dir.is_dir():
        files.extend(sorted(bench_dir.rglob("*.md")))
    return files


def find_broken_links(root: Path) -> tuple[list[Path], list[tuple[str, str]]]:
    files = collect_markdown_files(root)
    broken: list[tuple[str, str]] = []
    for path in files:
        text = FENCED_CODE_RE.sub("", path.read_text(encoding="utf-8"))
        for match in LINK_RE.finditer(text):
            raw_target = match.group(3)
            target = raw_target.split("#", 1)[0].split("?", 1)[0]
            if not target or target.startswith(("http://", "https://", "mailto:")):
                continue
            if not (path.parent / target).resolve().exists():
                broken.append((str(path.relative_to(root)), raw_target))
    return files, broken


def main() -> int:
    root = Path(__file__).resolve().parents[1]
    files, broken = find_broken_links(root)
    if broken:
        for rel_path, link in broken[:25]:
            print(f"BROKEN LINK: {rel_path} -> {link}", file=sys.stderr)
        print(f"Found {len(broken)} broken markdown link(s)", file=sys.stderr)
        return 1
    print(f"OK: 0 broken links across {len(files)} markdown files")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
