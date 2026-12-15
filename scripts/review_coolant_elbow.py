"""Replay a hollow coolant elbow, measuring its centerline, walls and open bore."""
from collections import defaultdict
import math
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, assert_polymesh_f32_exact, digest, write_json
from mesh_kernel import Client
from mesh_program import Parameter, Program, ProgramDocument, output_target
from verify_connected_bevels import canonical_mesh
from verify_environment_cottage import segment_hits
from verify_local_parts import snapshot_from_html

BINARY = ROOT / "target/release/mesh-cli"
BEND, OUTER, BORE = 0.50, 0.10, 0.07
PER_QUARTER, SIDES = 12, 16
MATERIALS = {"0": {"base_color": [0.14, 0.42, 0.42], "metallic": 0.55, "roughness": 0.30},
             "1": {"base_color": [0.08, 0.15, 0.16], "metallic": 0.35, "roughness": 0.42}}


def elbow_program():
    p = Program()
    p.add("bend", "define_arc", center=[0, 0, 0], normal=[0, 0, 1], start_direction=[1, 0, 0],
          radius=BEND, sweep_degrees=Parameter("angle", 90, 90, 135), segments_per_quarter=PER_QUARTER)
    def circle(radius):
        return {"kind": "circle", "center": [0, 0], "radius": radius, "segments": SIDES}
    p.add("section", "define_profile", outer=circle(OUTER), holes=[{"name": "bore", "shape": circle(BORE)}])
    p.add("tube", "sweep_path_resources", path="bend", profile="section", up=[0, 0, 1], capped=True, material=0)
    counts = {"min_count": 2*SIDES*PER_QUARTER, "max_count": 3*SIDES*PER_QUARTER}
    for step, role in [("outside", "outer_walls"), ("inside", "hole_walls.bore")]:
        target = output_target("tube", role, "face", **counts)
        p.edit(step, target, "set_face_shading", shading="smooth")
        if role == "hole_walls.bore":
            p.edit("bore_finish", target, "set_material", material=1)
    return p


def inspect_elbow(c, angle):
    doc = c.inspect()
    mesh = c.call({"command": "get_mesh"})["mesh"]
    points = c.call({"command": "inspect_program_path", "name": "bend", "program": doc["program"]})["report"]["points"]
    assert len(points) == int(angle*PER_QUARTER/90)+1
    for i, p in enumerate(points):
        theta = math.radians(i*90/PER_QUARTER)
        assert math.dist(p, (BEND*math.cos(theta), BEND*math.sin(theta), 0.)) < 2e-15

    def faces(role):
        return [mesh["faces"][str(e["id"])] for e in doc["outputs"]["tube."+role]["entities"]]
    def rings(role):
        face, = faces(role)
        assert face["hole_names"] == ["bore"] and face["hole_starts"] == [SIDES]
        return set(face["vertices"][:SIDES]), set(face["vertices"][SIDES:])
    inlet, outlet = rings("start_cap"), rings("end_cap")
    sections = [[] for _ in points]

    # Follow each wall from its inlet loop through every section to its outlet.
    errors = {}
    for k, (role, radius) in enumerate([("outer_walls", OUTER), ("hole_walls.bore", BORE)]):
        walls = faces(role)
        assert len(walls) == 2*SIDES*(len(points)-1)
        neighbors = defaultdict(set)
        for f in walls:
            a, b, d = f["vertices"]
            for v, w in [(a,b), (b,d), (d,a)]:
                neighbors[v].add(w)
                neighbors[w].add(v)
        front, seen, worst = inlet[k], set(), 0.
        for i, p in enumerate(points):
            assert len(front) == SIDES
            coordinates = [mesh["vertices"][str(v)] for v in front]
            sections[i].append(sorted(map(tuple, coordinates)))
            center = [sum(axis)/SIDES for axis in zip(*coordinates)]
            assert math.dist(center, p) < 2e-7
            worst = max(worst, *(abs(math.dist(q, p) - radius) for q in coordinates))
            if i == len(points)-1:
                assert front == outlet[k]
            seen.update(front)
            front = {w for v in front for w in neighbors[v] if w not in seen}
        assert not front and seen == neighbors.keys() and worst < 2e-7
        errors[role] = worst
    stats = doc["mesh"]
    assert stats["components"] == 1 and stats["boundary_edges"] == 0 and stats["euler_characteristic"] == 0
    assert stats["signed_volume"] > 0
    return mesh, points, sections, {"angle": angle, "stations": len(points), "inlet": points[0],
                                    "outlet": points[-1], "maximum_section_radius_error": errors}


def check_bore(viewer, points):
    snapshot = snapshot_from_html(viewer.read_text())
    def extend(end, inside):
        return [a + (a-b)*0.2 for a, b in zip(end, inside)]
    before = extend(points[0], points[1])
    after = extend(points[-1], points[-2])
    route = [before, *points, after]
    assert all(not segment_hits(snapshot, a, b, prefix="") for a, b in zip(route, route[1:]))
    # Positive controls cross solid material on each annular end.
    for outside, end in [(before, points[0]), (after, points[-1])]:
        inside = [2*a-b for a, b in zip(end, outside)]
        offset = (OUTER+BORE)/2
        assert segment_hits(snapshot, [*outside[:2], offset], [*inside[:2], offset], prefix="")


def review(folder, reference):
    with Client(BINARY, reference=reference) as c:
        doc = ProgramDocument(c)
        built = doc.build(elbow_program())
        states, reports = {}, {}
        for angle in (90, 135):
            if angle == 135:
                doc.set_parameters(angle=135)
            mesh, points, sections, report = inspect_elbow(c, angle)
            states[angle] = mesh
            if angle == 90:
                quarter, original_sections = points, sections
            else:
                assert points[:len(quarter)] == quarter
                assert sections[:len(quarter)-1] == original_sections[:-1]
            viewer = folder / f"elbow-{angle}.html"
            c.call({"command": "view", "path": str(viewer), "materials": MATERIALS, "compact_normals": True})
            check_bore(viewer, points)
            reports[angle] = dict(report, continuous_bore_probe_clear=True)
        checkpoint = folder / "elbow.mesh.json"
        doc.save(checkpoint)
        doc.load(checkpoint)
        restored, path, sections, _ = inspect_elbow(c, 135)
        assert_polymesh_f32_exact(states[135], restored)
        assert sections[:len(quarter)-1] == original_sections[:-1] and path[:len(quarter)] == quarter
        if not reference:
            doc.export_glb(folder / "elbow.glb", options={"materials": {
                k: dict(v, base_color=[*v["base_color"], 1], double_sided=False) for k,v in MATERIALS.items()}})
            write_json(folder / "program.json", c.inspect()["program"])
        doc.set_parameters(angle=90)
        restored, path, sections, _ = inspect_elbow(c, 90)
        assert path == quarter and sections == original_sections
        assert canonical_mesh(restored) == canonical_mesh(states[90])
        return states, {"executor": built["receipt"]["backend"], "cases": reports,
                        "original_centerline_prefix_exact": True, "fixed_inlet_vertices": sum(map(len, sections[0])),
                        "fixed_wall_sections_before_former_outlet": len(quarter)-1,
                        "save_reopen_and_reedit": True}


if __name__ == "__main__":
    local = ROOT / "artifacts/local"
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="coolant-elbow-", dir=local))
    print(out, flush=True)
    meshes, reports = [], {}
    for backend in ("reference", "wgpu"):
        folder = out / backend
        folder.mkdir()
        result, reports[backend] = review(folder, backend == "reference")
        meshes.append(result)
    for angle in (90, 135):
        assert_polymesh_f32_exact(meshes[0][angle], meshes[1][angle])
    write_json(out / "comparison.json", {"driver": "scripts/review_coolant_elbow.py",
               "cli_sha256": digest(BINARY), "bend_radius": BEND, "outer_diameter": 2*OUTER,
               "bore_diameter": 2*BORE, "identical_elbow_meshes": True, "reports": reports})
