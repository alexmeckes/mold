#!/usr/bin/env python3
"""Run repository checks and an agent protocol smoke test without Python packages.

Each invocation retains fresh logs and a machine-readable summary. GPU mode
requires a real adapter; it never falls back to the reference executor.
"""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]


def commands(mode):
    checks = [
        ("format", ["cargo", "fmt", "--all", "--check"]),
        ("hygiene", [sys.executable, str(ROOT / "scripts" / "check_agent_hygiene.py")]),
        ("runner", [sys.executable, "-m", "unittest", "discover", "-s", "scripts", "-p", "test_*.py"]),
        ("clippy", ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]),
        ("build", ["cargo", "build", "--release", "-p", "mesh-cli"]),
    ]
    if mode == "reference":
        checks.append(("tests", ["cargo", "test", "--release", "-p", "mesh-core", "-p",
                                 "mesh-reference", "-p", "mesh-model", "-p", "mesh-document"]))
    elif mode == "gpu":
        checks.append(("tests", ["cargo", "test", "--release", "--workspace"]))
    return checks


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def fresh_output(requested):
    if requested is not None:
        path = requested.resolve()
        # Never write into an existing directory, even if it appears empty.
        path.mkdir(parents=True, exist_ok=False)
        return path
    parent = ROOT / "artifacts/local"
    parent.mkdir(parents=True, exist_ok=True)
    return Path(tempfile.mkdtemp(prefix="check-", dir=parent))


def check_schema_refs(schema):
    """Reject dangling/external references in a focused, self-contained schema."""
    def visit(value):
        if isinstance(value, list):
            for item in value:
                visit(item)
        elif isinstance(value, dict):
            if "$ref" in value:
                ref = value["$ref"]
                if ref == "#":
                    target = schema
                else:
                    if not ref.startswith("#/"):
                        raise AssertionError(f"external schema reference: {ref}")
                    target = schema
                    for segment in ref[2:].split("/"):
                        target = target[segment.replace("~1", "/").replace("~0", "~")]
                if not isinstance(target, (dict, bool)):
                    raise AssertionError(f"invalid schema reference: {ref}")
            for item in value.values():
                visit(item)
    visit(schema)


class Client:
    def __init__(self, binary, output, reference, response_timeout=60, shutdown_timeout=10, recording_mode="snapshot"):
        if recording_mode not in ("snapshot", "jsonl"):
            raise ValueError("recording_mode must be snapshot or jsonl")
        self.recording_mode = recording_mode
        self.protocol_log = (output / "protocol.jsonl").open("w", encoding="utf-8") if recording_mode == "jsonl" else None
        self.output = output
        self.records = []
        self.response_timeout = response_timeout
        self.shutdown_timeout = shutdown_timeout
        self.buffer = bytearray()
        self.stderr = (output / "stderr.log").open("w", encoding="utf-8")
        self.process = subprocess.Popen(
            [str(binary), "run"] + (["--reference"] if reference else []),
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.stderr,
            cwd=ROOT,
        )
        self._chunks = queue.Queue()
        self._reader = threading.Thread(target=self._read_stdout, daemon=True)
        self._reader.start()

    def _read_stdout(self):
        fd = self.process.stdout.fileno()
        try:
            while True:
                chunk = os.read(fd, 65536)
                self._chunks.put(chunk)
                if not chunk:
                    break
        except (OSError, ValueError):
            self._chunks.put(b"")

    def call(self, request, ok=True):
        self.process.stdin.write((json.dumps(request) + "\n").encode("utf-8"))
        self.process.stdin.flush()
        deadline = time.monotonic() + self.response_timeout
        while b"\n" not in self.buffer:
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                raise TimeoutError(f"No complete CLI response to {request['command']} within {self.response_timeout} seconds")
            try:
                chunk = self._chunks.get(timeout=remaining)
            except queue.Empty:
                raise TimeoutError(f"No complete CLI response to {request['command']} within {self.response_timeout} seconds") from None
            if not chunk:
                raise RuntimeError(f"CLI exited during {request['command']}; see stderr.log")
            self.buffer.extend(chunk)
        line, _, remainder = self.buffer.partition(b"\n")
        self.buffer = bytearray(remainder)
        response = json.loads(line)
        self.records.append(dict(request=request, response=response))
        if self.protocol_log is None:
            save(self.output / "protocol.json", self.records)
        else:
            self.protocol_log.write(json.dumps(self.records[-1]) + "\n")
            self.protocol_log.flush()
        if response.get("ok") is not ok:
            raise AssertionError(f"Unexpected response to {request['command']}: {response}")
        return response.get("result") if ok else response

    def close(self):
        try:
            self.process.stdin.close()
            code = self.process.wait(timeout=self.shutdown_timeout)
            if code:
                raise RuntimeError(f"CLI exited with status {code}")
        finally:
            if self.process.poll() is None:
                if os.name == "nt":
                    subprocess.run(
                        ["taskkill", "/F", "/T", "/PID", str(self.process.pid)],
                        stdout=subprocess.DEVNULL,
                        stderr=subprocess.DEVNULL,
                        check=False,
                    )
                if self.process.poll() is None:
                    self.process.kill()
                self.process.wait()
            self._reader.join(timeout=2)
            self.process.stdout.close()
            self.stderr.close()
            if self.protocol_log is not None:
                try:
                    save(self.output / "protocol.json", self.records)
                finally:
                    self.protocol_log.close()


@contextmanager
def smoke_session(binary, output, reference):
    """Publish success only after both the protocol checks and clean shutdown."""
    client = Client(binary, output, reference)
    report = dict(status="running")
    try:
        yield client, report
    except (Exception, KeyboardInterrupt) as error:
        report.update(status="fail", error=str(error) or type(error).__name__)
        raise
    finally:
        try:
            client.close()
        except (Exception, KeyboardInterrupt) as error:
            report.update(status="fail", shutdown_error=str(error) or type(error).__name__)
            raise
        finally:
            save(output / "report.json", report)
    report["status"] = "pass"
    save(output / "report.json", report)


def smoke(binary, output, reference):
    output.mkdir()
    with smoke_session(binary, output, reference) as (client, report):
        capabilities = client.call(dict(command="capabilities"))
        backend = capabilities["backend"]
        if reference:
            assert backend == "explicit-reference", backend
        else:
            assert backend != "explicit-reference" and capabilities["adapter"], capabilities
        initial = client.call(dict(command="get_mesh"))
        for name in ["primitive", "connected_bevel"]:
            description = client.call(dict(command="describe_operation", operation=name))
            assert description["operation"] == name and description["contract"]["constraints"]
            for schema in description["schemas"].values():
                if schema is not None:
                    check_schema_refs(schema)
        unknown = client.call(dict(command="describe_operation", operation="not_an_operation"), ok=False)
        assert unknown["diagnostic"]["code"] == "unknown_operation", unknown
        assert client.call(dict(command="get_mesh")) == initial

        operation = dict(command="operation", operation=dict(
            kind="primitive", parameters=dict(kind="box", size=[2, 2, 2])))
        apply = dict(command="apply", request_id="smoke-box", expected_revision=0, commands=[operation])
        first = client.call(apply)
        assert first["current_revision"] == 1
        replay = client.call(apply)
        assert replay["receipt"]["replayed"] and replay["current_revision"] == 1
        client.call(dict(apply, request_id="stale-box"), ok=False)
        before = client.call(dict(command="get_mesh"))
        assert len(before["mesh"]["faces"]) == 6 and len(before["mesh"]["vertices"]) == 8
        transform = dict(command="apply_to_selection", name="$vertices.created", operation=dict(
            kind="transform", matrix=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], offset=[1, 0, 0]))
        preview = client.call(dict(command="prepare", request_id="preview", expected_revision=1,
                                   commands=[transform]))
        assert client.call(dict(command="get_mesh")) == before
        client.call(dict(command="discard", token=preview["token"]))
        client.call(dict(command="commit", token=preview["token"]), ok=False)
        assert client.call(dict(command="get_mesh")) == before
        client.call(dict(command="undo", expected_revision=1))
        assert not client.call(dict(command="get_mesh"))["mesh"]["faces"]
        client.call(dict(command="redo", expected_revision=2))
        assert client.call(dict(command="get_mesh"))["mesh"] == before["mesh"]
        checkpoint = output / "document.json"
        client.call(dict(command="save", path=str(checkpoint)))
        client.call(dict(command="load", path=str(checkpoint), expected_revision=3))
        assert client.call(dict(command="get_mesh"))["mesh"] == before["mesh"]
        report.update(backend=backend, adapter=capabilities["adapter"],
                      requests=len(client.records), discovery=True, idempotent_replay=True,
                      stale_revision_rejection=True, preview_discard=True, undo_redo_native=True)
    return before["mesh"]


def run(mode, output, env):
    summary = dict(status="running", mode=mode, output=str(output), checks=[],
                   release_lto=env["CARGO_PROFILE_RELEASE_LTO"], optimization="paused")
    save(output / "summary.json", summary)
    try:
        for name, command in commands(mode):
            print(f"[{name}] {' '.join(command)}", flush=True)
            start = time.monotonic()
            with (output / (name + ".log")).open("w", encoding="utf-8") as log:
                result = subprocess.run(command, cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT)
            summary["checks"].append(dict(name=name, command=command, exit_code=result.returncode,
                                          seconds=round(time.monotonic() - start, 3)))
            save(output / "summary.json", summary)
            if result.returncode:
                raise RuntimeError(f"{name} failed ({result.returncode}); see {output / (name + '.log')}")
        target = Path(env.get("CARGO_TARGET_DIR", ROOT / "target"))
        if not target.is_absolute():
            target = ROOT / target
        binary = target / "release" / ("mesh-cli.exe" if os.name == "nt" else "mesh-cli")
        summary["binary_sha256"] = hashlib.sha256(binary.read_bytes()).hexdigest()
        print("[reference-smoke] Discovery, transactions, previews and native roundtrip", flush=True)
        reference = smoke(binary, output / "reference-smoke", reference=True)
        summary["reference_smoke"] = "pass"
        if mode == "gpu":
            print("[gpu-smoke] Actual GPU execution and exact mesh comparison", flush=True)
            actual = smoke(binary, output / "gpu-smoke", reference=False)
            assert actual == reference, "GPU/reference smoke mesh mismatch"
            summary["gpu_smoke"] = "pass"
            summary["gpu_reference_mesh_exact"] = True
        summary["status"] = "pass"
    except (Exception, KeyboardInterrupt) as error:
        summary["status"] = "fail"
        summary["error"] = str(error) or type(error).__name__
        raise
    finally:
        save(output / "summary.json", summary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["quick", "reference", "gpu"])
    parser.add_argument("--out", type=Path, help="New output directory; existing paths are rejected")
    parser.add_argument("--dry-run", action="store_true", help="Print checks without running or creating files")
    args = parser.parse_args()
    env = dict(os.environ)
    env.setdefault("CARGO_PROFILE_RELEASE_LTO", "off")
    if args.dry_run:
        print(json.dumps(dict(mode=args.mode, release_lto=env["CARGO_PROFILE_RELEASE_LTO"],
                              commands=commands(args.mode), reference_smoke=True,
                              gpu_smoke=args.mode == "gpu"), indent=2))
        return 0
    try:
        output = fresh_output(args.out)
        print(f"Evidence: {output}", flush=True)
        run(args.mode, output, env)
    except (Exception, KeyboardInterrupt) as error:
        print(str(error) or type(error).__name__, file=sys.stderr)
        return 1
    print(f"PASS: {output / 'summary.json'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
