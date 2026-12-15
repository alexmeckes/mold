"""Verify a game cable between level mounts and after lifting one mount."""
from collections import defaultdict
import math
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from mesh_kernel import Client, KernelError
from mesh_program import Parameter, Program, ProgramDocument, output_target

BINARY = ROOT / "target/release/mesh-cli"
INTERVALS = 48
SIDES = 12
RADIUS = 0.025
MAX_DEFICIT = 0.00015


def anchors(u0):
    # Forward catenary with a=1, H=2 and a translated gravity-plane origin.
    # This fixture never inverts the authored length to generate expected geometry.
    u1 = u0 + 2
    return math.cosh(u1)-math.cosh(u0), math.sinh(u1)-math.sinh(u0)


def fixture():
    p = Program()
    height, length = anchors(-1)
    p.add("route", "define_catenary", start=[0, 0, 0],
          end=[2, 0, Parameter("mount_height", height, 0, 1.5)],
          gravity_direction=[0, 0, -1], length=Parameter("cable_length", length, 1, 3),
          segments=INTERVALS, max_chord_deficit=Parameter("deficit", MAX_DEFICIT, 0.000001, 0.001))
    p.add("jacket", "define_profile", outer={"kind": "circle", "center": [0, 0],
                                             "radius": RADIUS, "segments": SIDES}, holes=[])
    p.add("cable", "sweep_path_resources", path="route", profile="jacket",
          up=[0, 1, 0], capped=True, material=1)
    p.edit("jacket_finish", output_target("cable", "outer_walls", "face",
           count=2*SIDES*INTERVALS), "set_face_shading", shading="smooth")
    return p


def measure(client, doc, identity, u0):
    height, length = anchors(u0)
    path = doc.inspect_path("route", document_id=identity, revision=client.revision)["report"]
    expected = [[x, 0, math.cosh(u0+x)-math.cosh(u0)] for x in (2*i/INTERVALS for i in range(INTERVALS+1))]
    assert path["points"][0] == [0, 0, 0] and path["points"][-1] == [2, 0, height]
    assert len(path["points"]) == len(expected)
    err = max(math.dist(a, b) for a, b in zip(expected, path["points"]))
    assert err < 1e-12
    polyline_length = sum(math.dist(a,b) for a,b in zip(expected, expected[1:]))
    assert abs(path["length"]-polyline_length) < 1e-12
    assert 0 < length - path["length"] <= MAX_DEFICIT

    state = client.inspect()
    stats = state["mesh"]
    assert stats["components"] == 1 and stats["euler_characteristic"] == 2
    assert stats["boundary_edges"] == 0 and stats["signed_volume"] > 0
    mesh = client.call({"command":"get_mesh"})["mesh"]
    def faces(role):
        return [mesh["faces"][str(e["id"])] for e in state["outputs"]["cable."+role]["entities"]]
    start, = faces("start_cap")
    end, = faces("end_cap")
    walls = faces("outer_walls")
    assert len(walls) == INTERVALS*SIDES*2
    neighbors = defaultdict(set)
    for wall in walls:
        assert wall["shading"] == "smooth" and wall["material"] == 1
        ids = wall["vertices"]
        for a, b in zip(ids, ids[1:]+ids[:1]):
            neighbors[a].add(b)
            neighbors[b].add(a)
    current, visited, radius_error, center_error = set(start["vertices"]), set(), 0., 0.
    for i, point in enumerate(expected):
        assert len(current) == SIDES
        ring = [mesh["vertices"][str(v)] for v in current]
        center = [sum(axis)/SIDES for axis in zip(*ring)]
        center_error = max(center_error, math.dist(center, point))
        radius_error = max(radius_error, *(abs(math.dist(v, point)-RADIUS) for v in ring))
        if i == INTERVALS:
            assert current == set(end["vertices"])
        visited.update(current)
        current = {v for u in current for v in neighbors[u] if v not in visited}
    assert visited == set(neighbors) and not current
    assert center_error < 3e-7 and radius_error < 3e-7
    floor_clearance = min(v[2] for v in mesh["vertices"].values()) + 0.65
    assert floor_clearance > 0.07
    return mesh, {"stations": len(expected), "analytic_length": length, "chord_length": path["length"],
                  "sampled_deficit": length-path["length"], "maximum_path_error": err,
                  "maximum_ring_center_error": center_error, "maximum_radius_error": radius_error,
                  "jacket_clearance_above_floor": floor_clearance}


def review(reference, folder, out):
    with Client(BINARY, reference=reference) as client:
        doc = ProgramDocument(client)
        built = doc.build(fixture())
        identity = client.inspect()["document_id"]
        original, equal = measure(client, doc, identity, -1)
        height, length = anchors(-0.5)
        doc.set_parameters(mount_height=height, cable_length=length)
        lifted, unequal = measure(client, doc, identity, -0.5)
        for label, changes in (("length", {"cable_length": 2.0}), ("deficit", {"deficit": 0.000001})):
            previous_revision = client.revision
            try:
                with client.prepare([{"command":"set_parameters","values":changes}], detail="compact"):
                    raise AssertionError(f"invalid candidate accepted: {changes}")
            except KernelError as error:
                assert label in str(error).lower(), error
            assert client.revision == previous_revision
        if not reference:
            client.call({"command":"view","path":str(out/"lifted-cable.html"),"compact_normals":True,
                         "materials":{"1":{"base_color":[0.13,0.23,0.30],"roughness":0.48}}})
        native = folder/"cable.native.json"
        client.save_current(native)
        doc.load(native, detail="compact")
        assert_polymesh_f32_exact(lifted, client.call({"command":"get_mesh"})["mesh"])
        height, length = anchors(-1)
        doc.set_parameters(mount_height=height, cable_length=length)
        _, again = measure(client, doc, identity, -1)
        assert again == equal
        return [original, lifted], {"executor":built["receipt"]["backend"], "level_mounts":equal,
                                    "lifted_mount":unequal, "undersized_or_over_deficit_rejected":True,
                                    "reopened_exact":True, "reedit_matches":True}


def main():
    out = Path(tempfile.mkdtemp(prefix="hanging-game-cable-", dir=ROOT/"artifacts/local"))
    print(out, flush=True)
    with tempfile.TemporaryDirectory(dir=out) as work:
        cpu, ref_report = review(True, Path(work), out)
        gpu, gpu_report = review(False, Path(work), out)
        assert len(cpu) == len(gpu)
        for a,b in zip(cpu,gpu):
            assert_polymesh_f32_exact(a,b)
    write_json(out/"summary.json", {"driver":"scripts/review_hanging_cable.py","cli_sha256":digest(BINARY),
               "reference":ref_report,"wgpu":gpu_report,"exact_cross_executor_meshes":True})


if __name__ == "__main__":
    main()
