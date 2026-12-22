"""Compare the production Rust verification paths with frozen Python oracles."""
from copy import deepcopy
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk" / "python"))
from mold._legacy import install_legacy_aliases; install_legacy_aliases()
sys.path.insert(0, str(ROOT / "scripts" / "oracles"))

from mold._legacy import mesh_box_check as boxes
from mold._legacy.mesh_kernel import Client
from mold._legacy import mesh_material_intervals as material
from mold._legacy import mesh_measure as measurement
from mold._legacy import mesh_obj_check as obj_check
from mold._legacy import mesh_panel_check as panels
from mold._legacy import mesh_plane_profile_policy as plane_profile
from mold._legacy import mesh_profile_check as profile
from mold._legacy.mesh_rust_checks import _binary, verify
from mold._legacy import mesh_triangle_contacts as contacts
from mold._legacy.mesh_polygon import IndexedMesh, PolygonDocument
from python_export_checks import (
    mesh_box_check as py_boxes,
    mesh_material_intervals as py_material,
    mesh_measure as py_measurement,
    mesh_obj_check as py_obj,
    mesh_panel_check as py_panels,
    mesh_plane_profile_policy as py_plane_profile,
    mesh_profile_check as py_profile,
    mesh_triangle_contacts as py_contacts,
)
from test_mesh_material_intervals import combine, cuboid, probe, reverse
from test_mesh_plane_profile_policy import target, triangulated
from test_mesh_triangle_contacts import obj


def grid_mesh(rectangles):
    vertices, quads = py_boxes._grid_cage(rectangles)
    return vertices, [t for a, b, c, d in quads for t in [(a, b, c), (a, c, d)]]


class RustGeometryParityTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.binary = _binary()
        process = subprocess.run([cls.binary, "verify-export"], input="{}", text=True,
                                 capture_output=True, timeout=20)
        if process.returncode != 0:
            raise AssertionError("Differential checks require an existing mesh-cli with verify-export support")

    def setUp(self):
        local = ROOT / "artifacts" / "local"
        local.mkdir(exist_ok=True)
        directory = tempfile.TemporaryDirectory(prefix="rust-check-parity-", dir=local)
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "fixture.obj"
        self.maxDiff = None

    def compare(self, rust, python, mesh, *, ok, **options):
        self.path.write_text(obj(*mesh), encoding="utf-8")
        oracle = python(self.path, **options)
        self.assertEqual(oracle["ok"], ok, oracle)
        self.assertEqual(rust(self.path, **options), oracle)

    def rejects(self, rust, python, mesh, *, error, **options):
        self.path.write_text(obj(*mesh), encoding="utf-8")
        for implementation in (python, rust):
            with self.subTest(implementation=implementation.__module__):
                with self.assertRaisesRegex(ValueError, error):
                    implementation(self.path, **options)

    def test_obj_parser_topology_landmarks_and_volume(self):
        self.path.write_text(
            "v 0 0 0\nv 1.0000000000000002 0 0\nv 0 1 0\n"
            "vt .5 .5\nvn 0 0 1\nf -3/-1/-1 -2/-1/-1 -1/-1/-1\n",
            encoding="utf-8",
        )
        self.assertEqual(obj_check.read_obj(self.path), py_obj.read_obj(self.path))

        mesh = cuboid()
        self.compare(obj_check.check_obj, py_obj.check_obj, mesh, ok=True)
        self.compare(obj_check.check_obj, py_obj.check_obj, (mesh[0], mesh[1][:-1]),
                     ok=False, expected={"topology": {"closed": True}})
        self.compare(obj_check.check_obj, py_obj.check_obj, (mesh[0], mesh[1] + mesh[1][:1]), ok=False)
        points = [(p[0] + 0.125, p[1], p[2]) for p in mesh[0]]
        for tolerance, ok in ((0.125, True), (math.nextafter(0.125, 0), False)):
            self.compare(obj_check.check_landmarks, py_obj.check_landmarks, mesh,
                         points=points, tolerance=tolerance, cover_all=True, ok=ok)
        self.path.write_text(obj(*mesh), encoding="utf-8")
        py_material._require_positive_volume(*mesh)
        self.assertTrue(verify("positive_volume", path=self.path)["ok"])
        inverted = reverse(mesh)
        self.path.write_text(obj(*inverted), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "positive exact net signed volume"):
            py_material._require_positive_volume(*inverted)
        with self.assertRaisesRegex(ValueError, "positive exact net signed volume"):
            verify("positive_volume", path=self.path)

    def test_contacts_distinguish_touch_from_one_ulp_gap_and_ignore_winding(self):
        first = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
        for y, ok in ((math.nextafter(0.5, math.inf), True), (0.5, False),
                      (math.nextafter(0.5, 0), False)):
            second = [(0.5, y, 0), (1.5, 0.5, 0), (0.5, 1.5, 0)]
            for face in ((3, 4, 5), (5, 4, 3)):
                with self.subTest(y=y, face=face):
                    self.compare(contacts.check_self_intersections, py_contacts.check_self_intersections,
                                 (first + second, [(0, 1, 2), face]), ok=ok)

    def test_panels_accept_alternate_diagonals_and_reject_reversed_winding(self):
        vertices = [(0, 0, 0), (2, 0, 0), (2, 2, 0), (0, 2, 0)]
        options = {"vertices": vertices, "faces": [[0, 1, 2, 3]], "tolerance": 0}
        for triangles, ok in (([(0, 1, 2), (0, 2, 3)], True),
                              ([(0, 1, 3), (1, 2, 3)], True),
                              ([(2, 1, 0), (0, 2, 3)], False)):
            self.compare(panels.check_panels, py_panels.check_panels,
                         (vertices, triangles), ok=ok, **options)

    def test_box_union_and_difference_keep_sampled_and_grid_evidence(self):
        solid = [{"min": [0, 0, 0], "max": [4, 4, 4]}]
        options = {"boxes": solid, "tolerance": 0, "grid_panels": True}
        mesh = grid_mesh(py_boxes._expected(solid)[0])
        self.compare(boxes.check_box_union, py_boxes.check_box_union, mesh, ok=True, **options)
        self.compare(boxes.check_box_union, py_boxes.check_box_union, reverse(mesh), ok=False, **options)

        cutters = [{"min": [1, 1, 1], "max": [3, 3, 3]}]
        cavity = grid_mesh(py_boxes._expected_difference(solid, cutters)[0])
        options["cutters"] = cutters
        self.compare(boxes.check_box_difference, py_boxes.check_box_difference, cavity, ok=True, **options)
        self.compare(boxes.check_box_difference, py_boxes.check_box_difference, mesh, ok=False, **options)

    def test_profile_checks_preserve_openings_and_caps(self):
        options = {
            "outer": {"min": [0, 0], "max": [4, 4]},
            "holes": [{"min": [1, 1], "max": [3, 3]}],
            "axis": "Z", "interval": [-1, 2], "tolerance": 0,
        }
        material_boxes = py_profile.profile_boxes(
            options["outer"], options["holes"], axis=options["axis"], interval=options["interval"])
        vertices, triangles = grid_mesh(py_boxes._expected(material_boxes)[0])
        self.compare(profile.check_extruded_profile, py_profile.check_extruded_profile,
                     (vertices, triangles), ok=True, **options)
        self.compare(profile.check_extruded_profile, py_profile.check_extruded_profile,
                     (vertices, triangles[:-1]), ok=False, **options)

        options = target()
        vertices, triangles = triangulated(options, alternate=True)
        self.compare(plane_profile.check_plane_capped_profile, py_plane_profile.check_plane_capped_profile,
                     (vertices, triangles), ok=True, **options)
        damaged = deepcopy(triangles)
        damaged[0].reverse()
        self.compare(plane_profile.check_plane_capped_profile, py_plane_profile.check_plane_capped_profile,
                     (vertices, damaged), ok=False, **options)

    def test_material_intervals_keep_fan_orientation_and_exact_depths(self):
        probes = {"diagonal": probe(at=(0.5, 0.5), expected=[[0, 1]]),
                  "clear": probe(at=(1.0000000000000002, 0.5), expected=[])}
        self.compare(material.check_material_intervals, py_material.check_material_intervals,
                     cuboid(), probes=probes, tolerance=0, ok=True)
        self.rejects(material.check_material_intervals, py_material.check_material_intervals,
                     reverse(cuboid()), probes=probes, tolerance=0, error="net signed volume")
        outer = cuboid((0, 0, 0), (4, 4, 4))
        inner = cuboid((1, 1, 1), (3, 3, 3))
        cavity = {"through": probe(at=(1.5, 1.5), expected=[[0, 1], [3, 4]])}
        self.compare(material.check_material_intervals, py_material.check_material_intervals,
                     combine(outer, reverse(inner)), probes=cavity, tolerance=0, ok=True)
        self.rejects(material.check_material_intervals, py_material.check_material_intervals,
                     combine(outer, inner), probes=cavity, tolerance=0, error="proper entry and exit")
        wedge = ([(0, 0, 1), (1, 0, 1), (0, 1, 1), (1, 0, 2)],
                 [(0, 2, 1), (0, 1, 3), (1, 2, 3), (2, 0, 3)])
        self.rejects(material.check_material_intervals, py_material.check_material_intervals,
                     wedge, probes={"thin": probe(at=(2**-55, 0.25))}, tolerance=1e90,
                     error="f64 depths collapse")

        batched = {f"probe_{i}": probe(expected=[[0, 1]]) for i in reversed(range(41))}
        batched["probe_4"]["expected"] = [[0, 0.9]]
        self.compare(material.check_material_intervals_batched, py_material.check_material_intervals_batched,
                     cuboid(), probes=batched, tolerance=0, ok=False)

    def test_native_discovery_identity_and_session_scope(self):
        from mold._legacy.mesh_kernel import KernelError
        self.path.write_text(obj(*cuboid()), encoding="utf-8")
        with Client(self.binary, reference=True) as client:
            before = client.inspect()
            for command in ("verify_export", "measure_geometry"):
                description = client.call({"command":"describe_command", "name":command})
                self.assertTrue(description["execution"]["read_only"])
                self.assertFalse(description["execution"]["published"])
            request = {"command":"measure_geometry", "expected_document_id":before["document_id"],
                       "expected_revision":before["revision"], "specification":{"components":0},
                       "metres_per_model_unit":1}
            self.assertTrue(client.call(request)["ok"])
            for field, value in (("expected_document_id","different-document"),
                                 ("expected_revision",before["revision"]+1),
                                 ("metres_per_model_unit",2**53+1)):
                with self.assertRaises(KernelError):
                    client.call(dict(request, **{field:value}))
                self.assertEqual(client.inspect(), before)
            client.call({"command":"precise_begin", "expected_revision":before["revision"]})
            self.assertTrue(obj_check.check_obj(self.path)["ok"])
            with self.assertRaisesRegex(KernelError, "precise document active"):
                client.call(request)
        with Client(self.binary, reference=True) as client:
            client.call({"command":"asset_begin", "expected_revision":0})
            description = client.call({"command":"describe_command", "name":"verify_export"})
            self.assertTrue(description["asset_scope"]["permitted"])
            self.assertTrue(obj_check.check_obj(self.path)["ok"])

    def test_publication_handoff_and_failed_gate_use_pinned_binary(self):
        import os
        from unittest.mock import patch
        from mold._legacy.mesh_author import build
        from mold._legacy.mesh_handoff import check_handoff
        from mold._legacy.mesh_indexed import Program, ring_solid
        rows = [[(0,0,0), (3,0,0), (3,1,0), (0,1,0)],
                [(0,0,1), (3,0,1), (3,1,1), (0,1,1)]]
        program = Program().add("body", ring_solid(rows, side_triangles=True))
        policy = {"box_union":{"boxes":[{"min":[0,0,0],"max":[3,1,1]}],"tolerance":0},
                  "material_probes":{"probes":{"center":{"axis":"Z","at":[1,.5],"expected":[[0,1]]}},"tolerance":0},
                  "self_intersections":{}}
        # The live Client must use its pinned binary despite unrelated environment.
        with patch.dict(os.environ, {"MESH_GEOMETRY_BINARY":"/missing/unselected-mesh-cli"}):
            report = build(program, binary=self.binary, reference=True, verify=True, receipt=True,
                           checks={"components":1,"volume":{"min":3,"max":3}},
                           export_checks=policy, out=self.path.parent/"published")
        self.assertTrue(all(value["ok"] for value in report["export_checks"].values()))
        handoff = check_handoff(self.path.parent/"published", {"obj":"model.obj",
                     "files":["model.obj","native.mesh.json"],
                     "export_checks":{"box_union":policy["box_union"]},
                     "material_probes":policy["material_probes"]})
        self.assertTrue(handoff["ok"], handoff)
        with self.assertRaises(measurement.MeasurementError):
            build(program, binary=self.binary, reference=True, verify=True,
                  checks={"volume":{"min":4,"max":4}}, out=self.path.parent/"rejected")
        self.assertFalse((self.path.parent/"rejected").exists())

    def wire_request(self, payload, *, jsonl=False):
        args = ["run", "--reference"] if jsonl else ["verify-export"]
        if jsonl:
            payload = '{"command":"verify_export","request":' + payload + '}\n'
        process = subprocess.run([self.binary, *args], input=payload, text=True,
                                 capture_output=True, timeout=20, check=True)
        return json.loads(process.stdout)

    def test_transport_rejects_duplicate_keys_and_lossy_large_integers(self):
        self.path.write_text(obj(*cuboid()), encoding="utf-8")
        request = {"checker": "material_intervals", "path": str(self.path),
                   "options": {"tolerance": 0, "probes": {"outside": probe(at=(2**80, 0.5), expected=[])}}}
        payload = json.dumps(request)
        reply = self.wire_request(payload)
        self.assertTrue(reply["ok"], reply)
        self.assertEqual(reply["result"]["executor"], "cpu_export_diagnostic")
        self.assertEqual(reply["result"]["read_only"], True)
        self.assertEqual(reply["result"]["published"], False)
        self.assertEqual(reply["result"]["report"]["probes"]["outside"]["at"][0], 2**80)
        for invalid, reason in (
            (payload.replace('"tolerance": 0', '"tolerance": 0, "toleran\\u0063e": 1'),
             "duplicate JSON key"),
            (payload.replace(str(2**80), str(2**80 + 1)), "not exactly representable as f64"),
            (payload.replace(str(2**80), str(2**53 + 1)), "finite representable f64"),
        ):
            for jsonl in (False, True):
                with self.subTest(reason=reason, jsonl=jsonl):
                    reply = self.wire_request(invalid, jsonl=jsonl)
                    self.assertFalse(reply["ok"], reply)
                    self.assertIn(reason, reply["error"])

    def test_inline_positions_preserve_lossless_binary64(self):
        mesh = {"positions": [[2**80, 0, 0], [0, 1, 0], [0, 0, 1]],
                "triangles": [[0, 1, 2]]}
        request = {"checker": "read_obj", "mesh": mesh}
        reply = self.wire_request(json.dumps(request))
        self.assertTrue(reply["ok"], reply)
        self.assertEqual(reply["result"]["report"], mesh)
        mesh["positions"][0][0] = 2**53 + 1
        reply = self.wire_request(json.dumps(request))
        self.assertFalse(reply["ok"], reply)
        self.assertIn("representable coordinates", reply["error"])

    def test_live_measurement_matches_oracle_on_pinned_native_revision(self):
        positions, faces = cuboid()
        policy = {
            "components": 1, "euler_characteristic": 2, "boundary_loop_count": 0,
            "max_triangles": 12, "volume": {"outward": True},
            "bounds": {"min": [0, 0, 0], "max": [2, 2, 2], "tolerance": 0},
            "samples": {
                "ray": {"kind": "ray", "origin": [1, 1, 4], "direction": [0, 0, -2],
                        "hit": True, "distance": {"min": 2, "max": 2}},
                "nearest": {"kind": "nearest", "point": [1, 1, 4], "distance": {"min": 2, "max": 2}},
            },
        }
        with Client(self.binary, reference=True) as client:
            PolygonDocument(client).build(IndexedMesh(positions, faces))
            snapshot = client.inspect()
            options = {"snapshot": snapshot, "metres_per_model_unit": 2}
            self.assertEqual(measurement.measure(client, policy, **options),
                             py_measurement.measure(client, policy, **options))
            failing = deepcopy(policy)
            failing["samples"]["ray"]["distance"] = {"min": 0, "max": math.nextafter(2.0, 0)}
            with self.assertRaises(py_measurement.MeasurementError) as expected:
                py_measurement.measure(client, failing, **options)
            with self.assertRaises(measurement.MeasurementError) as actual:
                measurement.measure(client, failing, **options)
            self.assertEqual(actual.exception.diagnostic, expected.exception.diagnostic)
            self.assertEqual(client.inspect(), snapshot)


if __name__ == "__main__":
    unittest.main()
