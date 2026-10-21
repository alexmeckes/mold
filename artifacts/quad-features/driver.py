"""Public JSONL-only GPU feature evidence; run once after root freeze/build.

Never overwrites an attempt. Visual pixel comparison is left to root review;
the driver verifies that identical geometry carries different rendered normals.
"""
import json
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "artifacts/quad-features"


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


def rounded():
    s = Session("rounded")
    try:
        s.primitive("box", size=[4, 4, 3])
        m = s.mesh()
        s.op("transform", vertices=list(map(int, m["vertex_details"])),
             matrix=[[1, .5, 0], [0, 1, 0], [0, 0, 1]], offset=[0, 0, 0])
        m = s.mesh()
        edges = [int(i) for i, e in m["edge_details"].items()
                 if all(m["vertex_details"][str(v)][:2] == [-3, -2] for v in e["vertices"])]
        assert len(edges) == 1
        s.op("bevel_profile", edges=edges, width=.4, segments=8)
        flat_mesh = s.mesh()
        assert flat_mesh["boundary_edges"] == 0 and flat_mesh["euler_characteristic"] == 2
        assert 47 < flat_mesh["signed_volume"] < 48
        flat = s.save("flat")
        caps = [f["id"] for f in flat_mesh["face_details"]
                if all(abs(abs(flat_mesh["vertex_details"][str(v)][2]) - 1.5) < 1e-6
                       for v in f["vertices"])
                and max(flat_mesh["vertex_details"][str(v)][2] for v in f["vertices"]) - min(flat_mesh["vertex_details"][str(v)][2] for v in f["vertices"]) < 1e-6]
        assert len(caps) == 2
        sides = [f["id"] for f in flat_mesh["face_details"] if f["id"] not in caps]
        s.op("set_face_shading", faces=sides, shading="smooth")
        smooth_mesh = s.mesh()
        assert flat_mesh["vertex_details"] == smooth_mesh["vertex_details"]
        assert all(f["shading"] == ("flat" if f["id"] in caps else "smooth")
                   for f in smooth_mesh["face_details"])
        smooth = s.save("smooth")
        assert flat["positions"] == smooth["positions"] and flat["triangles"] == smooth["triangles"]
        changed = sum(a != b for a, b in zip(flat["corner_normals"], smooth["corner_normals"]))
        assert changed >= 8
        return {**s.backend, "flat_html": "rounded/flat.html", "smooth_html": "rounded/smooth.html",
                "changed_triangle_normals": changed, "flat_caps": caps,
                "geometry_identical": True, "visual_review": "pending root pixel inspection"}
    finally:
        s.close()


def warped():
    s = Session("warped")
    try:
        s.primitive("plane", size=[3, 3])
        m = s.mesh()
        face = m["face_details"][0]
        s.op("set_quad_diagonal", faces=[face["id"]], diagonal="one_three")
        s.op("transform", vertices=[face["vertices"][2]],
             matrix=[[1, 0, 0], [0, 1, 0], [0, 0, 1]], offset=[0, 0, .75])
        m = s.mesh()
        assert m["faces"] == 1 and m["triangles"] == 2
        assert m["face_details"][0]["quad_diagonal"] == "one_three"
        snapshot = s.save("warped")
        obj = (s.out / "warped.obj").read_text().splitlines()
        vertices = [tuple(map(float, line.split()[1:])) for line in obj if line.startswith("v ")]
        triangles = [tuple(vertices[int(v.split('/')[0]) - 1] for v in line.split()[1:])
                     for line in obj if line.startswith("f ")]
        corners = [tuple(m["vertex_details"][str(v)]) for v in face["vertices"]]
        assert triangles == [tuple(corners[k] for k in t) for t in [(0, 1, 3), (1, 2, 3)]]
        assert len(snapshot["triangles"]) == 2
        return {**s.backend, "html": "warped/warped.html", "diagonal": "one_three",
                "obj_physical_triangles_match_declared_diagonal": True, "wireframe_enabled": True}
    finally:
        s.close()


def dissolved():
    s = Session("dissolved")
    try:
        s.primitive("plane", size=[3, 3])
        face = s.mesh()["face_details"][0]
        s.op("face_split", face=face["id"], a=face["vertices"][0], b=face["vertices"][2])
        m = s.mesh()
        assert m["faces"] == 2 and all(len(f["vertices"]) == 3 for f in m["face_details"])
        s.save("triangles")
        shared = set(m["face_details"][0]["vertices"]) & set(m["face_details"][1]["vertices"])
        edge = [int(i) for i, e in m["edge_details"].items() if set(e["vertices"]) == shared]
        assert len(edge) == 1
        s.op("dissolve_edges", edges=edge)
        m = s.mesh()
        assert m["faces"] == 1 and len(m["face_details"][0]["vertices"]) == 4
        s.save("quad")
        faces = [line.split()[1:] for line in (s.out / "quad.obj").read_text().splitlines()
                 if line.startswith("f ")]
        assert len(faces) == 1 and len(faces[0]) == 4
        return {**s.backend, "before_html": "dissolved/triangles.html", "after_html": "dissolved/quad.html",
                "logical_faces": 1, "quad_corners": 4, "obj_quad_preserved": True}
    finally:
        s.close()


if __name__ == "__main__":
    if any(p.name != "driver.py" for p in OUT.iterdir()):
        raise SystemExit("Existing attempt retained; choose/archive evidence before rerun.")
    report = {"ok": False}
    try:
        for name, run in [("rounded", rounded), ("warped", warped), ("dissolved", dissolved)]:
            report[name] = run()
        report["ok"] = True
    except Exception as error:
        report["error"] = repr(error)
        raise
    finally:
        with (OUT / "report.json").open("x") as f:
            json.dump(report, f, indent=2)
            f.write("\n")
