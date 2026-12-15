"""Measure the plane and radius of every ring in the editable hollow coolant elbow."""
import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
import sys
import tempfile

root = Path.cwd()
sys.path[:0] = [str(root / "sdk/python"), str(root / "scripts")]
from mesh_kernel import Client, KernelError
from mesh_program import ProgramDocument
from review_coolant_elbow import BEND, BORE, OUTER, PER_QUARTER, SIDES, elbow_program
from review_attribute_quality import assert_polymesh_f32_exact


def inspect(c, angle):
    state = c.inspect()
    mesh = c.call({"command": "get_mesh"})["mesh"]
    info = state["mesh"]
    assert (info["components"], info["boundary_edges"], info["euler_characteristic"]) == (1, 0, 0)
    assert info["signed_volume"] > 0
    count = math.ceil(abs(angle) / (90 / PER_QUARTER))
    def faces(role):
        return [mesh["faces"][str(e["id"])] for e in state["outputs"]["tube."+role]["entities"]]
    start, = faces("start_cap")
    end, = faces("end_cap")
    assert start["hole_names"] == end["hole_names"] == ["bore"]
    stats = {}
    for k, (role, radius) in enumerate((("outer_walls", OUTER), ("hole_walls.bore", BORE))):
        wall = faces(role)
        assert len(wall) == 2 * count * SIDES
        assert all(face["shading"] == "smooth" and face["material"] == k for face in wall)
        neighbors = defaultdict(set)
        for face in wall:
            tri = face["vertices"]
            for a,b in zip(tri, tri[1:]+tri[:1]):
                neighbors[a].add(b)
                neighbors[b].add(a)
        front = set(start["vertices"][k*SIDES:(k+1)*SIDES])
        seen = set()
        plane_error = radius_error = 0.
        for i in range(count+1):
            theta = math.radians(math.copysign(min(i*90/PER_QUARTER,abs(angle)),angle))
            center = [BEND*math.cos(theta), BEND*math.sin(theta), 0.]
            tangent = [-math.sin(theta), math.cos(theta), 0.]
            assert len(front) == SIDES
            for vertex in front:
                point = mesh["vertices"][str(vertex)]
                offset = [x-y for x,y in zip(point,center)]
                plane_error = max(plane_error, abs(sum(x*y for x,y in zip(offset,tangent))))
                radius_error = max(radius_error, abs(math.dist(point,center)-radius))
            if i == count:
                assert front == set(end["vertices"][k*SIDES:(k+1)*SIDES])
            seen.update(front)
            front = {w for v in front for w in neighbors[v] if w not in seen}
        assert not front and seen == set(neighbors)
        assert radius_error < 2e-7
        stats[role] = {"maximum_distance_to_ideal_plane":plane_error, "maximum_radius_error":radius_error,
                       "rings":count+1, "vertices_checked":len(seen)}
    return mesh,stats


def run(binary, old_binary, folder):
    results = {}
    cpu = {}
    for backend in ("reference", "gpu"):
        for frames in ("default", "analytic_arc"):
            with Client(binary, reference=backend == "reference") as c:
                doc = ProgramDocument(c)
                definition = elbow_program().program()
                definition["parameters"]["angle"].update(value=132.5,min=-135,max=135)
                if frames == "analytic_arc":
                    next(s["action"] for s in definition["steps"] if s["name"]=="tube")["station_frames"] = frames
                built = doc.build(definition)
                for angle in (132.5, -132.5):
                    if angle < 0:
                        doc.set_parameters(angle=angle)
                    mesh,stats = inspect(c, angle)
                    key = f"{frames}/{angle}"
                    if backend == "reference":
                        cpu[key] = mesh
                    else:
                        assert_polymesh_f32_exact(cpu[key], mesh)
                    worst = stats["outer_walls"]["maximum_distance_to_ideal_plane"]
                    assert (worst < 2e-7 if frames == "analytic_arc" else worst > 1e-3), stats
                    results[f"{backend}/{key}"] = {"executor":built["receipt"]["backend"], **stats}
                if frames == "analytic_arc":
                    native = folder/(backend+".mesh.json")
                    doc.save(native)
                    doc.load(native)
                    restored,_ = inspect(c,-132.5)
                    assert_polymesh_f32_exact(mesh,restored)
                    with Client(old_binary,reference=True) as old:
                        try:
                            ProgramDocument(old).load(native)
                        except KernelError as e:
                            results[f"{backend}/prior_reader_rejection"] = str(e)
                        else:
                            raise AssertionError("older reader accepted analytic frame native")
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for arg in ("candidate","baseline","out"):
        parser.add_argument("--"+arg,type=Path,required=True)
    args=parser.parse_args()
    with tempfile.TemporaryDirectory(dir=args.out.parent) as folder:
        result=run(args.candidate,args.baseline,Path(folder))
    args.out.write_text(json.dumps(result,indent=2)+"\n")
    print(json.dumps(result,indent=2))
