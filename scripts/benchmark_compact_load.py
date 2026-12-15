"""Measure ordinary load on the editable elbow and verify the subsequent edit."""
import json
from pathlib import Path
from statistics import median
import tempfile

from benchmark_compact_responses import WireClient
from review_attribute_quality import assert_polymesh_f32_exact, digest, write_json
from review_coolant_elbow import BINARY, ROOT, Client, ProgramDocument, check_bore, inspect_elbow


def measure_load(seed):
    """Time a single JSONL load through decoding, with native validation on each call."""
    timings = {"full": [], "compact": []}
    sizes = {}
    with WireClient(BINARY, reference=True) as client:
        client.inspect()
        for pair in range(7):
            order = ("full", "compact") if pair % 2 == 0 else ("compact", "full")
            for mode in order:
                request = {"command": "load", "path": str(seed), "expected_revision": client.revision}
                if mode == "compact":
                    request["detail"] = mode
                result, sample = client.measured(request)
                assert result["program"]["parameters"]["angle"]["value"] == 135
                size = sample["response_bytes"]
                assert size == sizes.setdefault(mode, size)
                if pair:
                    timings[mode].append(sample["elapsed_seconds"] * 1000)
    assert sizes["compact"] < 1000
    return {"executor": "explicit-reference", "response_bytes_including_newline": sizes,
            "method": "one resident process, same saved file, one warmup per mode, six alternating pairs; wall milliseconds include native load, validation and JSON decode",
            "samples_ms": timings, "median_ms": {mode: median(rows) for mode, rows in timings.items()}}


def reopen_and_edit(seed, folder, reference, mode, inlet):
    folder.mkdir()
    goal = dict(kind="topology", vertices=416, edges=1184, faces=770,
                components=1, closed_components=1)
    with WireClient(BINARY, reference=reference) as client:
        doc = ProgramDocument(client)
        client.inspect()  # Both arms start with an observed revision.
        offset = len(client.wire_lengths)
        args = {"detail": "compact"} if mode == "compact" else {}
        loaded = doc.load(seed, **args)
        load_sizes = client.wire_lengths[offset:]
        param = loaded["program"]["parameters"]["angle"]
        assert param == {"min": 90, "max": 135, "value": 135}
        assert client.revision == loaded["revision"]
        with client.prepare([{"command": "set_parameters", "values": {"angle": 90}}],
                            goals=[goal], request_id="edit-reopened-elbow", detail="compact") as preview:
            assert preview.result["goals"]["passed"]
            receipt = preview.commit()["receipt"]
        assert receipt["revision"] == loaded["revision"] + 1
        mesh, points, sections, _ = inspect_elbow(client, 90)
        assert sections[0] == inlet
        viewer = folder / "elbow.html"
        client.call({"command": "view", "path": str(viewer)})
        check_bore(viewer, points)
        native = folder / "edited.mesh.json"
        doc.save(native)
        return mesh, {"document_id": loaded["document_id"], "loaded_revision": loaded["revision"],
                      "published_revision": receipt["revision"], "executor": receipt["backend"],
                      "native_sha256": digest(native), "sdk_load_response_sizes": load_sizes,
                      "measured_topology": receipt["goals"]["results"][0]["measured"],
                      "inlet_vertices_fixed": sum(map(len, inlet)), "bore_probe_clear": True}


def main():
    local = ROOT / "artifacts/local"
    local.mkdir(exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix="compact-load-", dir=local))
    print(folder, flush=True)
    program = ROOT / "artifacts/coolant-elbow-arc/program.json"
    with tempfile.TemporaryDirectory(dir=folder) as work:
        scratch = Path(work)
        seed = scratch / "elbow-135.mesh.json"
        with Client(BINARY, reference=True) as client:
            ProgramDocument(client).build(json.loads(program.read_text()))
            _, _, sections, _ = inspect_elbow(client, 135)
            client.save_current(seed)
        seed_digest = digest(seed)
        timing = measure_load(seed)
        reports, meshes = {}, []
        for name, reference in (("reference", True), ("wgpu", False)):
            arms, states = {}, []
            for mode in ("full", "compact"):
                mesh, arms[mode] = reopen_and_edit(seed, scratch / f"{name}-{mode}", reference, mode, sections[0])
                states.append(mesh)
            assert_polymesh_f32_exact(*states)
            assert arms["full"]["document_id"] == arms["compact"]["document_id"]
            assert arms["full"]["native_sha256"] == arms["compact"]["native_sha256"]
            assert arms["compact"]["sdk_load_response_sizes"] == [timing["response_bytes_including_newline"]["compact"]]
            reports[name] = arms
            meshes.append(states[0])
        assert_polymesh_f32_exact(*meshes)
    write_json(folder / "report.json", {"driver": "scripts/benchmark_compact_load.py",
               "cli_sha256": digest(BINARY), "program_sha256": digest(program),
               "seed_sha256": seed_digest, "load": timing, "workflow": reports,
               "exact_cross_executor_mesh": True})


if __name__ == "__main__":
    main()
