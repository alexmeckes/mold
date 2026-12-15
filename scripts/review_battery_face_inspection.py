"""Compare a bounded prepared-face witness with a full battery-housing preview."""
import json
from pathlib import Path
import tempfile

from review_preserve_face_boundary import (
    BINARY, ROOT, SOURCE, INITIAL_RADIUS, FINAL_RADIUS, Client, ProgramDocument,
    PreviewInspection, boundary_goal, check_housing, digest, finish_program,
    floor_finish, write_json,
)


def encoded_size(result):
    return len(json.dumps(result, separators=(",", ":"), ensure_ascii=False).encode())


def finish(report):
    face = report["face"]
    ring, = face["rings"]
    assert ring["hole_name"] is None and len(ring["corners"]) == face["corner_count"] == 16
    assert face["uv1_present"] and face["rgba_present"]
    return {"positions": [c["position"] for c in ring["corners"]],
            "material": face["material"], "shading": face["shading"],
            **{field: [c[field] for c in ring["corners"]] for field in ("uv0", "uv1", "rgba")}}


def review(reference):
    source = json.loads(SOURCE.read_text())
    source["parameters"]["corner_radius"]["value"] = INITIAL_RADIUS
    finish_program(source)
    target = boundary_goal()["target"]
    commands = [{"command": "set_parameters", "values": {"corner_radius": FINAL_RADIUS}}]
    goals = [boundary_goal(), {"kind": "preserve_face_attributes", "target": target}]
    with Client(BINARY, reference=reference) as client:
        built = ProgramDocument(client).build(source)
        state = client.inspect()
        document_id = state["document_id"]
        base = client.inspect_face(target, expected_document_id=document_id,
                                   expected_revision=state["revision"])
        assert finish(base) == floor_finish(state)
        with client.prepare(commands, goals=goals, detail="full") as full:
            full_size = encoded_size(full.result)
            comparison = PreviewInspection(full.result)
            full_geometry, _ = check_housing(comparison, FINAL_RADIUS)
            full_finish = floor_finish(comparison.inspect())
        with client.prepare(commands, goals=goals, detail="compact") as candidate:
            assert candidate.result["goals"]["passed"]
            face_report = candidate.inspect_face(target, expected_document_id=document_id)
            assert face_report["entity_scope"] == "unpublished_candidate"
            assert face_report["face"]["id"] != base["face"]["id"]
            assert finish(face_report) == full_finish == finish(base)
            sizes = {"full_prepare": full_size, "compact_prepare": encoded_size(candidate.result),
                     "candidate_face": encoded_size(face_report), "published_face": encoded_size(base)}
            assert sizes["compact_prepare"] + sizes["candidate_face"] < full_size
            candidate.commit(detail="compact")
        # The retained housing oracle measures the actual recess, outline and closed shell.
        assert check_housing(client, FINAL_RADIUS)[0] == full_geometry
        final = client.inspect_face(target, expected_document_id=document_id,
                                    expected_revision=client.revision)
        assert final["face"] == face_report["face"]
        return {"executor": built["receipt"]["backend"], "result_sizes_bytes": sizes,
                "floor_corners": 16, "regenerated_face_id": True, "protected_finish_exact": True,
                "published_face_matches_prepared": True, "geometry": full_geometry}


def main():
    root = ROOT / "artifacts/local"
    root.mkdir(parents=True, exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="battery-face-inspection-", dir=root))
    print(out, flush=True)
    write_json(out / "summary.json", {"driver": "scripts/review_battery_face_inspection.py",
               "cli_sha256": digest(BINARY), "byte_unit": "compactly re-encoded JSON result, excluding envelope",
               "reference": review(True), "wgpu": review(False)})


if __name__ == "__main__":
    main()
