"""One recorded exact-host-clipping/GPU-construction Boolean acceptance attempt.
Run after release freeze; refuses all existing attempt evidence.
"""
import json
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "artifacts/solid-booleans"


class Session:
    def __init__(self, name):
        self.out = OUT / name
        self.out.mkdir()
        self.logs = [(self.out / n).open("x") for n in
                     ("commands.jsonl", "responses.jsonl", "stderr.log")]
        self.p = subprocess.Popen([str(ROOT / "target/release/mesh-cli"), "run"],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=self.logs[2], text=True, bufsize=1)
        self.revision = self.serial = 0
        caps = self.send({"command": "capabilities"})
        assert caps["backend"] != "explicit-reference" and caps["adapter"]
        self.backend = {k: caps[k] for k in ("backend", "adapter")}

    def send(self, command):
        text = json.dumps(command, separators=(",", ":")) + "\n"
        self.logs[0].write(text)
        self.logs[0].flush()
        self.p.stdin.write(text)
        self.p.stdin.flush()
        line = self.p.stdout.readline()
        self.logs[1].write(line)
        self.logs[1].flush()
        assert line, "CLI exited; stderr preserved"
        response = json.loads(line)
        assert response["ok"], response
        result = response["result"]
        self.revision = result.get("current_revision", result.get("revision", self.revision))
        return result

    def op(self, kind, **parameters):
        self.serial += 1
        return self.send({"command": "apply", "request_id": f"feature-{self.serial}",
                          "expected_revision": self.revision,
                          "commands": [{"command": "operation", "operation":
                                        {"kind": kind, "parameters": parameters}}]})

    def primitive(self, kind, **parameters):
        self.serial += 1
        self.send({"command": "apply", "request_id": f"primitive-{self.serial}",
                   "expected_revision": self.revision,
                   "commands": [{"command": "operation", "operation":
                                 {"kind": "primitive", "parameters": {"kind": kind, **parameters}}}]})

    def mesh(self):
        return self.send({"command": "inspect"})["mesh"]

    def save(self, name):
        for command, suffix in [("save", ".json"), ("export_obj", ".obj"), ("view", ".html")]:
            self.send({"command": command, "path": str(self.out / (name + suffix))})
        html = (self.out / (name + ".html")).read_text()
        data = re.search(r'<script type="application/json" id="mesh-data">(.*?)</script>', html, re.S)
        assert data and 'id="wire" checked' in html
        return json.loads(data.group(1))

    def close(self):
        self.p.stdin.close()
        assert self.p.wait(timeout=30) == 0
        for log in self.logs:
            log.close()


def program(mode, size, offset, cylinder=False):
    body = {"kind": "cylinder", "radius": 1, "height": 2, "segments": 8} if cylinder else {"kind": "box", "size": [2, 2, 2]}
    operand = body if cylinder else {"kind": "box", "size": size}
    return {"version": 1, "parameters": {}, "steps": [
        {"name": "body", "action": body},
        {"name": "result", "action": {"kind": "boolean", "mode": mode, "operand": operand,
          "matrix": [[1, 0, 0], [0, 1, 0], [0, 0, 1]], "offset": offset, "material": 9}}]}


def run(name, mode, size, offset, expected, cylinder=False):
    s = Session(name)
    try:
        definition = program(mode, size, offset, cylinder)
        s.send({"command": "apply", "request_id": name, "expected_revision": 0,
                "commands": [{"command": "define_program", "program": definition}]})
        before = s.send({"command": "inspect"})
        mesh = before["mesh"]
        assert mesh["boundary_edges"] == 0
        assert abs(mesh["signed_volume"] - expected) < 1e-5
        assert not s.send({"command": "intersections"})["intersections"]
        cut_count = 0
        if mode == "difference":
            cut_count = len(s.send({"command": "resolve", "name": "result.cut_surfaces"})["references"])
            assert cut_count > 0 and any(f["material"] == 9 for f in mesh["face_details"])
        ray = None
        if name == "pocket":
            ray = s.send({"command": "ray_cast", "origin": [0, 0, 3], "direction": [0, 0, -1]})
            assert abs(ray["hit"]["point"][2]) < 1e-6
        if name == "cavity":
            ray = s.send({"command": "ray_cast", "origin": [0, 0, 0], "direction": [1, 0, 0]})
            assert abs(ray["hit"]["point"][0] - .5) < 1e-6
        snapshot = s.save("document")
        assert snapshot["triangles"] and snapshot["corner_normals"]
        s.send({"command": "load", "path": str(s.out / "document.json"), "expected_revision": s.revision})
        assert s.send({"command": "inspect"}) == before
        obj = (s.out / "document.obj").read_text()
        assert any(line.startswith("vn ") for line in obj.splitlines())
        return {**s.backend, "expected_volume": expected, "observed_volume": mesh["signed_volume"],
                "topology": {k: mesh[k] for k in ("vertices", "faces", "triangles", "boundary_edges", "components", "euler_characteristic")},
                "cut_surfaces": cut_count, "probe": ray, "native_reopen_equal": True,
                "html": name + "/document.html",
                "execution": "exact rational clipping and topology on CPU; GPU literal output construction"}
    finally:
        s.close()


if __name__ == "__main__":
    if any(p.name != "driver.py" for p in OUT.iterdir()):
        raise SystemExit("Existing attempt retained; archive evidence before another attempt.")
    report = {"ok": False, "scope": "bounded closed outward convex input solids; outputs may be nonconvex or cavities"}
    try:
        cases = [("pocket", "difference", [1, 1, 2], [0, 0, 1], 7),
                 ("cavity", "difference", [1, 1, 1], [0, 0, 0], 7),
                 ("union", "union", [2, 2, 2], [1, 0, 0], 12),
                 ("intersection", "intersection", [2, 2, 2], [1, 0, 0], 4)]
        for case in cases:
            report[case[0]] = run(*case)
        report["nonbox"] = run("nonbox", "intersection", None, [0, 0, 1], 2 ** 1.5, True)
        report["ok"] = True
    except Exception as error:
        report["error"] = repr(error)
        raise
    finally:
        with (OUT / "report.json").open("x") as f:
            json.dump(report, f, indent=2)
            f.write("\n")
