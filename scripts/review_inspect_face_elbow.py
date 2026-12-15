"""Check private annular elbow sockets using bounded SDK face reads only.

The measured edit route uses compact prepare/commit and inspect_face. It never
requests a whole mesh, full preview, region inspection, or viewer extraction.
"""
import argparse
import math
from pathlib import Path
import tempfile

from review_attribute_quality import ROOT, digest, write_json
from mesh_kernel import Client
from mesh_program import ProgramDocument, output_target
from review_coolant_elbow import BEND, OUTER, BORE, SIDES
from review_sweep_socket_frames import socket_program

TOLERANCE = 2e-7


def measure(face, angle, role):
    theta = 0.0 if role == "start_cap" else math.radians(angle)
    center = (BEND*math.cos(theta), BEND*math.sin(theta), 0.0)
    travel = math.copysign(1, angle)
    tangent = (-travel*math.sin(theta), travel*math.cos(theta), 0.0)
    assert face["corner_count"] == 2*SIDES
    outer, bore = face["rings"]
    assert outer["hole_name"] is None and bore["hole_name"] == "bore"
    assert len(outer["corners"]) == len(bore["corners"]) == SIDES
    points = [[corner["position"] for corner in ring["corners"]] for ring in (outer, bore)]
    plane = max(abs(sum((p[k]-center[k])*tangent[k] for k in range(3)))
                for ring in points for p in ring)
    radii = [max(abs(math.dist(point, center)-radius) for point in ring)
             for ring, radius in zip(points, (OUTER, BORE))]
    ring = points[0]
    area = [sum(a[(k+1)%3]*b[(k+2)%3]-a[(k+2)%3]*b[(k+1)%3]
                for a, b in zip(ring, ring[1:]+ring[:1])) for k in range(3)]
    normal_dot = sum(a*b for a, b in zip(area, tangent))/math.sqrt(sum(a*a for a in area))
    if role == "start_cap":
        normal_dot = -normal_dot
    # Verify each complete profile ring against its independent analytic station set.
    # With authored up +Z, profile X points radially inward and Y points along +Z.
    corners_error = []
    for ring, radius in zip(points, (OUTER, BORE)):
        remaining = list(ring)
        worst = 0.0
        for index in range(SIDES):
            phi = 2*math.pi*index/SIDES
            u, v = radius*math.cos(phi), radius*math.sin(phi)
            radial = BEND - travel*u
            expected = (radial*math.cos(theta), radial*math.sin(theta), v)
            error, match = min((math.dist(point, expected), slot) for slot, point in enumerate(remaining))
            worst = max(worst, error)
            remaining.pop(match)
        corners_error.append(worst)
    return dict(maximum_plane_distance=plane, maximum_outer_radius_error=radii[0],
                maximum_bore_radius_error=radii[1], outward_normal_dot=normal_dot,
                maximum_analytic_outer_corner_error=corners_error[0],
                maximum_analytic_bore_corner_error=corners_error[1],
                measured_vertices=2*SIDES)


def require_socket(report):
    assert report["maximum_plane_distance"] <= TOLERANCE, report
    assert report["maximum_outer_radius_error"] <= TOLERANCE, report
    assert report["maximum_bore_radius_error"] <= TOLERANCE, report
    assert report["maximum_analytic_outer_corner_error"] <= TOLERANCE, report
    assert report["maximum_analytic_bore_corner_error"] <= TOLERANCE, report
    assert report["outward_normal_dot"] > 1-1e-10, report


def read_caps(client, identity, revision, angle, preview=None):
    reports, faces = {}, {}
    for role in ("start_cap", "end_cap"):
        target = output_target("tube", role, "face", count=1)
        if preview is not None:
            result = preview.inspect_face(target, expected_document_id=identity, max_corners=2*SIDES)
            assert result["entity_scope"] == "unpublished_candidate"
            assert result["token"] == preview.token
        else:
            result = client.inspect_face(target, expected_document_id=identity,
                                         expected_revision=revision, max_corners=2*SIDES)
            assert result["entity_scope"] == "published" and result["token"] is None
        assert result["document_id"] == identity and result["revision"] == revision
        faces[role] = result["face"]
        reports[role] = measure(result["face"], angle, role)
    return faces, reports


def review(binary, reference, folder):
    with Client(binary, reference=reference) as client:
        built = ProgramDocument(client).build(socket_program())
        saved = client.call({"command": "save_compact", "path": str(folder/"initial.native.json")})
        identity, revision = saved["document_id"], saved["revision"]
        initial_faces, initial_reports = read_caps(client, identity, revision, 90)
        for report in initial_reports.values():
            require_socket(report)
        commands = [{"command": "set_parameters", "values": {
            "angle": 135, "out_x": -math.sqrt(0.5), "out_y": -math.sqrt(0.5)}}]
        with client.prepare(commands, detail="compact") as preview:
            assert preview.result["detail"] == "compact"
            assert "vertex_details" not in preview.result["preview"]
            assert "face_details" not in preview.result["preview"]
            candidate_faces, candidate_reports = read_caps(client, identity, revision, 135, preview)
            for report in candidate_reports.values():
                require_socket(report)
            # Exactly one read of each private cap occurs before publication.
            committed = preview.commit()
        published_revision = committed["current_revision"]
        assert published_revision == revision+1
        published_faces, published_reports = read_caps(client, identity, published_revision, 135)
        assert published_faces == candidate_faces
        assert published_reports == candidate_reports
        wrong_theta = math.radians(130)
        with client.prepare([{"command": "set_parameters", "values": {
                "out_x": -math.sin(wrong_theta), "out_y": math.cos(wrong_theta)}}],
                            detail="compact") as wrong:
            _, wrong_reports = read_caps(client, identity, published_revision, 135, wrong)
            require_socket(wrong_reports["start_cap"])
            try:
                require_socket(wrong_reports["end_cap"])
            except AssertionError:
                wrong_detected = True
            else:
                raise AssertionError("private face oracle accepted a wrongly oriented outlet tangent")
            wrong.discard()
        unchanged_faces, unchanged_reports = read_caps(client, identity, published_revision, 135)
        assert unchanged_faces == published_faces and unchanged_reports == published_reports
        # An identity/revision-guarded published read succeeding at the old revision
        # after discard proves that rejection did not publish or advance revision.
        return dict(executor=built["receipt"]["backend"], initial_revision=revision,
                    published_revision=published_revision, initial_caps=initial_reports,
                    private_caps=candidate_reports, published_caps_equal_private=True,
                    private_reads_before_commit=2, private_token_echo_exact=True,
                    wrong_tangent_private_caps=wrong_reports,
                    wrong_tangent_detected_and_discarded=wrong_detected,
                    published_revision_unchanged_after_discard=True,
                    route="compact prepare -> two bounded SDK inspect_face calls -> compact commit -> published face parity; no whole mesh/full preview",
                    scope="Stored annular cap corners, analytic planes/radii/station sets and outward normals; no interpolated wall or analytic-surface certification.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT/"target/release/mesh-cli")
    parser.add_argument("--executor", choices=("reference", "gpu", "both"), default="reference")
    args = parser.parse_args()
    local = ROOT/"artifacts/local"
    local.mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(prefix="inspect-face-elbow-", dir=local))
    print(out, flush=True)
    results = {}
    for name in (("reference", "gpu") if args.executor == "both" else (args.executor,)):
        folder = out/name
        folder.mkdir()
        results[name] = review(args.binary, name == "reference", folder)
    write_json(out/"summary.json", dict(driver="scripts/review_inspect_face_elbow.py",
               cli_sha256=digest(args.binary), tolerance=TOLERANCE, results=results))
    print(out/"summary.json", flush=True)


if __name__ == "__main__":
    main()
