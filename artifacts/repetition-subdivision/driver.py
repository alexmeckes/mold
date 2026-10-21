"""One recorded JSONL-only GPU acceptance attempt. Run after production freeze.

Uses the release CLI; refuses to overwrite any existing attempt logs.
Explicit component repetition and support-loop subdivision.
"""
import json
import math
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "artifacts/repetition-subdivision"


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
        return self.send({"command": "apply", "request_id": f"repeat-subdivide-{self.serial}-{label}",
                          "expected_revision": self.revision, "commands": [command]}, reject)

    def fixture(self, name):
        return json.loads((OUT / (name + "-program.json")).read_text())

    def verify(self, label, components, faces, expected_volume=None):
        state = self.send({"command": "inspect"})
        mesh = state["mesh"]
        assert mesh["components"] == components and mesh["faces"] == faces
        assert mesh["boundary_edges"] == 0 and mesh["euler_characteristic"] == 2 * components
        assert mesh["signed_volume"] > 0
        if expected_volume is not None:
            assert abs(mesh["signed_volume"] - expected_volume) < 1e-4
        assert not self.send({"command": "intersections"})["intersections"]
        self.evidence[label] = {"topology": {k: mesh[k] for k in ("vertices", "edges", "faces", "triangles", "components", "boundary_edges", "euler_characteristic")},
                                "observed_volume": mesh["signed_volume"], "analytic_volume": expected_volume,
                                "quad_faces": sum(len(f["vertices"]) == 4 for f in mesh["face_details"]),
                                "bounds": mesh["bounds"]}
        self.steps.append(label)
        return state

    def export(self, label):
        for command, suffix in (("save", "json"), ("export_obj", "obj"), ("view", "html")):
            self.send({"command": command, "path": str(OUT / (label + "." + suffix))})

    def run(self):
        caps = self.send({"command": "capabilities"})
        assert caps["backend"] != "explicit-reference" and caps.get("adapter")
        self.evidence.update(backend=caps["backend"], adapter=caps["adapter"])
        self.apply("define", {"command": "define_program", "program": self.fixture("repetition")})
        self.verify("mirror_and_linear_array", 6, 36, 48)
        old = self.send({"command": "resolve", "name": "repeat.faces"})["references"][0]
        self.apply("regenerate", {"command": "set_parameters", "values": {"distance": 5, "spacing": 5}})
        before = self.verify("repetition_regenerated", 6, 36, 48)
        self.evidence["stale_reference"] = self.send({"command": "check_ref", "reference": old}, True)
        bad = self.apply("contact", {"command": "set_parameters", "values": {"spacing": 2}}, True)
        assert bad["diagnostic"]["code"] == "program_failed"
        assert self.send({"command": "inspect"}) == before
        self.evidence["array_contact_rejection"] = bad
        self.export("repetition")
        self.apply("radial", {"command": "replace_program", "program": self.fixture("radial")})
        self.verify("radial_array", 4, 24, 32)
        self.export("radial")
        self.apply("subdivide", {"command": "replace_program", "program": self.fixture("subdivision")})
        state = self.verify("support_loop_subdivision", 1, 40)
        vertices = state["mesh"]["vertex_details"]
        ring = self.send({"command": "resolve", "name": "support.vertices.created"})["references"]
        assert len(ring) == 4
        for ref in ring:
            point = vertices[str(ref["entity"]["id"])]
            assert abs(abs(point[0]) - .75) < 1e-6 and abs(abs(point[1]) - .75) < 1e-6 and point[2] == 0
        self.evidence["independent_support_ring_mask"] = {"vertices": 4, "absolute_xy": .75, "z": 0}
        self.apply("move_support", {"command": "set_parameters", "values": {"cut": .4}})
        before = self.verify("support_parameter_regeneration", 1, 40)
        bad = self.apply("invalid_cut", {"command": "set_parameters", "values": {"cut": 1.1}}, True)
        assert bad["diagnostic"]["code"] == "program_failed"
        assert self.send({"command": "inspect"}) == before
        self.evidence["invalid_cut_rejection"] = bad
        history = self.send({"command": "history"})
        self.send({"command": "save", "path": str(OUT / "subdivision.json")})
        self.send({"command": "load", "path": str(OUT / "subdivision.json"), "expected_revision": self.revision})
        assert self.send({"command": "inspect"}) == before and self.send({"command": "history"}) == history
        self.apply("recover", {"command": "set_parameters", "values": {"cut": .45}})
        native = self.verify("reopened_program_recovery", 1, 40)
        self.export("subdivision")
        obj_text = (OUT / "subdivision.obj").read_text()
        assert sum(line.startswith("vn ") for line in obj_text.splitlines()) > 0
        self.send({"command": "import_obj", "path": str(OUT / "subdivision.obj"), "expected_revision": self.revision})
        imported = self.send({"command": "inspect"})
        mesh = imported["mesh"]
        assert mesh["boundary_edges"] == 0 and mesh["components"] == 1 and mesh["euler_characteristic"] == 2
        assert abs(mesh["signed_volume"] - native["mesh"]["signed_volume"]) < 1e-5
        assert signature(native) == signature(imported)
        self.evidence["obj_roundtrip"] = {"position_material_uv_preserved": True, "native_logical_quads": 40,
                                          "obj_declared_diagonals_explicitly_tessellated": True,
                                          "import_shading_retention_claimed": False}
        self.send({"command": "save", "path": str(OUT / "obj-reimport.json")})
        self.steps.append("native_obj_and_viewer_exports")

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
                  "scope": "Functional acceptance only, no performance claims. Arrays are disjoint explicit copies with no welding; counts include original. Subdivision is one Catmull-Clark pass with binary crease masks, complete components and face-local UVs. Surface intersection rejection is not a general solid containment oracle."}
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
