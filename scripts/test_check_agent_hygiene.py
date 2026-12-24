"""Unit tests for scripts/check_agent_hygiene.py (stdlib only)."""
from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_agent_hygiene as hygiene


def make_synthetic_repo(root: Path, *, lib_src: str = "#![forbid(unsafe_code)]\npub fn ok() {}\n") -> None:
    (root / "Cargo.toml").write_text(
        '[workspace]\nmembers = ["crates/demo"]\n',
        encoding="utf-8",
    )
    crate = root / "crates" / "demo"
    (crate / "src").mkdir(parents=True)
    (crate / "Cargo.toml").write_text(
        '[package]\nname = "demo"\nversion = "0.1.0"\nedition = "2024"\n',
        encoding="utf-8",
    )
    (crate / "src" / "lib.rs").write_text(lib_src, encoding="utf-8")
    (root / "README.md").write_text("# Demo\nIncludes `demo` crate.\n", encoding="utf-8")
    (root / "AGENTS.md").write_text("# Agents\nCovers `demo` crate.\n", encoding="utf-8")


class AgentHygieneTests(unittest.TestCase):
    def test_clean_synthetic_repo_passes_strict_docs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            make_synthetic_repo(root)
            report = hygiene.check_repo(
                root,
                strict_docs=True,
                dead_code_allowlist={},
                hash_collection_allowlist={},
                large_file_allowlist={},
            )
            self.assertEqual(report["status"], "pass")
            self.assertEqual(report["violations"], [])
            self.assertEqual(report["metrics"]["workspace_crate_count"], 1)

    def test_missing_forbid_unsafe_and_unsafe_block_fail(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            make_synthetic_repo(root, lib_src="pub fn bad() { unsafe { let _ = 1; } }\n")
            report = hygiene.check_repo(
                root,
                dead_code_allowlist={},
                hash_collection_allowlist={},
                large_file_allowlist={},
            )
            self.assertEqual(report["status"], "fail")
            checks = [v["check"] for v in report["violations"]]
            self.assertEqual(checks.count("forbid_unsafe_code"), 2)

    def test_dead_code_hashmap_and_large_file_ratchets_fail(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            body = (
                "#![forbid(unsafe_code)]\n"
                "use std::collections::HashMap;\n"
                "#[allow(dead_code)]\n"
                "fn unused() -> HashMap<u32, u32> { HashMap::new() }\n"
                + ("// pad\n" * 2005)
            )
            make_synthetic_repo(root, lib_src=body)
            report = hygiene.check_repo(
                root,
                dead_code_allowlist={},
                hash_collection_allowlist={},
                large_file_allowlist={},
            )
            self.assertEqual(report["status"], "fail")
            checks = {v["check"] for v in report["violations"]}
            self.assertIn("dead_code_ratchet", checks)
            self.assertIn("deterministic_collections", checks)
            self.assertIn("file_size_guardrail", checks)

    def test_cli_json_mode_on_real_repo_passes(self) -> None:
        proc = subprocess.run(
            [sys.executable, str(Path(__file__).resolve().parent / "check_agent_hygiene.py"), "--json"],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        payload = json.loads(proc.stdout)
        self.assertEqual(payload["status"], "pass")
        self.assertEqual(payload["metrics"]["unsafe_code_hits"], 0)
        self.assertEqual(payload["metrics"]["workspace_crate_count"], 12)


if __name__ == "__main__":
    unittest.main()
