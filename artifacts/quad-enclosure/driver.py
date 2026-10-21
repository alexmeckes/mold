"""One recorded JSONL-only GPU acceptance attempt. Run after production freeze.

Uses the release CLI; refuses to overwrite any existing attempt logs.
Quad enclosure with support loop, slide, inset cavity and bottom chamfer.
"""
import json
import math
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "artifacts/quad-enclosure"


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
        return self.send({"command": "apply", "request_id": f"quad-{self.serial}-{label}",
                          "expected_revision": self.revision, "commands": [command]}, reject)

    def verify(self, label, inset, depth, bevel, require_roles=True):
        state = self.send({"command": "inspect"})
        mesh = state["mesh"]
        assert mesh["boundary_edges"] == 0 and mesh["components"] == 1
        assert mesh["euler_characteristic"] == 2
        expected = 72 - (6 - 2 * inset) * (4 - 2 * inset) * depth - bevel ** 2 * 10 + 4 * bevel ** 3 / 3
        assert abs(mesh["signed_volume"] - expected) < 2e-4
        faces = mesh["face_details"]
        assert sum(f["material"] == 2 for f in faces) == 1
        assert sum(f["material"] == 1 for f in faces) == 4
        quads = sum(len(f["vertices"]) == 4 for f in faces)
        assert quads >= 16
        if require_roles:
            assert sum(f["shading"] == "smooth" for f in faces) == 1
        if require_roles:
            cut = self.send({"command": "resolve", "name": "support.edges.cut_edges"})
            assert len(cut["references"]) == 4
            # Resolve/query output, never guessed numeric IDs, defines the support loop.
            query = self.send({"command": "query", "query": {"kind": "edge_loop", "edge": cut["references"][0]["entity"]["id"]}})
            assert len(query["selection"]["edges"]) == 4
        ray = self.send({"command": "ray_cast", "origin": [0, 0, 3], "direction": [0, 0, -1]})
        assert abs(ray["hit"]["point"][2] - (1.5 - depth)) < 1e-5
        assert not self.send({"command": "intersections"})["intersections"]
        self.evidence[label] = {"analytic_volume": expected, "observed_volume": mesh["signed_volume"],
                                "volume_error": mesh["signed_volume"] - expected,
                                "topology": {k: mesh[k] for k in ("vertices", "edges", "faces", "triangles", "boundary_edges", "components", "euler_characteristic")},
                                "quad_faces": quads, "floor_material_faces": 1, "bevel_material_faces": 4,
                                "floor_ray": ray, "inset": inset, "depth": depth, "bevel_width": bevel}
        self.steps.append(label)
        return state

    def run(self):
        caps = self.send({"command": "capabilities"})
        assert caps["backend"] != "explicit-reference" and caps.get("adapter")
        self.evidence.update(backend=caps["backend"], adapter=caps["adapter"])
        program = json.loads((OUT / "enclosure-program.json").read_text())
        self.apply("define", {"command": "define_program", "program": program})
        self.verify("quad_enclosure_support_loop", .3, .6, .1)
        old = self.send({"command": "resolve", "name": "cavity.top"})["references"][0]
        self.apply("regenerate", {"command": "set_parameters", "values": {"cut": .45, "slide": .15, "inset": .35, "depth": .7, "bevel": .12}})
        final = self.verify("loop_cavity_chamfer_regeneration", .35, .7, .12)
        self.evidence["stale_reference"] = self.send({"command": "check_ref", "reference": old}, True)
        for label, values in (("invalid_slide_factor", {"slide": 1.1}), ("invalid_bevel_width", {"bevel": 3})):
            before = self.send({"command": "inspect"})
            bad = self.apply(label, {"command": "set_parameters", "values": values}, True)
            assert bad["diagnostic"]["code"] == "program_failed"
            assert self.send({"command": "inspect"}) == before
            self.evidence[label] = bad
            self.steps.append(label + "_rejected_atomically")
        self.send({"command": "undo", "expected_revision": self.revision})
        self.verify("undo_restores_initial_enclosure", .3, .6, .1)
        self.send({"command": "redo", "expected_revision": self.revision})
        redone = self.verify("redo_restores_regenerated_enclosure", .35, .7, .12)
        assert redone["mesh"] == final["mesh"]
        history = self.send({"command": "history"})
        saved = self.send({"command": "inspect"})
        self.send({"command": "save", "path": str(OUT / "document.json")})
        self.send({"command": "load", "path": str(OUT / "document.json"), "expected_revision": self.revision})
        assert self.send({"command": "inspect"}) == saved
        assert self.send({"command": "history"}) == history
        self.steps.append("native_program_reopened")
        self.apply("after_reopen", {"command": "set_parameters", "values": {"slide": .2}})
        native = self.verify("edit_after_reopen", .35, .7, .12)
        self.send({"command": "save", "path": str(OUT / "document.json")})
        self.send({"command": "export_obj", "path": str(OUT / "document.obj")})
        self.send({"command": "view", "path": str(OUT / "document.html")})
        obj_text = (OUT / "document.obj").read_text()
        normal_count = sum(line.startswith("vn ") for line in obj_text.splitlines())
        assert normal_count > 0
        self.evidence["obj_export_normals"] = {"vn_records": normal_count, "import_shading_retention_claimed": False}
        self.send({"command": "import_obj", "path": str(OUT / "document.obj"), "expected_revision": self.revision})
        imported = self.verify("obj_roundtrip", .35, .7, .12, False)
        assert signature(native) == signature(imported)
        assert sum(len(f["vertices"]) == 4 for f in native["mesh"]["face_details"]) == sum(len(f["vertices"]) == 4 for f in imported["mesh"]["face_details"])
        self.evidence["obj_material_uv_position_signature_preserved"] = True
        self.send({"command": "save", "path": str(OUT / "obj-reimport.json")})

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
                  "scope": "Functional acceptance only, no performance claims. Analytic enclosure cavity and orthogonal bottom-ring chamfer volume; quad and support-loop evidence from public inspection/query."}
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
