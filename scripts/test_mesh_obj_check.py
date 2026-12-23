#!/usr/bin/env python3
"""OBJ audit tests through the Rust CPU boundary; no GPU."""

import json
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "sdk" / "python"))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts" / "oracles"))
from python_export_checks import mesh_obj_check as oracle
from mold._legacy import mesh_obj_check
from mold._legacy.mesh_obj_check import ObjCheckError, check_obj, read_obj


BOX_POINTS = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0),
              (0, 0, 1), (1, 0, 1), (1, 1, 1), (0, 1, 1)]
BOX_FACES = [(0, 2, 1), (0, 3, 2), (4, 5, 6), (4, 6, 7),
             (0, 1, 5), (0, 5, 4), (1, 2, 6), (1, 6, 5),
             (2, 3, 7), (2, 7, 6), (3, 0, 4), (3, 4, 7)]


def obj(points, faces):
    return "".join("v " + " ".join(map(str, p)) + "\n" for p in points) + "".join(
        "f " + " ".join(str(v + 1) for v in face) + "\n" for face in faces)


class ObjCheckTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.path = pathlib.Path(self.directory.name) / "mesh.obj"

    def tearDown(self):
        self.directory.cleanup()

    def write(self, text):
        self.path.write_text(text)
        return self.path

    def check(self, points, faces, **kwargs):
        return check_obj(self.write(obj(points, faces)), **kwargs)

    def test_landmarks_check_both_directions_on_used_vertices(self):
        path = self.write(obj(BOX_POINTS + [(9, 9, 9)], BOX_FACES))
        check = mesh_obj_check.check_landmarks
        self.assertTrue(check(path, BOX_POINTS[::-1], tolerance=0, cover_all=True)["ok"])
        extra = check(path, BOX_POINTS[:-1], tolerance=0)
        self.assertTrue(extra["ok"])
        self.assertEqual(extra["obj_vertex_number"], 8)
        self.assertFalse(check(path, BOX_POINTS[:-1], tolerance=.99, cover_all=True)["ok"])
        self.assertTrue(check(path, BOX_POINTS[:-1], tolerance=1, cover_all=True)["ok"])
        self.assertFalse(check(path, [(9, 9, 9)], tolerance=0)["ok"])
        self.assertFalse(check(path, [(.5, .5, 0)], tolerance=.5)["ok"])
        for point in [(2**53+1, 0, 0), (False, 0, 0), (float("nan"), 0, 0)]:
            with self.assertRaises(ValueError):
                check(path, [point], tolerance=0)

    def test_closed_reference_cube_and_exact_expectations(self):
        result = self.check(BOX_POINTS, BOX_FACES, expected={
            "counts": {"vertices": 8, "triangles": 12, "edges": 18,
                       "components": 1, "boundary_loops": 0},
            "topology": {"closed": True, "euler_characteristic": 2},
            "bounds": {"min": [0, 0, 0], "max": [1, 1, 1]},
            "area": {"total": 6}, "signed_volume": 1,
        })
        self.assertTrue(result["ok"], result)
        self.assertEqual(result, check_obj(self.path, expected={
            "counts": {"vertices": 8, "triangles": 12, "edges": 18,
                       "components": 1, "boundary_loops": 0},
            "topology": {"closed": True, "euler_characteristic": 2},
            "bounds": {"min": [0, 0, 0], "max": [1, 1, 1]},
            "area": {"total": 6}, "signed_volume": 1,
        }))
        self.assertEqual(result["self_intersections"], "not_checked")

    def test_open_sheet_and_cube_opening(self):
        sheet = self.check(BOX_POINTS[:4], [(0, 1, 2), (0, 2, 3)])
        self.assertTrue(sheet["ok"], sheet)
        self.assertEqual(sheet["counts"]["boundary_loops"], 1)
        self.assertEqual(sheet["counts"]["boundary_edges"], 4)
        self.assertEqual(sheet["topology"]["euler_characteristic"], 1)
        self.assertIsNone(sheet["signed_volume"])
        opened = self.check(BOX_POINTS, BOX_FACES[:2] + BOX_FACES[4:])
        self.assertTrue(opened["ok"], opened)
        self.assertEqual(opened["counts"]["boundary_loops"], 1)
        self.assertFalse(opened["topology"]["closed"])
        self.assertFalse(check_obj(self.path, expected={"topology": {"closed": True}})["ok"])

    def test_annulus_has_two_boundary_loops(self):
        points = [(-2, -2, 0), (2, -2, 0), (2, 2, 0), (-2, 2, 0),
                  (-1, -1, 0), (1, -1, 0), (1, 1, 0), (-1, 1, 0)]
        faces = []
        for a in range(4):
            b = (a + 1) % 4
            faces += [(a, b, b + 4), (a, b + 4, a + 4)]
        report = self.check(points, faces)
        self.assertTrue(report["ok"], report)
        self.assertEqual(report["counts"]["boundary_loops"], 2)
        self.assertEqual(report["topology"]["euler_characteristic"], 0)
        self.assertEqual(report["area"]["total"], 12)

    def test_closed_square_prism_with_through_hole(self):
        ring = [(-2, -2, 0), (2, -2, 0), (2, 2, 0), (-2, 2, 0),
                (-1, -1, 0), (1, -1, 0), (1, 1, 0), (-1, 1, 0)]
        points = ring + [(x, y, 2) for x, y, _ in ring]
        faces = []
        for a in range(4):
            b = (a + 1) % 4
            annulus = [(a, b, b + 4), (a, b + 4, a + 4)]
            faces += [tuple(reversed(f)) for f in annulus]
            faces += [tuple(v + 8 for v in f) for f in annulus]
            faces += [(a, b, b + 8), (a, b + 8, a + 8)]
            faces += [(b + 4, a + 4, a + 12), (b + 4, a + 12, b + 12)]
        report = self.check(points, faces)
        self.assertTrue(report["ok"], report)
        self.assertTrue(report["topology"]["closed"])
        self.assertEqual(report["topology"]["euler_characteristic"], 0)
        self.assertEqual(report["counts"]["components"], 1)
        self.assertEqual(report["counts"]["boundary_loops"], 0)
        self.assertEqual(report["signed_volume"], 24)
        self.assertEqual(report["area"]["total"], 72)

    def test_small_represented_coordinates_are_not_rounded(self):
        points = [(0.0, 0.0, 0.0), (1e-24, 0.0, 0.0), (0.0, 1e-24, 0.0)]
        report = self.check(points, [(0, 1, 2)])
        self.assertTrue(report["ok"], report)
        self.assertEqual(read_obj(self.path)[0], points)
        self.assertEqual(report["bounds"]["max"], [1e-24, 1e-24, 0.0])
        self.assertGreater(report["area"]["min"], 0)

    def test_units_coordinates_and_volume_remain_authored(self):
        for scale, offset in [(0.125, (17.25, -38.5, 9.75)), (37.5, (-20, 15, 4))]:
            with self.subTest(scale=scale):
                points = [tuple(p[i] * scale + offset[i] for i in range(3)) for p in BOX_POINTS]
                result = self.check(points, BOX_FACES)
                self.assertTrue(result["ok"], result)
                self.assertEqual(read_obj(self.path)[0], points)
                self.assertEqual(result["signed_volume"], scale ** 3)
                self.assertEqual(result["area"]["total"], 6 * scale ** 2)
                self.assertEqual(result["bounds"]["min"], list(offset))
                self.assertEqual(result["bounds"]["max"], [v + scale for v in offset])

    def test_negative_inner_shell_and_separate_components(self):
        outer = [tuple(4 * v for v in p) for p in BOX_POINTS]
        inner = [tuple(1 + v for v in p) for p in BOX_POINTS]
        faces = BOX_FACES + [tuple(v + 8 for v in reversed(face)) for face in BOX_FACES]
        report = self.check(outer + inner, faces)
        self.assertTrue(report["ok"], report)
        self.assertTrue(report["topology"]["closed"])
        self.assertEqual(report["counts"]["components"], 2)
        self.assertEqual(report["signed_volume"], 63)
        reversed_report = self.check(BOX_POINTS, [tuple(reversed(f)) for f in BOX_FACES])
        self.assertTrue(reversed_report["ok"])
        self.assertEqual(reversed_report["signed_volume"], -1)

    def test_suffixes_negative_indices_and_metadata(self):
        text = "# standard OBJ\no patch\ng surface\nmtllib a.mtl\nusemtl red\ns off\n"
        text += "v 0 0 0 1\nv 1 0 0\nv 1 1 0\nv 0 1 0\n"
        text += "vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\n"
        text += "f -4/-4/-1 -3/-3/-1 -2/-2/-1 # triangle\nf 1//1 3//1 4//1\n"
        report = check_obj(self.write(text))
        self.assertTrue(report["ok"], report)
        self.assertEqual(read_obj(self.path)[1], [(0, 1, 2), (0, 2, 3)])

    def test_uv_seams_keep_shared_vertex_topology(self):
        text = obj(BOX_POINTS, []) + "vt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 0 1\n"
        for index, face in enumerate(BOX_FACES):
            text += "f " + " ".join(f"{v + 1}/{(index + corner) % 4 + 1}/1" for corner, v in enumerate(face)) + "\n"
        report = check_obj(self.write(text))
        self.assertTrue(report["ok"], report)
        self.assertTrue(report["topology"]["closed"])

    def test_duplicate_positions_are_not_welded_or_distance_merged(self):
        # Two triangles touch at an exactly coincident pair of distinct indices.
        points = [(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 0), (-1, 0, 0), (0, -1, 0)]
        report = self.check(points, [(0, 1, 2), (3, 4, 5)])
        self.assertTrue(report["ok"], report)
        self.assertEqual(report["counts"]["duplicate_position_vertices"], 1)
        self.assertEqual(report["counts"]["components"], 2)
        self.assertEqual(report["counts"]["vertices"], 6)
        points[3] = (1e-30, 0, 0)
        report = self.check(points, [(0, 1, 2), (3, 4, 5)])
        self.assertEqual(report["counts"]["duplicate_position_vertices"], 0)

    def test_three_faces_at_edge_are_nonmanifold(self):
        report = self.check([(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1)],
                            [(0, 1, 2), (1, 0, 3), (0, 1, 4)])
        self.assertFalse(report["ok"])
        self.assertEqual(report["counts"]["nonmanifold_edges"], 1)
        self.assertEqual(report["counts"]["nonmanifold_vertices"], 2)
        self.assertEqual(report["counts"]["components"], 1)
        self.assertIsNone(report["signed_volume"])

    def test_bowtie_and_touching_closed_shell_vertex_links(self):
        report = self.check([(0, 0, 0), (1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0)],
                            [(0, 1, 2), (0, 3, 4)])
        self.assertFalse(report["ok"])
        self.assertEqual(report["counts"]["nonmanifold_edges"], 0)
        self.assertEqual(report["counts"]["nonmanifold_vertices"], 1)
        # Two cubes sharing one indexed point: edge manifold, disconnected link.
        other = [tuple(-v for v in p) for p in BOX_POINTS[1:]]
        remap = {0: 0, **{i: i + 7 for i in range(1, 8)}}
        report = self.check(BOX_POINTS + other, BOX_FACES + [tuple(remap[v] for v in f) for f in BOX_FACES])
        self.assertEqual(report["counts"]["nonmanifold_vertices"], 1)
        self.assertEqual(report["counts"]["nonmanifold_edges"], 0)
        self.assertFalse(report["topology"]["closed"])

    def test_inconsistent_winding_is_a_failure(self):
        report = self.check(BOX_POINTS, [tuple(reversed(BOX_FACES[0]))] + BOX_FACES[1:])
        self.assertFalse(report["ok"])
        self.assertEqual(report["counts"]["winding_conflicts"], 3)
        self.assertTrue(report["topology"]["closed"])
        self.assertFalse(report["topology"]["consistently_oriented"])
        self.assertIsNone(report["signed_volume"])

    def test_degeneracy_duplicates_and_orphans_fail(self):
        report = self.check([(0, 0, 0), (1, 0, 0), (2, 0, 0), (9, 8, 7)], [(0, 1, 2), (0, 2, 1)])
        self.assertFalse(report["ok"])
        self.assertEqual(report["counts"]["zero_area_triangles"], 2)
        self.assertEqual(report["counts"]["duplicate_triangles"], 1)
        self.assertEqual(report["counts"]["orphan_vertices"], 1)
        self.assertEqual(report["topology"]["euler_characteristic"], 2)
        self.assertEqual(report["bounds"]["max"], [9, 8, 7])
        repeated = self.check(BOX_POINTS[:3], [(0, 1, 1)])
        self.assertFalse(repeated["ok"])
        self.assertEqual(repeated["counts"]["zero_area_triangles"], 1)

    def test_duplicate_geometric_faces_across_distinct_indices_fail(self):
        points = [(0, 0, 0), (1, 0, 0), (0, 1, 0)] * 2
        report = self.check(points, [(0, 1, 2), (3, 5, 4)])
        self.assertFalse(report["ok"])
        self.assertEqual(report["counts"]["duplicate_triangles"], 0)
        self.assertEqual(report["counts"]["geometric_duplicate_triangles"], 1)

    def test_empty_surface_and_bounded_witnesses(self):
        self.assertFalse(check_obj(self.write("# empty\n"))["ok"])
        report = self.check([(i, 0, 0) for i in range(100)], [])
        self.assertEqual(report["issues"][0]["count"], 100)
        self.assertEqual(len(report["issues"][0]["samples"]), 8)

    def test_exact_expected_mismatch_no_rounding_or_loosened_tolerance(self):
        report = self.check(BOX_POINTS, BOX_FACES, expected={"signed_volume": 1.0000000000000002})
        self.assertFalse(report["ok"])
        self.assertEqual(report["expected_mismatches"][0]["field"], "signed_volume")
        for expected in ({"bad": 1}, {"counts": {"bad": 2}}, {"ok": True}, []):
            with self.subTest(expected=expected), self.assertRaises(ValueError):
                check_obj(self.path, expected=expected)

    def test_reject_malformed_nonfinite_unsupported_and_untriangulated(self):
        base = obj(BOX_POINTS[:3], [])
        invalid = ["v nan 0 0\n", "v inf 0 0\n", "v 1e91 0 0\n", "v 0 0\n", "v 0 0 0 2\n",
                   base + "f 1 2 3 1\n", base + "f 0 2 3\n", base + "f -4 -2 -1\n",
                   base + "f 1 2 4\n", base + "f ++1 2 3\n", base + "f 1/1 2/1 3/1\n",
                   base + "f 1//1 2//1 3//1\n", base + "f 1/ 2/ 3/\n",
                   base + "f 1///2 2 3\n", base + "l 1 2\n", "curv 0 1 1 2\n", "vt 0 0 0 0\n"]
        for text in invalid:
            with self.subTest(text=text), self.assertRaisesRegex(ObjCheckError, r"mesh.obj:\d+:"):
                check_obj(self.write(text))
        self.path.write_bytes(b"v \xff\n")
        with self.assertRaisesRegex(ObjCheckError, "UTF-8"):
            check_obj(self.path)

    def test_parse_budgets_and_missing_file(self):
        for constant, value, text in [
            ("MAX_BYTES", 2, "# long\n"), ("MAX_LINE_BYTES", 3, "# long\n"),
            ("MAX_VERTICES", 2, obj(BOX_POINTS[:3], [])),
            ("MAX_TRIANGLES", 0, obj(BOX_POINTS[:3], [(0, 1, 2)])),
            ("MAX_ATTRIBUTES", 0, "vn 0 0 1\n"),
        ]:
            with self.subTest(constant=constant), patch.object(oracle, constant, value), self.assertRaises(oracle.ObjCheckError):
                oracle.check_obj(self.write(text))
        with self.assertRaises(ObjCheckError):
            check_obj(pathlib.Path(self.directory.name) / "missing.obj")

    def test_cli_status_and_json(self):
        env = dict(os.environ, PYTHONPATH=str(pathlib.Path(__file__).resolve().parents[1] / "sdk" / "python"))
        cmd = [sys.executable, "-W", "ignore::RuntimeWarning:runpy", "-m", "mold._legacy.mesh_obj_check"]
        self.write(obj(BOX_POINTS, BOX_FACES))
        good = subprocess.run([*cmd, str(self.path)], env=env, capture_output=True, text=True)
        self.assertEqual(good.returncode, 0, good.stderr)
        self.assertTrue(json.loads(good.stdout)["ok"])
        bad = subprocess.run([*cmd, str(self.path), "--expected", '{"signed_volume":2}'], env=env, capture_output=True, text=True)
        self.assertEqual(bad.returncode, 1)
        self.write("v nan 0 0\n")
        invalid = subprocess.run([*cmd, str(self.path)], env=env, capture_output=True, text=True)
        self.assertEqual(invalid.returncode, 2)
        self.assertIn("error", json.loads(invalid.stdout))
        self.assertEqual(invalid.stderr, "")


if __name__ == "__main__":
    unittest.main()
