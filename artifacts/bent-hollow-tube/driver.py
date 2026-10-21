"""One recorded JSONL-only GPU acceptance attempt. Run after production freeze.

Uses the release CLI; refuses to overwrite any existing attempt logs.
Bent volume is observed, not claimed as an analytic curved-tube result.
"""
import json
import math
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "artifacts/bent-hollow-tube"
SEGMENTS = 12


def signature(state):
    mesh = state["mesh"]
    vertices = mesh["vertex_details"]
    return {
        json.dumps([face["material"], vertices[str(vertex)], uv], separators=(",", ":"))
        for face in mesh["face_details"]
        for vertex, uv in zip(face["vertices"], face["corner_uvs"])
    }


class Session:
    def __init__(self):
        for name in ("report.json", "commands.jsonl", "responses.jsonl", "stderr.log"):
            if (OUT / name).exists():
                raise SystemExit("Existing attempt retained; archive it before running again.")
        self.commands = (OUT / "commands.jsonl").open("w")
        self.responses = (OUT / "responses.jsonl").open("w")
        self.stderr = (OUT / "stderr.log").open("w")
        self.process = subprocess.Popen(
            [str(ROOT / "target/release/mesh-cli"), "run"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.stderr,
            text=True, bufsize=1,
        )
        self.revision = 0
        self.requests = 0
        self.rejections = 0
        self.serial = 0
        self.steps = []
        self.evidence = {}
        self.failures = []

    def send(self, request, reject=False):
        self.requests += 1
        line = json.dumps(request, separators=(",", ":"))
        self.commands.write(line + "\n")
        self.commands.flush()
        self.process.stdin.write(line + "\n")
        self.process.stdin.flush()
        response_line = self.process.stdout.readline()
        if not response_line:
            raise RuntimeError("CLI exited: " + (OUT / "stderr.log").read_text())
        self.responses.write(response_line)
        self.responses.flush()
        response = json.loads(response_line)
        if not response["ok"]:
            if reject:
                self.rejections += 1
                return response
            raise RuntimeError(response)
        if reject:
            raise RuntimeError("Intentionally invalid request unexpectedly succeeded")
        result = response["result"]
        self.revision = result.get("current_revision", result.get("revision", self.revision))
        return result

    def apply(self, label, command, reject=False):
        self.serial += 1
        return self.send({"command": "apply", "request_id": f"tube-{self.serial}-{label}",
                          "expected_revision": self.revision, "commands": [command]}, reject)

    def verify(self, label, outer, bore, straight=False):
        state = self.send({"command": "inspect"})
        mesh = state["mesh"]
        assert mesh["boundary_edges"] == 0 and mesh["components"] == 1
        assert mesh["euler_characteristic"] == 0 and mesh["signed_volume"] > 0
        faces = mesh["face_details"]
        counts = {m: sum(f["material"] == m for f in faces) for m in (1, 2)}
        assert counts == {1: 48, 2: 48}, counts
        assert not self.send({"command": "intersections"})["intersections"]
        ray = self.send({"command": "ray_cast", "origin": [0, 0, .1], "direction": [0, 0, -1]})
        assert ray["hit"] is None
        nearest = self.send({"command": "nearest", "point": [0, 0, 1]})
        face = next(f for f in faces if f["id"] == nearest["hit"]["face"])
        assert face["material"] == 2
        distance = nearest["hit"]["distance"]
        if straight:
            assert abs(distance - bore * math.cos(math.pi / SEGMENTS)) < 1e-5
        else:
            # The transported bisector frame changes the interpolated section.
            # This is a bounded inner-wall distance check, not constant thickness.
            assert .85 * bore < distance < 1.01 * bore
        for role in ("tube.start_cap", "tube.end_cap"):
            assert len(self.send({"command": "resolve", "name": role})["references"]) == 1
        seam_count = sum(e["seam"] for e in mesh["edge_details"].values())
        assert seam_count > 0
        start = self.send({"command": "resolve", "name": "tube.start_cap"})["references"][0]
        cap = next(f for f in faces if f["id"] == start["entity"]["id"])
        radii = [math.hypot(*mesh["vertex_details"][str(v)][:2]) for v in cap["vertices"]]
        assert all(min(abs(r - outer), abs(r - bore)) < 1e-5 for r in radii)
        item = {"topology": {k: mesh[k] for k in ("vertices", "edges", "faces", "triangles", "boundary_edges", "components", "euler_characteristic")},
                "bounds": mesh["bounds"], "observed_volume": mesh["signed_volume"],
                "material_counts": counts, "entry_bore_ray": ray, "inner_wall_nearest": nearest,
                "start_ring_outer_radius": outer, "start_ring_bore_radius": bore,
                "start_ring_radial_wall_thickness": outer - bore, "seam_edges": seam_count}
        if straight:
            expected = SEGMENTS / 2 * math.sin(2 * math.pi / SEGMENTS) * (outer ** 2 - bore ** 2) * 7
            assert abs(mesh["signed_volume"] - expected) < 2e-4
            item.update(analytic_straight_volume=expected, volume_error=mesh["signed_volume"] - expected)
        self.evidence[label] = item
        self.steps.append(label)
        return state

    def run(self):
        caps = self.send({"command": "capabilities"})
        assert caps["backend"] != "explicit-reference" and caps.get("adapter")
        self.evidence.update(backend=caps["backend"], adapter=caps["adapter"])
        program = json.loads((OUT / "tube-program.json").read_text())
        self.apply("define", {"command": "define_program", "program": program})
        self.verify("straight_analytic_baseline", 1, .65, True)
        old = self.send({"command": "resolve", "name": "tube.hole_walls.bore"})["references"][0]
        self.apply("bend", {"command": "set_parameters", "values": {"bend": 3, "outer_radius": 1.1, "bore_radius": .7}})
        self.verify("bent_radius_regeneration", 1.1, .7)
        self.evidence["stale_reference"] = self.send({"command": "check_ref", "reference": old}, True)
        for label, values in (("invalid_wall", {"bore_radius": 1.2}),
                              ("zero_path_segment", {"length": 0}),
                              ("reversing_path", {"bend": 0, "endpoint_z": -1})):
            before = self.send({"command": "inspect"})
            bad = self.apply(label, {"command": "set_parameters", "values": values}, True)
            assert bad["diagnostic"]["code"] == "program_failed"
            assert self.send({"command": "inspect"}) == before
            self.evidence[label] = bad
            self.steps.append(label + "_rejected_atomically")
        self.apply("recover_twist", {"command": "set_parameters", "values": {"bore_radius": .72, "twist": 20}})
        self.verify("twist_recovery", 1.1, .72)
        history = self.send({"command": "history"})
        saved = self.send({"command": "inspect"})
        self.send({"command": "save", "path": str(OUT / "document.json")})
        self.send({"command": "load", "path": str(OUT / "document.json"), "expected_revision": self.revision})
        assert self.send({"command": "inspect"}) == saved
        assert self.send({"command": "history"}) == history
        self.steps.append("native_program_reopened")
        self.apply("after_reopen", {"command": "set_parameters", "values": {"twist": 10}})
        native = self.verify("edit_after_reopen", 1.1, .72)
        self.send({"command": "save", "path": str(OUT / "document.json")})
        self.send({"command": "export_obj", "path": str(OUT / "document.obj")})
        self.send({"command": "view", "path": str(OUT / "document.html")})
        self.send({"command": "import_obj", "path": str(OUT / "document.obj"), "expected_revision": self.revision})
        imported = self.send({"command": "inspect"})
        mesh = imported["mesh"]
        assert mesh["boundary_edges"] == 0 and mesh["components"] == 1 and mesh["euler_characteristic"] == 0
        assert abs(mesh["signed_volume"] - native["mesh"]["signed_volume"]) < 1e-5
        assert signature(native) == signature(imported)
        assert not self.send({"command": "intersections"})["intersections"]
        assert self.send({"command": "ray_cast", "origin": [0, 0, .1], "direction": [0, 0, -1]})["hit"] is None
        self.evidence["obj_roundtrip"] = {"material_uv_position_signature_preserved": True, "genus": 1,
                                           "volume_preserved": True, "entry_bore_ray_misses": True}
        self.send({"command": "save", "path": str(OUT / "obj-reimport.json")})
        self.steps.append("obj_roundtrip_and_viewer_exports")

    def finish(self):
        self.process.stdin.close()
        self.process.wait(timeout=60)
        self.commands.close()
        self.responses.close()
        self.stderr.close()
        report = {"ok": not self.failures, "execution": "release GPU-default JSONL CLI only",
                  "requests": self.requests, "intentional_rejections": self.rejections,
                  "unexpected_failures": self.failures, "completed_step_count": len(self.steps),
                  "completed_steps": self.steps, "final_revision": self.revision, "evidence": self.evidence,
                  "scope": "Functional acceptance, no performance claims. 12-sided polygonal profile; analytic volume only for straight zero-twist baseline. Bent transported sections do not assert constant wall thickness or analytic curved volume."}
        (OUT / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report, indent=2))


if __name__ == "__main__":
    session = Session()
    try:
        session.run()
    except Exception as error:
        session.failures.append({"driver_error": str(error)})
    finally:
        session.finish()
    sys.exit(bool(session.failures))
