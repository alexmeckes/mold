#!/usr/bin/env python3
"""Cross-platform agent-friendly repository hygiene gate for Mold (stdlib only).

Checks enforced:
1. `#![forbid(unsafe_code)]` on every workspace crate entrypoint (`src/lib.rs`,
   `src/main.rs`, `src/bin/*.rs`) and zero `unsafe` blocks/items in `crates/*/src/`.
2. Deterministic-collection (`HashMap`/`HashSet`) allowlist ratchet in `crates/*/src/`.
3. `#[allow(dead_code)]` allowlist ratchet in `crates/*/src/`.
4. New-file size guardrail (`<= 2000` lines for non-allowlisted `crates/*/src/**/*.rs`
   files, and frozen ceilings for existing large files so god-files stop growing).
5. Workspace crate `Cargo.toml` metadata integrity, zero tracked files under
   `artifacts/local/`, and structured `README.md` / `AGENTS.md` crate coverage
   reporting (strictly enforced with `--strict-docs`).

Supports `--json` for machine-readable agent consumption.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys

try:
    import tomllib  # Python 3.11+
except ModuleNotFoundError:  # pragma: no cover - fallback for older Pythons
    tomllib = None  # type: ignore[assignment]

ROOT = Path(__file__).resolve().parents[1]

MAX_NEW_FILE_LINES = 2000

# Frozen `#[allow(dead_code)]` ratchet (strictly schemars::JsonSchema mirror types).
DEAD_CODE_ALLOWLIST: dict[str, int] = {
    "crates/mesh-cli/src/agent_api.rs": 8,
    "crates/mesh-document/src/game_assets.rs": 1,
}

# Frozen `HashMap`/`HashSet` line-count ratchet in `crates/*/src/**/*.rs`.
# All remaining entries are documented lookup-only caches or sorted before emission.
HASH_COLLECTION_ALLOWLIST: dict[str, int] = {
    "crates/mesh-core/src/changed_region.rs": 5,
    "crates/mesh-document/src/binary.rs": 5,
    "crates/mesh-model/src/bevel.rs": 6,
    "crates/mesh-model/src/boolean.rs": 27,
    "crates/mesh-model/src/connected_bevel.rs": 4,
    "crates/mesh-model/src/export_checks/boxes.rs": 6,
    "crates/mesh-model/src/export_checks/core.rs": 12,
    "crates/mesh-model/src/export_checks/field.rs": 13,
    "crates/mesh-model/src/export_checks/glb.rs": 10,
    "crates/mesh-model/src/export_checks/material_intervals.rs": 3,
    "crates/mesh-model/src/fast_hash.rs": 5,
    "crates/mesh-model/src/game/derived/quality/local_contact.rs": 3,
    "crates/mesh-model/src/prismatic_bevel.rs": 5,
    "crates/mesh-model/src/region.rs": 1,
    "crates/mesh-model/src/revolve.rs": 4,
    "crates/mesh-model/src/shading.rs": 3,
    "crates/mesh-reference/src/prepared.rs": 3,
    "crates/mold/src/engine.rs": 3,
}

# Frozen ceiling for pre-existing `crates/*/src/**/*.rs` files exceeding 2,000 lines.
# Any new file > 2,000 lines or any growth past a frozen ceiling fails this gate.
LARGE_FILE_ALLOWLIST: dict[str, int] = {
    "crates/mesh-cli/src/agent_api.rs": 2203,
    "crates/mesh-cli/src/lib.rs": 2279,
    "crates/mesh-cli/src/mcp/live_server.rs": 2761,
    "crates/mesh-cli/src/mcp/modeling.rs": 3578,
    "crates/mesh-cli/src/mcp/modeling_game.rs": 4041,
    "crates/mesh-cli/src/mcp/modeling_rig.rs": 5939,
    "crates/mesh-cli/src/mcp/modeling_synth.rs": 2557,
    "crates/mesh-cli/src/mcp/modeling_world.rs": 2937,
    "crates/mesh-cli/src/mcp/tools.rs": 4174,
    "crates/mesh-cli/src/precise_session.rs": 2516,
    "crates/mesh-cli/src/preview_cmd.rs": 2746,
    "crates/mesh-document/src/binary.rs": 3299,
    "crates/mesh-document/src/lib.rs": 4563,
    "crates/mesh-document/src/local_parts/native.rs": 3216,
    "crates/mesh-document/src/native.rs": 4101,
    "crates/mesh-document/src/native/tests.rs": 14285,
    "crates/mesh-document/src/precise.rs": 2350,
    "crates/mesh-document/src/precise_features_tests.rs": 3005,
    "crates/mesh-document/src/program.rs": 5388,
    "crates/mesh-model/src/assembly_clearance.rs": 2473,
    "crates/mesh-model/src/boolean.rs": 6691,
    "crates/mesh-model/src/character_skin/auto_rig.rs": 4393,
    "crates/mesh-model/src/character_skin/physics.rs": 2626,
    "crates/mesh-model/src/collision.rs": 2511,
    "crates/mesh-model/src/game/assembly_export.rs": 2462,
    "crates/mesh-model/src/game/bake.rs": 4708,
    "crates/mesh-model/src/game/character_base.rs": 2286,
    "crates/mesh-model/src/game/character_compose.rs": 2949,
    "crates/mesh-model/src/game/character_hair.rs": 2917,
    "crates/mesh-model/src/game/character_paint.rs": 4112,
    "crates/mesh-model/src/game/derived/quality.rs": 2315,
    "crates/mesh-model/src/game/derived/quality/local_contact.rs": 2264,
    "crates/mesh-model/src/game/material_graph.rs": 2080,
    "crates/mesh-model/src/game/quad_retopo.rs": 2054,
    "crates/mesh-model/src/game/sdf_blend.rs": 2900,
    "crates/mesh-model/src/game/synth.rs": 4729,
    "crates/mesh-model/src/game/uv.rs": 2835,
    "crates/mesh-model/src/game/uv_lscm.rs": 2667,
    "crates/mesh-model/src/game/wardrobe.rs": 2318,
    "crates/mesh-model/src/game/world_kit.rs": 2024,
    "crates/mesh-model/src/import.rs": 7050,
    "crates/mesh-model/src/lib.rs": 4610,
    "crates/mesh-model/src/precise/cutting.rs": 2662,
    "crates/mesh-model/src/precise/dimensional.rs": 2003,
    "crates/mesh-model/src/precise/reconstruction.rs": 2452,
    "crates/mesh-model/src/remesh.rs": 3041,
    "crates/mesh-model/src/spatial.rs": 4359,
    "crates/mesh-render/src/rasterizer.rs": 7022,
    "crates/mesh-world/src/zone_compiler.rs": 2266,
    "crates/mold-runtime/src/animator.rs": 3396,
    "crates/mold-runtime/src/moldpack.rs": 3634,
    "crates/mold/src/builder.rs": 3738,
}

DEAD_CODE_RE = re.compile(r"allow\([^)]*\bdead_code\b")
HASH_COLLECTION_RE = re.compile(r"\b(HashMap|HashSet)\b")
FORBID_UNSAFE_RE = re.compile(r"#!\[\s*forbid\s*\(\s*unsafe_code\s*\)\s*\]")
UNSAFE_CODE_RE = re.compile(
    r"\bunsafe\s*(?:\{|fn\b|trait\b|impl\b|extern\b)"
)
BLOCK_COMMENT_RE = re.compile(r"/\*.*?\*/", re.DOTALL)
STRING_LITERAL_RE = re.compile(r'"(?:\\.|[^"\\])*"')


def parse_workspace_members(root: Path) -> list[str]:
    cargo_toml = root / "Cargo.toml"
    text = cargo_toml.read_text(encoding="utf-8")
    if tomllib is not None:
        data = tomllib.loads(text)
        members = data.get("workspace", {}).get("members", [])
        return [str(m) for m in members]
    match = re.search(r"members\s*=\s*\[([^\]]+)\]", text, re.DOTALL)
    if not match:
        return []
    return re.findall(r'"([^"]+)"', match.group(1))


def strip_comments_and_strings(source: str) -> str:
    """Strip Rust comments and string literals while preserving newlines."""
    no_blocks = BLOCK_COMMENT_RE.sub(lambda m: "\n" * m.group(0).count("\n"), source)
    out_lines: list[str] = []
    for line in no_blocks.splitlines():
        code = line.split("//", 1)[0]
        code = STRING_LITERAL_RE.sub('""', code)
        out_lines.append(code)
    return "\n".join(out_lines)


def crate_entrypoints(crate_dir: Path) -> list[Path]:
    entries: list[Path] = []
    for rel in ("src/lib.rs", "src/main.rs"):
        candidate = crate_dir / rel
        if candidate.is_file():
            entries.append(candidate)
    bin_dir = crate_dir / "src" / "bin"
    if bin_dir.is_dir():
        entries.extend(sorted(bin_dir.glob("*.rs")))
    return entries


def check_repo(
    root: Path = ROOT,
    *,
    strict_docs: bool = False,
    dead_code_allowlist: dict[str, int] | None = None,
    hash_collection_allowlist: dict[str, int] | None = None,
    large_file_allowlist: dict[str, int] | None = None,
) -> dict:
    dc_allow = DEAD_CODE_ALLOWLIST if dead_code_allowlist is None else dead_code_allowlist
    hc_allow = (
        HASH_COLLECTION_ALLOWLIST
        if hash_collection_allowlist is None
        else hash_collection_allowlist
    )
    lf_allow = LARGE_FILE_ALLOWLIST if large_file_allowlist is None else large_file_allowlist

    violations: list[dict[str, object]] = []
    members = parse_workspace_members(root)
    crate_names: list[str] = []
    checked_entrypoints: list[str] = []

    if not members:
        violations.append(
            {
                "check": "workspace_metadata",
                "path": "Cargo.toml",
                "message": "No workspace members found in Cargo.toml",
            }
        )

    # 1. Workspace crate metadata + #![forbid(unsafe_code)] on every crate entrypoint.
    for member in members:
        crate_dir = root / member
        manifest = crate_dir / "Cargo.toml"
        crate_name = Path(member).name
        if not manifest.is_file():
            violations.append(
                {
                    "check": "workspace_metadata",
                    "path": f"{member}/Cargo.toml",
                    "message": "Workspace member Cargo.toml is missing",
                }
            )
            continue
        manifest_text = manifest.read_text(encoding="utf-8")
        if tomllib is not None:
            pkg = tomllib.loads(manifest_text).get("package", {})
            crate_name = str(pkg.get("name", crate_name))
            if "version" not in pkg or "edition" not in pkg:
                violations.append(
                    {
                        "check": "workspace_metadata",
                        "path": manifest.relative_to(root).as_posix(),
                        "message": "Crate Cargo.toml must declare package version and edition",
                    }
                )
        crate_names.append(crate_name)

        entries = crate_entrypoints(crate_dir)
        if not entries:
            violations.append(
                {
                    "check": "forbid_unsafe_code",
                    "path": member,
                    "message": "Crate has no src/lib.rs, src/main.rs, or src/bin/*.rs entrypoint",
                }
            )
        for entry in entries:
            rel = entry.relative_to(root).as_posix()
            checked_entrypoints.append(rel)
            stripped = strip_comments_and_strings(entry.read_text(encoding="utf-8"))
            if not FORBID_UNSAFE_RE.search(stripped):
                violations.append(
                    {
                        "check": "forbid_unsafe_code",
                        "path": rel,
                        "message": "Missing #![forbid(unsafe_code)] attribute",
                    }
                )

    # 2. Scan every crates/*/src/**/*.rs file for unsafe, HashMap/HashSet, dead_code, line budget.
    rs_files = sorted(root.glob("crates/*/src/**/*.rs"))
    dead_code_counts: dict[str, int] = {}
    hash_collection_counts: dict[str, int] = {}
    large_file_counts: dict[str, int] = {}
    unsafe_hits: list[str] = []

    for path in rs_files:
        rel = path.relative_to(root).as_posix()
        raw_text = path.read_text(encoding="utf-8")
        lines = raw_text.splitlines()
        line_count = len(lines)

        # File size guardrail.
        if line_count > MAX_NEW_FILE_LINES:
            large_file_counts[rel] = line_count
            ceiling = lf_allow.get(rel)
            if ceiling is None:
                violations.append(
                    {
                        "check": "file_size_guardrail",
                        "path": rel,
                        "lines": line_count,
                        "limit": MAX_NEW_FILE_LINES,
                        "message": (
                            f"New/non-allowlisted file has {line_count} lines "
                            f"(limit {MAX_NEW_FILE_LINES}); split into focused modules"
                        ),
                    }
                )
            elif line_count > ceiling:
                violations.append(
                    {
                        "check": "file_size_guardrail",
                        "path": rel,
                        "lines": line_count,
                        "limit": ceiling,
                        "message": (
                            f"Allowlisted large file grew to {line_count} lines "
                            f"(frozen ceiling {ceiling}); extract new logic into a submodule"
                        ),
                    }
                )

        stripped_text = strip_comments_and_strings(raw_text)
        stripped_lines = stripped_text.splitlines()

        # Zero unsafe blocks/items in crates/*/src/.
        for idx, code_line in enumerate(stripped_lines, start=1):
            if UNSAFE_CODE_RE.search(code_line):
                unsafe_hits.append(f"{rel}:{idx}")
                violations.append(
                    {
                        "check": "forbid_unsafe_code",
                        "path": f"{rel}:{idx}",
                        "message": "Forbidden unsafe block or item in crate source",
                    }
                )

        # #[allow(dead_code)] ratchet.
        dc_count = sum(1 for ln in stripped_lines if DEAD_CODE_RE.search(ln))
        if dc_count > 0:
            dead_code_counts[rel] = dc_count
            allowed_dc = dc_allow.get(rel, 0)
            if dc_count > allowed_dc:
                violations.append(
                    {
                        "check": "dead_code_ratchet",
                        "path": rel,
                        "count": dc_count,
                        "limit": allowed_dc,
                        "message": (
                            f"Found {dc_count} #[allow(dead_code)] annotation(s) "
                            f"(ratchet limit {allowed_dc})"
                        ),
                    }
                )

        # HashMap / HashSet determinism ratchet.
        hc_count = sum(1 for ln in stripped_lines if HASH_COLLECTION_RE.search(ln))
        if hc_count > 0:
            hash_collection_counts[rel] = hc_count
            allowed_hc = hc_allow.get(rel, 0)
            if hc_count > allowed_hc:
                violations.append(
                    {
                        "check": "deterministic_collections",
                        "path": rel,
                        "count": hc_count,
                        "limit": allowed_hc,
                        "message": (
                            f"Found {hc_count} HashMap/HashSet line(s) "
                            f"(ratchet limit {allowed_hc}); prefer BTreeMap/BTreeSet"
                        ),
                    }
                )

    # 3. Zero tracked stray files under artifacts/local/.
    tracked_local_artifacts: list[str] = []
    if (root / ".git").exists():
        proc = subprocess.run(
            ["git", "ls-files", "artifacts/local"],
            cwd=root,
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode == 0:
            tracked_local_artifacts = [
                line.strip() for line in proc.stdout.splitlines() if line.strip()
            ]
            for stray in tracked_local_artifacts:
                violations.append(
                    {
                        "check": "artifacts_local_clean",
                        "path": stray,
                        "message": "Stray tracked artifact under artifacts/local/",
                    }
                )

    # 4. Workspace crate doc coverage in README.md and AGENTS.md.
    doc_crate_coverage: dict[str, dict[str, object]] = {}
    for doc_name in ("README.md", "AGENTS.md"):
        doc_path = root / doc_name
        if not doc_path.is_file():
            doc_crate_coverage[doc_name] = {
                "present": False,
                "missing_crates": list(crate_names),
            }
            if strict_docs:
                violations.append(
                    {
                        "check": "doc_crate_coverage",
                        "path": doc_name,
                        "message": f"{doc_name} is missing",
                    }
                )
            continue
        doc_text = doc_path.read_text(encoding="utf-8")
        missing = [
            name
            for name in crate_names
            if not re.search(rf"\b{re.escape(name)}\b", doc_text)
        ]
        doc_crate_coverage[doc_name] = {
            "present": True,
            "covered": len(crate_names) - len(missing),
            "total": len(crate_names),
            "missing_crates": missing,
        }
        if strict_docs and missing:
            violations.append(
                {
                    "check": "doc_crate_coverage",
                    "path": doc_name,
                    "missing_crates": missing,
                    "message": (
                        f"{doc_name} does not mention workspace crate(s): "
                        + ", ".join(missing)
                    ),
                }
            )

    return {
        "status": "pass" if not violations else "fail",
        "workspace_crates": crate_names,
        "metrics": {
            "workspace_crate_count": len(crate_names),
            "forbid_unsafe_entrypoints_checked": len(checked_entrypoints),
            "unsafe_code_hits": len(unsafe_hits),
            "rust_source_files_scanned": len(rs_files),
            "dead_code_allow_total": sum(dead_code_counts.values()),
            "dead_code_allow_files": len(dead_code_counts),
            "hash_collection_lines_total": sum(hash_collection_counts.values()),
            "hash_collection_files": len(hash_collection_counts),
            "large_files_over_2000": len(large_file_counts),
            "tracked_artifacts_local": len(tracked_local_artifacts),
        },
        "doc_crate_coverage": doc_crate_coverage,
        "violations": violations,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit machine-readable JSON summary to stdout",
    )
    parser.add_argument(
        "--strict-docs",
        action="store_true",
        help="Also fail if README.md or AGENTS.md omit any workspace crate",
    )
    parser.add_argument(
        "--root",
        type=Path,
        default=ROOT,
        help="Repository root directory (defaults to script parent's parent)",
    )
    args = parser.parse_args(argv)

    report = check_repo(args.root.resolve(), strict_docs=args.strict_docs)
    if args.json:
        print(json.dumps(report, indent=2, sort_keys=True))
    elif report["violations"]:
        for v in report["violations"]:
            print(f"FAIL [{v['check']}] {v['path']}: {v['message']}", file=sys.stderr)
        print(
            f"Agent hygiene gate failed with {len(report['violations'])} violation(s)",
            file=sys.stderr,
        )
    else:
        m = report["metrics"]
        print(
            "OK: agent hygiene green "
            f"({m['workspace_crate_count']} crates, "
            f"{m['forbid_unsafe_entrypoints_checked']} #![forbid(unsafe_code)] entrypoints, "
            f"0 unsafe, "
            f"{m['dead_code_allow_total']} allow(dead_code) across {m['dead_code_allow_files']} files, "
            f"{m['hash_collection_files']} HashMap/HashSet ratchet files, "
            f"{m['large_files_over_2000']} frozen large files)"
        )
    return 0 if report["status"] == "pass" else 1


if __name__ == "__main__":
    raise SystemExit(main())
