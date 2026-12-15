"""Check an editable hollow socket whose mating planes follow one angle parameter."""
import math
import tempfile
from pathlib import Path

from review_coolant_elbow import BINARY, ROOT, Client, ProgramDocument, elbow_program
from review_inspect_face_elbow import read_caps, require_socket
from review_attribute_quality import assert_polymesh_f32_exact, digest, write_json


def source(analytic):
    program = elbow_program().program()
    program["parameters"]["angle"]["min"] = -135
    tube = next(step["action"] for step in program["steps"] if step["name"] == "tube")
    if analytic:
        tube["endpoint_frames"] = "analytic_arc"
    else:
        for key, value in (("direction", 1), ("tx", -1), ("ty", 0)):
            program["parameters"][key] = {"value": value, "min": -1, "max": 1}
        tube["start_tangent"] = [0, {"parameter": "direction"}, 0]
        tube["end_tangent"] = [{"parameter": "tx"}, {"parameter": "ty"}, 0]
    return program


def edit_values(angle, analytic):
    values = {"angle": angle}
    if not analytic:
        sign = math.copysign(1, angle)
        theta = math.radians(angle)
        values.update(direction=sign, tx=-sign*math.sin(theta), ty=sign*math.cos(theta))
    return values


def review(reference, analytic, folder):
    results, meshes = {}, []
    with Client(BINARY, reference=reference) as client:
        doc = ProgramDocument(client)
        initial = doc.build(source(analytic))
        base = client.save_current(folder / "initial.json")
        identity = base["document_id"]
        for angle in (135, 107.25, -112.5):
            commands = [{"command":"set_parameters", "values": edit_values(angle, analytic)}]
            with client.prepare(commands, detail="compact") as preview:
                faces, reports = read_caps(client, identity, client.revision, angle, preview)
                for report in reports.values():
                    require_socket(report)
                preview.commit(detail="compact")
            published, _ = read_caps(client, identity, client.revision, angle)
            assert published == faces
            results[str(angle)] = reports
            meshes.append(client.call({"command": "get_mesh"})["mesh"])
        native = folder / "edited.json"
        client.save_current(native)
        doc.load(native, detail="compact")
        assert_polymesh_f32_exact(meshes[-1], client.call({"command": "get_mesh"})["mesh"])
        doc.set_parameters(**edit_values(135, analytic))
        _, after_reedit = read_caps(client, identity, client.revision, 135)
        assert after_reedit == results["135"]
    return meshes, {"executor": initial["receipt"]["backend"], "angles": results,
                    "reopened_exact": True, "reedit_matches": True}


def main():
    out = Path(tempfile.mkdtemp(prefix="analytic-arc-sockets-", dir=ROOT/"artifacts/local"))
    print(out, flush=True)
    report = {}
    with tempfile.TemporaryDirectory(dir=out) as directory:
        canonical = None
        for mode, reference, analytic in (("explicit_reference", True, False),
                                         ("analytic_reference", True, True),
                                         ("analytic_wgpu", False, True)):
            meshes, report[mode] = review(reference, analytic, Path(directory))
            if canonical is None:
                canonical = meshes
            else:
                assert len(canonical) == len(meshes)
                for expected, actual in zip(canonical, meshes):
                    assert_polymesh_f32_exact(expected, actual)
    write_json(out/"summary.json", {"driver": "scripts/review_arc_socket_edits.py",
               "cli_sha256": digest(BINARY), "matched_explicit_and_cross_executor_meshes": True,
               "analytic_parameter_count": 1, "cases": report})


if __name__ == "__main__":
    main()
