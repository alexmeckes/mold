"""Compare actual ordinary JSONL response bytes with unchanged elbow quality gates.

Requires the current release mesh-cli. Writes only to a new artifacts/local folder.
The repeated latency sample uses a warm reference process and alternates response modes.
"""
import json
from pathlib import Path
from statistics import median
import tempfile
import time

from review_coolant_elbow import (BINARY, MATERIALS, ROOT, check_bore, elbow_program,
                                  inspect_elbow)
from review_attribute_quality import assert_polymesh_f32_exact, digest, write_json
from mesh_kernel import Client, KernelError
from mesh_program import ProgramDocument


class WireClient(Client):
    """Retain lengths of actual UTF-8 stdout lines, including their newlines."""
    def __init__(self, *args, **kwargs):
        self.wire_lengths = []
        super().__init__(*args, **kwargs)

    def _read_responses(self):
        try:
            for line in self._process.stdout:
                self.wire_lengths.append(len(line))
                try:
                    self._responses.put(json.loads(line))
                except Exception as error:
                    self._responses.put(error)
        finally:
            self._responses.put(EOFError("mesh-cli closed its response stream"))

    def measured(self, request):
        start = time.perf_counter()
        response = self.call(request)
        return response, {"response_bytes": self.wire_lengths[-1],
                          "elapsed_seconds": time.perf_counter() - start}


def rejected(client, request):
    try:
        client.call(request)
    except KernelError as error:
        return error.response
    raise AssertionError("request unexpectedly succeeded")


def edit_request(revision, topology, detail):
    commands = [{"command": "set_parameters", "values": {"angle": 90}},
                {"command": "check_goals", "goals": [dict(topology, kind="topology")]}]
    return dict(command="prepare", request_id="compact-elbow-135-to-90",
                expected_revision=revision, commands=commands, **detail)


def measure_resident_latency(seed, topology):
    """Measure JSONL through decode. Setup/load stay outside the timed requests."""
    samples = {"full": [], "compact": []}
    with WireClient(BINARY, reference=True) as client:
        document = ProgramDocument(client)
        for pair in range(7):
            order = ("full", "compact") if pair % 2 == 0 else ("compact", "full")
            for mode in order:
                document.load(seed)
                detail = {"detail": "compact"} if mode == "compact" else {}
                _, discovery = client.measured(dict(command="describe_operation", operation="define_arc", **detail))
                prepared, prepare = client.measured(edit_request(client.revision, topology, detail))
                assert prepared["goals"]["passed"]
                revision = client.revision
                published, commit = client.measured(dict(command="commit", token=prepared["token"], **detail))
                assert published["current_revision"] == revision + 1
                if pair > 0:
                    times = {name: observation["elapsed_seconds"] * 1000
                             for name, observation in (("discovery", discovery), ("prepare", prepare), ("commit", commit))}
                    samples[mode].append(dict(times, total=sum(times.values())))
    return {"executor": "explicit-reference", "units": "milliseconds",
            "method": "one resident process, one warmup per mode, six measured pairs in alternating order, seed reloaded outside measurement; total is the three request round trips through JSON decode",
            "samples": samples, "median": {
                mode: {key: median(row[key] for row in rows) for key in rows[0]}
                for mode, rows in samples.items()}}


def run_case(folder, seed, reference, compact, topology, inlet):
    folder.mkdir()
    detail = {"detail": "compact"} if compact else {}
    with WireClient(BINARY, reference=reference) as c:
        _, discovery_measure = c.measured(dict(command="describe_operation", operation="define_arc", **detail))
        if compact:
            assert discovery_measure["response_bytes"] < 10000
        doc = ProgramDocument(c)
        doc.load(seed)
        base = c.inspect()["revision"]
        request = edit_request(base, topology, detail)
        prepared, prepare_measure = c.measured(request)
        assert prepared["base_revision"] == base and not prepared["replayed"]
        assert prepared["goals"]["passed"]
        assert prepared["goals"]["results"][0]["measured"] == list(topology.values())
        committed, commit_measure = c.measured(dict(command="commit", token=prepared["token"], **detail))
        assert committed["receipt"]["revision"] == base + 1
        assert committed["receipt"]["goals"]["passed"]
        assert committed["receipt"]["goals"]["results"][0]["measured"] == list(topology.values())
        if compact:
            assert prepare_measure["response_bytes"] < 10000
            assert commit_measure["response_bytes"] < 10000
        mesh, points, sections, geometry = inspect_elbow(c, 90)
        assert sections[0] == inlet
        viewer = folder / "elbow-90.html"
        c.call({"command": "view", "path": str(viewer), "materials": MATERIALS,
                "compact_normals": True})
        check_bore(viewer, points)
        state = folder / "committed.mesh.json"
        doc.save(state)
        # Save before recovery probes so full and compact native history compares exactly.
        replay, replay_measure = c.measured(request)
        assert replay["replayed"]
        receipt = c.call(dict(command="commit", token=replay["token"], **detail))["receipt"]
        assert receipt["replayed"] and receipt["revision"] == base + 1
        assert c.inspect()["revision"] == base + 1
        rejected(c, dict(request, request_id="stale-elbow"))
        discard_request = dict(request, request_id="discard-elbow", expected_revision=base + 1)
        discarded = c.call(discard_request)
        c.call({"command": "discard", "token": discarded["token"]})
        rejected(c, dict(command="commit", token=discarded["token"], **detail))
        bad_commands = [request["commands"][0], {"command": "check_goals", "goals": [
            dict(topology, kind="topology", vertices=topology["vertices"] + 1)]}]
        rejected(c, dict(discard_request, request_id="failed-goal-elbow", commands=bad_commands))
        assert c.inspect()["revision"] == base + 1
        stale = c.call(dict(discard_request, request_id="stale-token-elbow"))
        c.call({"command": "apply", "request_id": "advance-elbow", "expected_revision": base + 1,
                "commands": [{"command": "set_parameters", "values": {"angle": 135}}]})
        rejected(c, dict(command="commit", token=stale["token"], **detail))
        inspect_elbow(c, 135)
        doc.load(state)
        reopened, _, reopened_sections, _ = inspect_elbow(c, 90)
        assert_polymesh_f32_exact(mesh, reopened)
        assert reopened_sections == sections
        return mesh, json.loads(state.read_text()), {
            "executor": committed["receipt"]["backend"], "detail": "compact" if compact else "default_full",
            "discovery": discovery_measure, "prepare": prepare_measure, "commit": commit_measure, "replay_prepare": replay_measure,
            "geometry": geometry, "fixed_inlet_vertices": sum(map(len, inlet)),
            "continuous_bore_probe_clear": True,
            "replay_stale_discard_reopen_passed": True,
            "failed_goal_and_stale_token_rejected": True,
            "committed_state": str(state.relative_to(folder.parent)),
            "committed_state_sha256": digest(state)}


def main():
    local = ROOT / "artifacts/local"
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="compact-responses-", dir=local))
    print(out, flush=True)
    seed = out / "seed-135.mesh.json"
    with Client(BINARY, reference=True) as c:
        doc = ProgramDocument(c)
        doc.build(elbow_program())
        topology = dict(vertices=416, edges=1184, faces=770, components=1, closed_components=1)
        stats = c.inspect()["mesh"]
        assert all(stats[key] == topology[key] for key in ("vertices", "edges", "faces", "components"))
        doc.set_parameters(angle=135)
        _, _, sections, _ = inspect_elbow(c, 135)
        inlet = sections[0]
        doc.save(seed)
    reports, backend_meshes = {}, []
    for backend, reference in (("reference", True), ("wgpu", False)):
        full = run_case(out / f"{backend}-full", seed, reference, False, topology, inlet)
        compact = run_case(out / f"{backend}-compact", seed, reference, True, topology, inlet)
        assert_polymesh_f32_exact(full[0], compact[0])
        assert full[1] == compact[1], "full and compact native states differ"
        reports[backend] = {"full": full[2], "compact": compact[2],
                            "native_state_identical": True, "mesh_identical": True}
        backend_meshes.append(full[0])
    assert_polymesh_f32_exact(*backend_meshes)
    report = out / "report.json"
    write_json(report, {"driver": "scripts/benchmark_compact_responses.py",
        "binary_sha256": digest(BINARY), "seed": seed.name, "seed_sha256": digest(seed),
        "wire_bytes_include_newline": True, "topology_goal": topology,
        "timing_policy": "single run diagnostic, no performance conclusion",
        "resident_latency": measure_resident_latency(seed, topology),
        "backends_mesh_exact": True, "reports": reports})
    print(report, flush=True)


if __name__ == "__main__":
    main()
