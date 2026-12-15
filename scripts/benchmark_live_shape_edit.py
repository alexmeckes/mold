#!/usr/bin/env python3
"""Paired warm 2.4 -> 2.7 width edit on the exact retained 62-module input.

CPU JSONL transport, execution and decoding are timed. Each operation independently
reloads and warms its initial state with the same hierarchy query. One excluded
warmup precedes three alternating pairs; saves and verification are untimed.
"""
import argparse
import hashlib
from collections import defaultdict
import json
import math
from pathlib import Path
import platform
import statistics
from benchmark_deep_runtime import Comparison, WireSession, discovery, parameters
from benchmark_incremental_placement import file_hash, save
from benchmark_mesh_processing import ROOT

INITIAL_SHA256 = "58246abdc833bfca90337be6761606ecc712f59fe2040f8da0bf9e20036393fe"


def curve(width, height=1.6):
    # Independent cubic evaluation of the authored four eight-segment spans.
    k = 0.5522847498307936
    (a, b) = (width / 2, height / 2)
    spans = [
        [(a, 0), (a, k * b), (k * a, b), (0, b)],
        [(0, b), (-k * a, b), (-a, k * b), (-a, 0)],
        [(-a, 0), (-a, -k * b), (-k * a, -b), (0, -b)],
        [(0, -b), (k * a, -b), (a, -k * b), (a, 0)],
    ]
    points = []
    for span in spans:
        for i in range(8):
            t = i / 8
            weights = [(1 - t) ** 3, 3 * (1 - t) ** 2 * t, 3 * (1 - t) * t * t, t**3]
            points.append(
                [sum((w * p[j] for (w, p) in zip(weights, span))) for j in range(2)]
            )
    return points


def physical_checks(hierarchy, width):
    parts = hierarchy["resolved"]["assembly"]["parts"]
    wall = list(parts["wall"]["mesh"]["vertices"].values())
    assert len(wall) == 8
    for x in (-6, 6):
        for y in (-1.6, 1.6):
            for z in (-0.02, 0.1):
                assert min(math.dist(point, [x, y, z]) for point in wall) < 3e-5
    plate = list(parts["plate"]["mesh"]["vertices"].values())
    seal = list(parts["seal"]["mesh"]["vertices"].values())
    near = lambda a, b: math.isclose(a, b, rel_tol=0, abs_tol=3e-05)
    for axis, expected in [(0, width - 0.28), (1, 1.6 - 0.28), (2, 0.06)]:
        assert near(
            max((p[axis] for p in plate)) - min((p[axis] for p in plate)), expected
        )
    outline = [
        [
            (width / 2 - 0.14) * math.cos(i * math.tau / 32),
            (0.8 - 0.14) * math.sin(i * math.tau / 32),
        ]
        for i in range(32)
    ]
    assert all((min((math.dist(p[:2], q) for q in outline)) < 3e-05 for p in plate))
    path = curve(width)
    lengths = [math.dist(p, path[(i + 1) % 32]) for (i, p) in enumerate(path)]
    total = sum(lengths)
    for axis, extent in [(0, width + 0.08), (1, 1.68), (2, 0.08)]:
        assert near(max((p[axis] for p in seal)) - min((p[axis] for p in seal)), extent)
    assert near(min((p[2] for p in seal)), 0.36) and near(
        max((p[2] for p in seal)), 0.44
    )
    centers = [p + [0.4] for p in path]
    section_radius = math.sqrt(2) * 0.04
    assert all(
        (near(min((math.dist(p, c) for c in centers)), section_radius) for p in seal)
    )
    for center in centers:
        ring = [p for p in seal if near(math.dist(p, center), section_radius)]
        assert len(ring) == 4
        centroid = [sum(p[axis] for p in ring) / 4 for axis in range(3)]
        assert all(near(a, b) for a, b in zip(centroid, center))
    nodes = hierarchy["resolved"]["nodes"]
    clips = [n for n in nodes if n["path"][-1].get("pattern") == "clips"]
    assert len(clips) == 62 * 8
    parent_indices = defaultdict(list)
    for node in clips:
        parent_key = json.dumps(node["path"][:-1], sort_keys=True)
        parent_indices[parent_key].append(node["path"][-1]["index"][0])
        index = node["path"][-1]["index"][0]
        distance = (0.1 + index * total / 8) % total
        segment = 0
        while distance > lengths[segment]:
            distance -= lengths[segment]
            segment += 1
        t = distance / lengths[segment]
        expected = [
            (1 - t) * path[segment][j] + t * path[(segment + 1) % 32][j]
            for j in range(2)
        ]
        assert all(
            (
                near(a, b)
                for (a, b) in zip(node["local_frame"]["translation"], expected + [0.12])
            )
        )
        tangent = [
            (path[(segment + 1) % 32][j] - path[segment][j]) / lengths[segment]
            for j in range(2)
        ]
        rotation = node["local_frame"]["rotation"]
        assert all((near(rotation[j][0], tangent[j]) for j in range(2)))
    assert len(parent_indices) == 62
    assert all(
        (sorted(indices) == list(range(8)) for indices in parent_indices.values())
    )
    assert len(hierarchy["resolved"]["assembly"]["instances"]) == 621
    assert len(nodes) == 745
    return dict(
        wall_opening="not applicable: wall is an unchanged eight-vertex box",
        panel_dimensions_and_outline=True,
        seal_section_and_fit=True,
        independently_sampled_closed_path=True,
        clip_positions_and_tangents=496,
        sampled_path_length=total,
        width=width,
    )


def check_applied(comparison, index, revision, payload, out, before):
    """Full untimed correctness/reopening check, once per binary on warmup."""
    for name in ["wall", "seal", "plate", "clip"]:
        comparison.call(
            index, f"applied:mesh:{name}", dict(command="asset_get_mesh", part=name)
        )
    comparison.call(index, "applied:assemble", dict(command="asset_assemble"))
    (after, _) = comparison.call(
        index,
        "applied:hierarchy",
        dict(command="asset_inspect_subassemblies", expected_revision=revision + 1),
    )
    checks = physical_checks(after, 2.7)
    for name in ("wall", "clip"):
        assert after["part_sources"][name] == before["part_sources"][name]
        assert after["resolved"]["assembly"]["parts"][name] == before["resolved"]["assembly"]["parts"][name]
    checks["preserved_sources"] = ["wall", "clip"]
    blob = comparison.checkpoint(index, "applied")
    assert json.loads(blob)["payload"]["documents"] != payload["documents"]
    comparison.load(index, out / "applied-0.native.json", revision + 1, "reopened:load")
    comparison.call(
        index,
        "applied:hierarchy",
        dict(command="asset_inspect_subassemblies", expected_revision=revision + 1),
    )
    comparison.call(index, "applied:assemble", dict(command="asset_assemble"))
    comparison.checkpoint(index, "reopened", original=blob)
    return checks


def run(binaries, fixture, out):
    assert (
        file_hash(fixture) == INITIAL_SHA256
    ), "requires the exact retained initial fixture"
    checkpoint = out / "initial.native.json"
    checkpoint.write_bytes(fixture.read_bytes())
    payload = json.loads(checkpoint.read_bytes())["payload"]
    revision = payload["revision"]
    assert revision == 1
    assert (
        payload["snapshots"][payload["current"]]["parametric"]["parameters"]["width"][
            "value"
        ]
        == 2.4
    )
    responses = out / "wire-responses"
    responses.mkdir()
    (sessions, handles) = ([], [])
    report = dict(
        status="running",
        scope=__doc__,
        platform=platform.platform(),
        warmups=1,
        repeats=3,
        driver_sha256=file_hash(Path(__file__)),
        fixture_sha256=INITIAL_SHA256,
        binaries=[dict(path=str(p), sha256=file_hash(p)) for p in binaries],
        operations=[],
    )
    try:
        for index, binary in enumerate(binaries):
            log = (out / f"{index}.stderr").open("w")
            protocol = (out / f"{index}-protocol.jsonl").open("w")
            handles.extend([log, protocol])
            sessions.append(WireSession(binary, log, protocol, responses))
        comparison = Comparison(sessions, out)
        discovery(comparison)
        commands = parameters(dict(width=2.7))
        requests = dict(
            preview=dict(
                command="asset_preview", expected_revision=revision, commands=commands
            ),
            apply=dict(
                command="asset_apply",
                expected_revision=revision,
                request_id="live-width",
                commands=commands,
            ),
        )
        save(out / "requests.json", requests)
        for operation, request in requests.items():
            samples = [[], []]
            for repeat in range(4):
                for index in [0, 1] if repeat % 2 == 0 else [1, 0]:
                    comparison.load(index, checkpoint, revision, "initial:load")
                    (before, _) = comparison.call(
                        index,
                        "initial:hierarchy",
                        dict(
                            command="asset_inspect_subassemblies",
                            expected_revision=revision,
                        ),
                    )
                    if repeat == 0:
                        physical_checks(before, 2.4)
                    (result, elapsed) = comparison.call(index, operation, request)
                    if repeat:
                        samples[index].append(elapsed)
                    if operation == "preview":
                        assert result["valid"], result
                        if repeat == 0:
                            physical_checks(result["changes"]["subassemblies"], 2.7)
                            comparison.checkpoint(
                                index,
                                "preview-private",
                                original=checkpoint.read_bytes(),
                            )
                    else:
                        assert set(result["receipt"]["parts"]) == {"seal", "plate"}
                        comparison.revisions[index] = revision + 1
                        if repeat == 0:
                            report["physical_checks"] = check_applied(
                                comparison, index, revision, payload, out, before
                            )
            medians = [statistics.median(s) for s in samples]
            row = dict(
                operation=f"warm-{operation}",
                milliseconds=samples,
                median_ms=medians,
                speedup=medians[0] / medians[1],
                exact_complete_response_bytes=True,
            )
            report["operations"].append(row)
            print(json.dumps(row), flush=True)
        report["complete_response_sha256"] = {
            key: hashlib.sha256(wire).hexdigest()
            for (key, wire) in comparison.wires.items()
        }
        report.update(
            status="pass",
            preview_native_private=True,
            applied_native_exact=True,
            applied_meshes_and_assemblies_exact=True,
            reopened_native_exact=True,
        )
    except Exception as error:
        report.update(status="fail", error=repr(error))
        raise
    finally:
        for session in sessions:
            session.close()
        for handle in handles:
            handle.close()
        save(out / "summary.json", report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--fixture", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    out = args.out.resolve()
    assert out.is_relative_to((ROOT / "artifacts/local").resolve())
    out.mkdir(parents=True, exist_ok=False)
    run(
        [args.baseline.resolve(), args.candidate.resolve()], args.fixture.resolve(), out
    )


if __name__ == "__main__":
    main()
