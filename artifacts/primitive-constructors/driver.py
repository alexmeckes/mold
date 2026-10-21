"""Export and independently check each constructor through the GPU JSONL CLI."""
import json
import math
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "artifacts/primitive-constructors"
N = 16
FACTOR = N * math.sin(2 * math.pi / N)


def sphere_volume(radius, rings):
    levels = [(radius * math.cos(math.pi * k / rings),
               radius * math.sin(math.pi * k / rings)) for k in range(rings + 1)]
    return FACTOR / 6 * sum((z0 - z1) * (r0*r0 + r0*r1 + r1*r1)
                            for (z0, r0), (z1, r1) in zip(levels, levels[1:]))


shapes = [
    ({"kind": "sphere", "radius": 1, "segments": N, "rings": 8}, sphere_volume(1, 8), 2),
    ({"kind": "cone", "radius": 1, "height": 2.5, "segments": N}, FACTOR * 2.5 / 6, 2),
    ({"kind": "frustum", "bottom_radius": 1.2, "top_radius": .5, "height": 2, "segments": N},
     FACTOR * 2 / 6 * (1.2**2 + 1.2*.5 + .5**2), 2),
    ({"kind": "torus", "major_radius": 2, "minor_radius": .6, "segments": N, "minor_segments": 12},
     FACTOR * 2 * 6 * .6**2 * math.sin(2 * math.pi / 12), 0),
    ({"kind": "capsule", "radius": .65, "cylinder_height": 1.8, "segments": N, "hemisphere_rings": 4},
     sphere_volume(.65, 8) + FACTOR / 2 * .65**2 * 1.8, 2),
]

if (OUT / "report.json").exists() or (OUT / "commands.jsonl").exists():
    raise SystemExit("Existing constructor evidence retained; archive it before rerunning.")
report = {"ok": False, "execution": "release GPU-default JSONL CLI", "shapes": {}, "failures": []}
with (OUT / "commands.jsonl").open("w") as commands, (OUT / "responses.jsonl").open("w") as responses:
    try:
        for shape, expected_volume, chi in shapes:
            name = shape["kind"]
            with (OUT / (name + "-stderr.log")).open("w") as stderr:
                process = subprocess.Popen([str(ROOT / "target/release/mesh-cli"), "run"],
                                           stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                           stderr=stderr, text=True, bufsize=1)

                def send(request):
                    commands.write(json.dumps({"shape": name, "request": request}) + "\n")
                    commands.flush()
                    process.stdin.write(json.dumps(request) + "\n")
                    process.stdin.flush()
                    line = process.stdout.readline()
                    assert line, "CLI exited before response"
                    response = json.loads(line)
                    responses.write(json.dumps({"shape": name, "response": response}) + "\n")
                    responses.flush()
                    assert response["ok"], response
                    return response["result"]

                try:
                    caps = send({"command": "capabilities"})
                    assert caps["backend"] != "explicit-reference" and caps["adapter"]
                    send({"command": "apply", "request_id": name, "expected_revision": 0,
                          "commands": [{"command": "operation", "output_prefix": name,
                                        "operation": {"kind": "primitive", "parameters": shape}}]})
                    mesh = send({"command": "inspect"})["mesh"]
                    assert mesh["boundary_edges"] == 0 and mesh["components"] == 1
                    assert mesh["euler_characteristic"] == chi
                    error = abs(mesh["signed_volume"] - expected_volume)
                    assert error < expected_volume * 1e-5, (error, expected_volume)
                    assert not send({"command": "intersections"})["intersections"]
                    for command, suffix in [("save", ".json"), ("export_obj", ".obj"), ("view", ".html")]:
                        send({"command": command, "path": str(OUT / (name + suffix))})
                    report["shapes"][name] = {
                        "parameters": shape, "adapter": caps["adapter"],
                        "analytic_faceted_volume": expected_volume,
                        "observed_volume": mesh["signed_volume"], "absolute_volume_error": error,
                        "topology": {k: mesh[k] for k in ["vertices", "edges", "faces", "triangles",
                                                         "boundary_edges", "components", "euler_characteristic"]},
                    }
                finally:
                    process.stdin.close()
                    process.wait(timeout=60)
        report["ok"] = True
    except Exception as error:
        report["failures"].append(str(error))
    finally:
        (OUT / "report.json").write_text(json.dumps(report, indent=2) + "\n")
        print(json.dumps(report, indent=2))
if not report["ok"]:
    raise SystemExit(1)
