"""Record one actual-GPU JSONL acceptance attempt; never overwrite existing evidence."""
import json
import math
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
OUT = Path(__file__).resolve().parent


class Session:
    def __init__(self):
        if any((OUT / f).exists() for f in ("report.json", "commands.jsonl", "responses.jsonl")):
            raise SystemExit("Existing evidence retained; archive the prior attempt before rerunning.")
        self.commands = (OUT / "commands.jsonl").open("x")
        self.responses = (OUT / "responses.jsonl").open("x")
        self.stderr = (OUT / "stderr.log").open("x")
        self.p = subprocess.Popen([str(ROOT / "target/release/mesh-cli"), "run"],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=self.stderr, text=True, bufsize=1)
        self.revision = self.requests = self.rejections = 0
        self.evidence = {}
        self.failures = []

    def send(self, command, reject=False):
        self.requests += 1
        line = json.dumps(command, separators=(",", ":")) + "\n"
        self.commands.write(line)
        self.commands.flush()
        self.p.stdin.write(line)
        self.p.stdin.flush()
        response = self.p.stdout.readline()
        self.responses.write(response)
        self.responses.flush()
        assert response, "CLI exited; stderr retained"
        data = json.loads(response)
        if reject:
            assert not data["ok"], "invalid request unexpectedly accepted"
            self.rejections += 1
            return data
        assert data["ok"], data
        result = data["result"]
        self.revision = result.get("current_revision", result.get("revision", self.revision))
        return result

    def apply(self, name, command, reject=False):
        return self.send({"command": "apply", "request_id": name,
                          "expected_revision": self.revision, "commands": [command]}, reject)

    def inspect(self):
        return self.send({"command": "inspect"})

    def verify(self, name, width, spacing, depth):
        state = self.inspect()
        m = state["mesh"]
        expected = width * 12 - 8 * depth - 4 * (4 * .375**2 * math.sin(math.pi / 4)) * 2 + 3
        assert abs(m["signed_volume"] - expected) < 1e-4
        assert (m["components"], m["boundary_edges"], m["euler_characteristic"]) == (1, 0, -6)
        assert not self.send({"command": "intersections"})["intersections"]
        for x in (-spacing / 2, spacing / 2):
            for y in (-2, 2):
                assert self.send({"command": "ray_cast", "origin": [x, y, 4], "direction": [0, 0, -1]})["hit"] is None
        floor = self.send({"command": "ray_cast", "origin": [0, 0, 4], "direction": [0, 0, -1]})["hit"]
        assert abs(floor["point"][2] - (1 - depth)) < 1e-5
        boss = self.send({"command": "ray_cast", "origin": [width / 2 - 1, 0, 4], "direction": [0, 0, -1]})["hit"]
        assert abs(boss["point"][2] - 2.5) < 1e-5
        groups = {}
        for role in ("pocket.operand.floor", "pocket.operand.wall_x", "pocket.edges.intersection",
                     "hole_1.cut_surfaces", "hole_2.cut_surfaces", "hole_3.cut_surfaces", "hole_4.cut_surfaces"):
            refs = self.send({"command": "resolve", "name": role})["references"]
            assert refs
            groups[role] = len(refs)
        self.evidence[name] = {"analytic_volume": expected, "observed_volume": m["signed_volume"],
                               "topology": {k: m[k] for k in ("vertices", "faces", "edges", "triangles", "components", "boundary_edges", "euler_characteristic")},
                               "named_groups": groups, "through_bores": 4,
                               "pocket_floor_z": floor["point"][2], "boss_top_z": boss["point"][2]}
        return state

    def run(self):
        caps = self.send({"command": "capabilities"})
        assert caps["backend"] != "explicit-reference" and caps["adapter"]
        self.evidence["backend"] = caps["backend"]
        self.evidence["adapter"] = caps["adapter"]
        self.apply("define", {"command": "define_program", "program": json.loads((OUT / "bracket-program.json").read_text())})
        original = self.verify("initial_bracket", 10, 6, 1)
        old = self.send({"command": "resolve", "name": "pocket.operand.floor"})["references"][0]
        self.apply("resize", {"command": "set_parameters", "values": {"width": 12, "spacing": 7.5, "depth": .75}})
        changed = self.verify("resized_bracket", 12, 7.5, .75)
        self.send({"command": "check_ref", "reference": old}, reject=True)
        for name, values in [("zero_drill", {"radius": 0}), ("tangent_drill", {"radius": 1}), ("zero_pocket", {"depth": 0})]:
            error = self.apply(name, {"command": "set_parameters", "values": values}, reject=True)
            assert self.inspect() == changed
            if name in ("zero_drill", "zero_pocket"):
                body, local = ("drill", "shaft") if name == "zero_drill" else ("pocket_tool", "blank")
                assert error["diagnostic"]["step"] == body
                assert error["diagnostic"]["cause"]["step"] == local
            self.evidence[name] = error["diagnostic"]
        self.send({"command": "undo", "expected_revision": self.revision})
        assert self.inspect()["mesh"] == original["mesh"]
        self.send({"command": "redo", "expected_revision": self.revision})
        assert self.inspect()["mesh"] == changed["mesh"]
        self.send({"command": "save", "path": str(OUT / "document.json")})
        before = self.inspect()
        self.send({"command": "load", "path": str(OUT / "document.json"), "expected_revision": self.revision})
        assert self.inspect() == before
        self.apply("reopened_edit", {"command": "set_parameters", "values": {"depth": 1}})
        final = self.verify("reopened_regeneration", 12, 7.5, 1)
        for command, suffix in [("save", "json"), ("export_obj", "obj"), ("view", "html")]:
            self.send({"command": command, "path": str(OUT / ("document." + suffix))})
        content = json.loads((OUT / "document.json").read_text())["payload"]["content"]
        mesh = content["mesh"]
        for ref in content["outputs"]["pocket.operand.floor"]["entities"]:
            face = mesh["faces"][str(ref["id"])]
            assert face["material"] == 2
            assert all(mesh["vertices"][str(v)][2] == 0 for v in face["vertices"])
        for i, (x, y) in enumerate([(-3.75, -2), (3.75, -2), (-3.75, 2), (3.75, 2)], 1):
            for ref in content["outputs"][f"hole_{i}.cut_surfaces"]["entities"]:
                face = mesh["faces"][str(ref["id"])]
                assert face["material"] == 3
                for vertex in face["vertices"]:
                    p = mesh["vertices"][str(vertex)]
                    assert abs(p[0] - x) <= .375001 and abs(p[1] - y) <= .375001
        self.evidence["semantic_groups"] = {"floor_material_and_plane": True,
                                            "earlier_hole_material_and_location": True}
        self.send({"command": "import_obj", "path": str(OUT / "document.obj"), "expected_revision": self.revision})
        imported = self.inspect()["mesh"]
        assert imported["boundary_edges"] == 0 and imported["euler_characteristic"] == -6
        assert abs(imported["signed_volume"] - final["mesh"]["signed_volume"]) < 1e-5
        self.evidence["obj_roundtrip"] = {"closed": True, "euler": -6, "volume_preserved": True}

    def finish(self):
        self.p.stdin.close()
        self.p.wait(timeout=60)
        for f in (self.commands, self.responses, self.stderr):
            f.close()
        report = {"ok": not self.failures, "requests": self.requests, "intentional_rejections": self.rejections,
                  "unexpected_failures": self.failures, "evidence": self.evidence,
                  "scope": "Functional acceptance only; no performance claim. Concave source and convex named operands. Exact clipping with checked topology-preserving f32 quotient; CPU placement/planning, actual GPU body and output construction."}
        (OUT / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps({k: report[k] for k in ("ok", "requests", "intentional_rejections", "unexpected_failures")}, indent=2))


if __name__ == "__main__":
    session = Session()
    try:
        session.run()
    except Exception as error:
        session.failures.append(str(error))
    finally:
        session.finish()
    sys.exit(bool(session.failures))
