"""Failure-path checks for the repository verification runner (stdlib only)."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check


def write_fake_cli(directory, name, script_body):
    if os.name == "nt":
        script = directory / f"{name}.py"
        script.write_text(script_body, encoding="utf-8")
        wrapper = directory / f"{name}.cmd"
        wrapper.write_text(f'@"{sys.executable}" "{script}" %*\r\n', encoding="utf-8")
        return wrapper
    binary = directory / name
    binary.write_text(f"#!{sys.executable}\n{script_body}", encoding="utf-8")
    binary.chmod(0o755)
    return binary


class RunnerTests(unittest.TestCase):
    def test_jsonl_records_rejection_before_finalizing_snapshot(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name)
            binary = write_fake_cli(
                output,
                "reject-cli",
                "import sys, json\nfor line in sys.stdin:\n print(json.dumps(dict(ok=False, error='rejected')), flush=True)\n",
            )
            client = check.Client(binary, output, True, recording_mode="jsonl")
            try:
                with self.assertRaises(AssertionError):
                    client.call(dict(command="apply"))
                # A crash reader can consume complete flushed records before close.
                records = [json.loads(line) for line in (output / "protocol.jsonl").read_text(encoding="utf-8").splitlines()]
                self.assertEqual(records, client.records)
                self.assertFalse((output / "protocol.json").exists())
            finally:
                client.close()
            self.assertEqual(json.loads((output / "protocol.json").read_text(encoding="utf-8")), records)

    def test_jsonl_finalizes_when_process_shutdown_fails(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name)
            binary = write_fake_cli(output, "fail-cli", "import sys\nsys.stdin.read()\nsys.exit(9)\n")
            client = check.Client(binary, output, True, recording_mode="jsonl")
            with self.assertRaisesRegex(RuntimeError, "status 9"):
                client.close()
            self.assertEqual(json.loads((output / "protocol.json").read_text(encoding="utf-8")), [])
            self.assertTrue(client.protocol_log.closed)

    def test_partial_response_obeys_deadline_and_process_is_reaped(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name)
            binary = write_fake_cli(
                output,
                "partial-cli",
                "import sys, time\nsys.stdin.readline()\nsys.stdout.write('{')\nsys.stdout.flush()\ntime.sleep(5)\n",
            )
            client = check.Client(binary, output, True, response_timeout=0.5, shutdown_timeout=0.05)
            start = time.monotonic()
            try:
                with self.assertRaisesRegex(TimeoutError, "No complete CLI response"):
                    client.call(dict(command="capabilities"))
                self.assertEqual(client.buffer, b"{")
            finally:
                with self.assertRaises(subprocess.TimeoutExpired):
                    client.close()
            self.assertLess(time.monotonic() - start, 3)
            self.assertIsNotNone(client.process.poll())

    def test_shutdown_failure_never_leaves_a_passing_smoke_report(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name)
            client = Mock()
            client.close.side_effect = RuntimeError("CLI exited with status 9")
            with patch.object(check, "Client", return_value=client):
                with self.assertRaisesRegex(RuntimeError, "status 9"):
                    with check.smoke_session(Path("unused"), output, True) as (_, report):
                        report["protocol_checks"] = "pass"
            saved = json.loads((output / "report.json").read_text())
            self.assertEqual(saved["status"], "fail")
            self.assertIn("status 9", saved["shutdown_error"])

    def test_protocol_failure_survives_successful_shutdown(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name)
            client = Mock()
            with patch.object(check, "Client", return_value=client):
                with self.assertRaisesRegex(AssertionError, "bad response"):
                    with check.smoke_session(Path("unused"), output, True):
                        raise AssertionError("bad response")
            self.assertEqual(json.loads((output / "report.json").read_text())["status"], "fail")
            client.close.assert_called_once()

    def test_existing_evidence_is_never_overwritten(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name)
            sentinel = output / "summary.json"
            sentinel.write_text("previous evidence")
            with self.assertRaises(FileExistsError):
                check.fresh_output(output)
            self.assertEqual(sentinel.read_text(), "previous evidence")

    def test_failed_command_stops_before_smoke_and_records_failure(self):
        with tempfile.TemporaryDirectory() as name:
            output = Path(name)
            with patch.object(check.subprocess, "run", return_value=subprocess.CompletedProcess([], 2)) as run:
                with patch.object(check, "smoke") as smoke:
                    with self.assertRaisesRegex(RuntimeError, "format failed"):
                        check.run("gpu", output, {"CARGO_PROFILE_RELEASE_LTO": "off"})
            self.assertEqual(run.call_count, 1)
            smoke.assert_not_called()
            report = json.loads((output / "summary.json").read_text())
            self.assertEqual(report["status"], "fail")
            self.assertEqual(report["checks"][0]["exit_code"], 2)
            self.assertNotIn("gpu_smoke", report)

    def test_gpu_failure_does_not_become_reference_success(self):
        with tempfile.TemporaryDirectory() as name:
            root = Path(name)
            output = root / "checks"
            output.mkdir()
            binary = root / "target/release" / ("mesh-cli.exe" if os.name == "nt" else "mesh-cli")
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b"test fixture")
            with patch.object(check, "ROOT", root), patch.object(check, "commands", return_value=[]):
                with patch.object(check, "smoke", side_effect=[{}, RuntimeError("No GPU adapter")]) as smoke:
                    with self.assertRaisesRegex(RuntimeError, "No GPU adapter"):
                        check.run("gpu", output, {"CARGO_PROFILE_RELEASE_LTO": "off"})
            self.assertEqual(smoke.call_count, 2)
            report = json.loads((output / "summary.json").read_text())
            self.assertEqual(report["status"], "fail")
            self.assertEqual(report["reference_smoke"], "pass")
            self.assertNotIn("gpu_reference_mesh_exact", report)

    def test_focused_schema_cannot_have_dangling_or_external_refs(self):
        check.check_schema_refs({"$defs": {"a/b": {"type": "string"}}, "$ref": "#/$defs/a~1b"})
        with self.assertRaises(KeyError):
            check.check_schema_refs({"$ref": "#/$defs/missing"})
        with self.assertRaisesRegex(AssertionError, "external"):
            check.check_schema_refs({"$ref": "https://example.invalid/schema"})


if __name__ == "__main__":
    unittest.main()
