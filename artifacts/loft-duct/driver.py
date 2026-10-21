"""One recorded JSONL-only GPU acceptance attempt. Run after production freeze.

Uses the release CLI; refuses to overwrite any existing attempt logs.
Bent volume is observed; the analytic baseline is a piecewise tapered hollow prism.
"""
import json
import math
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "artifacts/loft-duct"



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
        for name in ("report.json", "responses.jsonl", "stderr.log"):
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
        return self.send({"command": "apply", "request_id": f"loft-{self.serial}-{label}",
                          "expected_revision": self.revision, "commands": [command]}, reject)

    def verify(self, label, straight=False):
        state = self.send({"command": "inspect"})
        mesh = state["mesh"]
        assert mesh["boundary_edges"] == 0 and mesh["components"] == 1
        assert mesh["euler_characteristic"] == 0 and mesh["signed_volume"] > 0
        counts = {m: sum(f["material"] == m for f in mesh["face_details"]) for m in (1, 2)}
        assert counts == {1: 8, 2: 8}, counts
        assert not self.send({"command": "intersections"})["intersections"]
        assert self.send({"command": "ray_cast", "origin": [0, 0, .1], "direction": [0, 0, -1]})["hit"] is None
        nearest = self.send({"command": "nearest", "point": [0, 0, 1]})
        face = next(f for f in mesh["face_details"] if f["id"] == nearest["hit"]["face"])
        assert face["material"] == 2 and nearest["hit"]["distance"] > .4
        if straight:
            assert abs(mesh["signed_volume"] - 14.2725) < 2e-4
        for role, count in (("duct.start_cap", 1), ("duct.end_cap", 1), ("duct.hole_walls.bore", 8)):
            assert len(self.send({"command": "resolve", "name": role})["references"]) == count
        self.evidence[label] = {"volume": mesh["signed_volume"], "closed": True,
                                "euler_characteristic": 0, "materials": counts,
                                "entry_bore_ray_misses": True, "intersection_count": 0}
        if straight:
            self.evidence[label]["independent_piecewise_frustum_volume"] = 14.2725
        self.steps.append(label)
        return state

    def run(self):
        program = json.loads((OUT / "duct-program.json").read_text())
        self.send({"command": "capabilities"})
        self.apply("define", {"command": "define_program", "program": program})
        self.verify("straight_tapered_hollow_baseline", True)
        old = self.send({"command": "resolve", "name": "duct.hole_walls.bore"})["references"][0]
        a, b, t = map(math.radians, (20, 35, 15))
        values = {"bend": 2, "outlet_scale": .65,
                  "mid_u_x": math.cos(a), "mid_u_y": 0, "mid_u_z": -math.sin(a),
                  "end_u_x": math.cos(b)*math.cos(t), "end_u_y": math.sin(t), "end_u_z": -math.sin(b)*math.cos(t),
                  "end_v_x": -math.cos(b)*math.sin(t), "end_v_y": math.cos(t), "end_v_z": math.sin(b)*math.sin(t)}
        self.apply("bend-taper-rotate", {"command": "set_parameters", "values": values})
        self.verify("bent_smaller_rotated_outlet")
        self.send({"command": "check_ref", "reference": old}, reject=True)
        self.send({"command": "undo", "expected_revision": self.revision})
        self.verify("undo_restores_analytic_baseline", True)
        self.send({"command": "redo", "expected_revision": self.revision})
        self.verify("redo_restores_bent_duct")
        for label, invalid in (("bad-frame", {"end_u_x": 2}),
                               ("bad-hole", {"entry_bore": 2.2}),
                               ("coincident-sections", {"bend": 0, "end_z": 3})):
            before = self.send({"command": "inspect"})
            rejected = self.apply(label, {"command": "set_parameters", "values": invalid}, reject=True)
            assert rejected["diagnostic"]["code"] == "program_failed", rejected
            assert self.send({"command": "inspect"}) == before
            self.evidence[label] = {"rejected": True, "checkpoint_unchanged": True,
                                    "diagnostic": rejected["diagnostic"]}
            self.steps.append(label + "_atomic_rejection")
        self.send({"command": "save", "path": str(OUT / "document.json")})
        saved = self.send({"command": "inspect"})
        self.send({"command": "load", "path": str(OUT / "document.json"), "expected_revision": self.revision})
        assert self.send({"command": "inspect"}) == saved
        self.steps.append("native_save_reopen_exact")
        self.apply("reopened-regeneration", {"command": "set_parameters", "values": {"outlet_scale": .7}})
        native = self.verify("native_reopened_regeneration")
        self.send({"command": "save", "path": str(OUT / "document.json")})
        self.send({"command": "export_obj", "path": str(OUT / "document.obj")})
        self.send({"command": "view", "path": str(OUT / "document.html")})
        self.send({"command": "import_obj", "path": str(OUT / "document.obj"), "expected_revision": self.revision})
        imported = self.send({"command": "inspect"})
        assert imported["mesh"]["boundary_edges"] == 0 and imported["mesh"]["euler_characteristic"] == 0
        assert signature(native) == signature(imported)
        assert abs(native["mesh"]["signed_volume"] - imported["mesh"]["signed_volume"]) < 1e-5
        assert not self.send({"command": "intersections"})["intersections"]
        self.evidence["obj_roundtrip"] = {"material_uv_position_signature_preserved": True,
                                           "genus": 1, "volume_preserved": True}
        self.steps.append("obj_geometry_uv_material_roundtrip")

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
                  "scope": "Functional acceptance, no performance claim. Matched rectangular boundaries with one named rectangular bore. Independent analytic volume for straight piecewise tapered baseline; bent/twisted volume observed only."}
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
