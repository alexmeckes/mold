"""Check where a texture landmark lands as a native cubic sweep bends and widens."""
from collections import Counter, defaultdict
import copy
import json
from pathlib import Path
import struct
import tempfile

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, fixed_view, write_json
from mesh_kernel import Client

FIXTURE = ROOT / "docs/examples/keyed-furniture-leg.json"
BINARY = ROOT / "target/release/mesh-cli"
EDITS = (("baseline", None), ("path-edit", {"bend": 1.0}), ("scale-edit", {"width": 0.23}))


def f32(value):
    return struct.pack("!f", value)


def ring_numbers(mesh):
    caps = [face for face in mesh["faces"].values() if len(face["vertices"]) == 6]
    assert len(caps) == 2
    points = mesh["vertices"]
    start = min(caps, key=lambda f: sum(points[str(v)][2] for v in f["vertices"]))
    neighbors = defaultdict(set)
    for face in mesh["faces"].values():
        vertices = face["vertices"]
        for a, b in zip(vertices, vertices[1:] + vertices[:1]):
            neighbors[a].add(b)
            neighbors[b].add(a)
    current = set(start["vertices"])
    indices = {}
    for index in range(25):
        assert len(current) == 6 and current.isdisjoint(indices)
        indices.update(dict.fromkeys(current, index))
        current = {v for u in current for v in neighbors[u] if v not in indices}
    assert not current and len(indices) == len(points)
    return indices


def side_v_by_ring(mesh):
    indices = ring_numbers(mesh)
    values = defaultdict(set)
    for face in mesh["faces"].values():
        if len(face["vertices"]) == 4:
            for vertex, uv in zip(face["vertices"], face["corner_uvs"]):
                values[indices[vertex]].add(uv[1])
    assert len(values) == 25 and all(len(v) == 1 for v in values.values())
    return [next(iter(values[i])) for i in range(25)]


def check_mapping(ordinary, indexed):
    # Walk connected rings from the inlet cap. No generated vertex ID denotes a station.
    indices = ring_numbers(indexed)
    comparison = copy.deepcopy(indexed)
    landmarks = Counter()
    wall_count = 0
    for key, face in indexed["faces"].items():
        original = ordinary["faces"][key]
        if len(face["vertices"]) == 6:
            continue
        wall_count += 1
        for k, (vertex, uv) in enumerate(zip(face["vertices"], face["corner_uvs"])):
            station = indices[vertex]
            assert f32(uv[1]) == f32(station / 24)
            landmarks[(station, f32(uv[0]), f32(uv[1]))] += 1
            comparison["faces"][key]["corner_uvs"][k][1] = original["corner_uvs"][k][1]
    assert wall_count == 144
    # U, both cap UVs, positions, faces/edges, winding, flags, material and shading
    # must be bit-exact even though longitudinal sidewall V is allowed to differ.
    assert_polymesh_f32_exact(ordinary, comparison)
    return landmarks


def series(reference, policy, out):
    source = json.loads(FIXTURE.read_text())
    if policy:
        source["steps"][-1]["action"]["side_v_policy"] = policy
    states = {}
    with Client(BINARY, reference=reference) as client:
        for name, values in EDITS:
            command = ({"command": "set_parameters", "values": values} if values else
                       {"command": "define_program", "program": source})
            receipt = client.apply([command], detail="compact")["receipt"]
            states[name] = client.call({"command": "get_mesh"})["mesh"]
            if not reference and name == "path-edit":
                view = out / f"bent-{policy or 'chord_distance'}.html"
                client.call({"command": "view", "path": str(view), "compact_normals": True})
                fixed_view(view, states[name])
                with view.open("a") as stream:
                    stream.write("<script>window.setAttributeReviewMode('uv')</script>")

        native = out / f"{'cpu' if reference else 'wgpu'}-{policy or 'default'}.native.json"
        client.save_current(native)
        client.call({"command": "load", "expected_revision": receipt["revision"],
                     "path": str(native), "detail": "compact"})
        assert_polymesh_f32_exact(states["scale-edit"], client.call({"command": "get_mesh"})["mesh"])
    return states, receipt["backend"]


def main():
    out = Path(tempfile.mkdtemp(prefix="keyed-sweep-uv-", dir=ROOT / "artifacts/local"))
    print(out, flush=True)
    report = {"fixture": str(FIXTURE.relative_to(ROOT)), "cli_sha256": digest(BINARY), "executors": []}
    reference_states = None
    for reference in (True, False):
        ordinary, _ = series(reference, None, out)
        indexed, backend = series(reference, "station_index", out)
        if not reference:
            assert "wgpu" in backend
        mappings = [check_mapping(ordinary[k], indexed[k]) for k, _ in EDITS]
        assert mappings[0] == mappings[1] == mappings[2]
        before = side_v_by_ring(ordinary["baseline"])
        bent = side_v_by_ring(ordinary["path-edit"])
        diffs = [abs(a - b) for a, b in zip(before, bent)]
        assert max(diffs) > 0.018
        all_states = [(ordinary[k], indexed[k]) for k, _ in EDITS]
        if reference:
            reference_states = all_states
        else:
            for expected, actual in zip(reference_states, all_states):
                for a, b in zip(expected, actual):
                    assert_polymesh_f32_exact(a, b)
        report["executors"].append({"backend": backend, "wall_corner_slots": sum(mappings[0].values()),
                                    "maximum_default_v_shift_on_bend": max(diffs),
                                    "maximum_station_index_v_shift": 0.0, "native_reopen_matches": True})
    report["all_six_states_match_across_executors"] = True
    write_json(out / "summary.json", report)


if __name__ == "__main__":
    main()
