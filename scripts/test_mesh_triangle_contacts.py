#!/usr/bin/env python3
"""Synthetic exported-triangle contact regressions; standard-library CPU only.

Fixtures here are authored independently of benchmark/release meshes. Their
intersection sets follow directly from the listed coordinates and shared indices.
"""

import itertools
import math
import pathlib
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "sdk" / "python"))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1] / "scripts" / "oracles"))
from python_export_checks import mesh_triangle_contacts as oracle
from mold._legacy import mesh_triangle_contacts
from mold._legacy.mesh_triangle_contacts import check_self_intersections


def obj(points, faces):
    return "".join("v " + " ".join(map(str, p)) + "\n" for p in points) + "".join(
        "f " + " ".join(str(v + 1) for v in face) + "\n" for face in faces)


class TriangleContactTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.path = pathlib.Path(self.directory.name) / "mesh.obj"

    def write(self, text):
        self.path.write_text(text)
        return self.path

    def check(self, points, faces, *, issues):
        report = check_self_intersections(self.write(obj(points, faces)))
        self.assertEqual(report["scope"], "exported_obj_triangles")
        self.assertEqual(report["triangle_count"], len(faces))
        self.assertEqual(report["ok"], issues == 0, report)
        self.assertEqual(report["issue_count"], issues, report)
        self.assertIsInstance(report["issues"], list)
        self.assertEqual(bool(report["issues"]), issues != 0, report)
        self.assertIs(type(report["tested_pairs"]), int)
        self.assertGreaterEqual(report["tested_pairs"], 0)
        self.assertLessEqual(report["tested_pairs"], len(faces) * (len(faces) - 1) // 2)
        return report

    def pair(self, a, b, *, issues):
        return self.check(a + b, [(0, 1, 2), (3, 4, 5)], issues=issues)

    def test_single_triangle_has_no_pairs(self):
        report = self.check([(0, 0, 0), (1, 0, 0), (0, 1, 0)],
                            [(0, 1, 2)], issues=0)
        self.assertEqual(report["tested_pairs"], 0)

    def test_proper_transverse_intersection_and_orientation_independence(self):
        a = [(-2, -2, 0), (2, -2, 0), (0, 2, 0)]
        b = [(0, -1, -1), (0, -1, 1), (0, 1, 0)]
        # The z=0 section of b lies strictly inside a, regardless of winding.
        for aa in itertools.permutations(a):
            for bb in itertools.permutations(b):
                with self.subTest(a=aa, b=bb):
                    self.pair(list(aa), list(bb), issues=1)

    def test_coplanar_crossing_without_contained_vertices(self):
        self.pair([(-2, -1, 0), (2, -1, 0), (0, 2, 0)],
                  [(-2, 1, 0), (2, 1, 0), (0, -2, 0)], issues=1)

    def test_coplanar_containment_in_each_projection(self):
        a = [(0, 0, 0), (4, 0, 0), (0, 4, 0)]
        b = [(1, 1, 0), (2, 1, 0), (1, 2, 0)]
        for axes in [(0, 1, 2), (2, 0, 1), (1, 2, 0)]:
            with self.subTest(axes=axes):
                self.pair([tuple(p[i] for i in axes) for p in a],
                          [tuple(p[i] for i in axes) for p in b], issues=1)

    def test_coplanar_disjoint_with_overlapping_boxes(self):
        # a is x+y<=1; all of b is x+y>=1.25.
        self.pair([(0, 0, 0), (1, 0, 0), (0, 1, 0)],
                  [(.5, .75, 0), (1.5, .75, 0), (.5, 1.75, 0)], issues=0)

    def test_binary64_ulp_gap_and_overlap_are_not_rounded(self):
        a = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
        for y, issues in [(math.nextafter(.5, math.inf), 0),
                          (.5, 1), (math.nextafter(.5, 0), 1)]:
            with self.subTest(y=y):
                self.pair(a, [(.5, y, 0), (1.5, .5, 0), (.5, 1.5, 0)],
                          issues=issues)

    def test_close_parallel_planes_are_disjoint(self):
        a = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
        self.pair(a, [(x, y, 2**-100) for x, y, _ in a], issues=0)

    def test_noncoplanar_disjoint_sections_with_overlapping_boxes(self):
        # In z=0, a has x+y<=2, but b's section has x=1 and y>=1.5.
        self.pair([(0, 0, 0), (2, 0, 0), (0, 2, 0)],
                  [(1, 1.5, -1), (1, 1.5, 1), (1, 2, 0)], issues=0)

    def test_unindexed_point_edge_and_vertex_on_face_contacts(self):
        a = [(0, 0, 0), (2, 0, 0), (0, 2, 0)]
        contacts = [
            [(0, 0, 0), (-1, 0, 0), (0, -1, 0)],  # coincident vertex
            [(0, 0, 0), (2, 0, 0), (1, -1, 0)],  # coincident edge
            [(.5, .5, 0), (.5, .5, 1), (1, .5, 1)],  # vertex on face
            [(1, 0, 0), (1, -1, 1), (1, -1, -1)],  # vertex on edge
            [(.5, .5, 0), (1, .5, 0), (.5, .5, 1)],  # edge on face
        ]
        for b in contacts:
            with self.subTest(b=b):
                self.pair(a, b, issues=1)

    def test_indexed_edge_is_legal_in_coplanar_and_folded_sheets(self):
        for p in [(0, -1, 0), (0, 0, 1), (0, 0, -1)]:
            for face in [(1, 0, 3), (0, 1, 3)]:
                with self.subTest(p=p, face=face):
                    self.check([(0, 0, 0), (1, 0, 0), (0, 1, 0), p],
                               [(0, 1, 2), face], issues=0)

    def test_indexed_point_is_legal_in_coplanar_and_folded_sheets(self):
        for extra in [[(-1, 0, 0), (0, -1, 0)],
                      [(0, 0, 1), (-1, 0, 1)]]:
            with self.subTest(extra=extra):
                self.check([(0, 0, 0), (2, 0, 0), (0, 2, 0)] + extra,
                           [(0, 1, 2), (0, 3, 4)], issues=0)

    def test_shared_vertex_does_not_exempt_intersection_away_from_vertex(self):
        for extra in [[(1, 1, -1), (1, 1, 1)],
                      [(1, 0, 0), (0, 1, 0)]]:
            with self.subTest(extra=extra):
                self.check([(0, 0, 0), (4, 0, 0), (0, 4, 0)] + extra,
                           [(0, 1, 2), (0, 3, 4)], issues=1)

    def test_shared_edge_does_not_exempt_coplanar_area_overlap(self):
        self.check([(0, 0, 0), (2, 0, 0), (0, 2, 0), (.5, .5, 0)],
                   [(0, 1, 2), (1, 0, 3)], issues=1)

    def test_duplicate_faces_are_issues_with_shared_or_distinct_indices(self):
        a = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
        for face in [(0, 1, 2), (2, 1, 0)]:
            with self.subTest(face=face):
                self.check(a, [(0, 1, 2), face], issues=1)
        self.pair(a, list(reversed(a)), issues=1)

    def test_duplicate_position_is_not_an_indexed_vertex_exemption(self):
        self.check([(0, 0, 0), (2, 0, 0), (0, 2, 0),
                    (0, 0, 0), (-1, 0, 0), (0, -1, 0)],
                   [(0, 1, 2), (3, 4, 5)], issues=1)

    def test_multiple_pair_count_and_deterministic_report(self):
        a = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
        report = self.check(a * 3, [(0, 1, 2), (3, 4, 5), (6, 7, 8)], issues=3)
        self.assertEqual(check_self_intersections(self.path), report)

    def test_scale_and_translation_preserve_contacts(self):
        a = [(-2, -2, 0), (2, -2, 0), (0, 2, 0)]
        b = [(0, -1, -1), (0, -1, 1), (0, 1, 0)]
        for scale, offset in [(1e-100, (0, 0, 0)), (1e80, (0, 0, 0)),
                              (.125, (2**30, -2**29, 2**28))]:
            with self.subTest(scale=scale, offset=offset):
                transformed = lambda ps: [tuple(x * scale + offset[i]
                                                for i, x in enumerate(p)) for p in ps]
                self.pair(transformed(a), transformed(b), issues=1)

    def test_oblique_coordinates_preserve_contact_dimension(self):
        # This integer shear is invertible, so it preserves intersection sets.
        transform = lambda ps: [(x + y, y + z, x + 2 * z) for x, y, z in ps]
        a = [(0, 0, 0), (4, 0, 0), (0, 4, 0)]
        for b, code in [([(1, 1, 0), (2, 1, 0), (1, 2, 0)],
                         "coplanar_area_overlap"),
                        ([(1, 1, -1), (1, 1, 1), (2, 1, 0)],
                         "improper_segment_contact"),
                        ([(1, 1, 0), (1, 1, 1), (2, 1, 1)],
                         "improper_point_contact")]:
            with self.subTest(code=code):
                report = self.pair(transform(a), transform(b), issues=1)
                self.assertEqual(report["issues"], [
                    {"code": code, "count": 1, "samples": [[1, 2]]}])

    def test_closed_tetrahedron_has_only_legal_indexed_edges(self):
        self.check([(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1)],
                   [(0, 2, 1), (0, 1, 3), (1, 2, 3), (2, 0, 3)], issues=0)

    def test_all_issues_counted_after_sample_limit(self):
        a = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
        report = self.check(a, [(0, 1, 2)] * 10, issues=45)
        self.assertEqual(report["tested_pairs"], 45)
        self.assertEqual(report["issues"][0]["count"], 45)
        self.assertEqual(len(report["issues"][0]["samples"]), 8)

    def test_degenerate_triangles_reject_even_without_candidate_pairs(self):
        for points, face in [([(0, 0, 0), (1, 1, 1), (2, 2, 2)], (0, 1, 2)),
                             ([(0, 0, 0), (1, 0, 0), (0, 1, 0)], (0, 0, 2)),
                             ([(0, 0, 0), (0, 0, 0), (0, 1, 0)], (0, 1, 2))]:
            with self.subTest(points=points, face=face):
                with self.assertRaises(ValueError):
                    check_self_intersections(self.write(obj(points, [face])))

    def test_malformed_or_nonfinite_obj_rejects(self):
        prefix = "v 0 0 0\nv 1 0 0\nv 0 1 0\n"
        for text in ["", prefix, prefix + "f 1 2 4\n", prefix + "f 0 2 3\n",
                     prefix + "f 1 2 3 1\n", prefix + "f 1/1 2/1 3/1\n",
                     "v nan 0 0\n", "v inf 0 0\n", "v 0 nope 0\n"]:
            with self.subTest(text=text):
                with self.assertRaises(ValueError):
                    check_self_intersections(self.write(text))

    def test_triangle_budget_boundary_and_rejection(self):
        # Widely separated triangles need no exact contact tests.
        points = [(3 * i + x, y, 0) for i in range(1001)
                  for x, y in [(0, 0), (1, 0), (0, 1)]]
        faces = [(3 * i, 3 * i + 1, 3 * i + 2) for i in range(1001)]
        self.check(points, faces[:1000], issues=0)
        with self.assertRaises(ValueError):
            check_self_intersections(self.write(obj(points, faces)))

    def test_exact_candidate_budget_is_inclusive_and_never_partial(self):
        a = [(0, 0, 0), (1, 0, 0), (0, 1, 0)]
        # Exercise the same guard with a small cap instead of 100,001 exact tests.
        with patch.object(oracle, "MAX_EXACT_CANDIDATES", 3):
            report = oracle.check_self_intersections(self.write(obj(a, [(0, 1, 2)] * 3)))
            self.assertEqual(sum(item["count"] for item in report["issues"]), 3)
            with self.assertRaises(ValueError):
                oracle.check_self_intersections(self.write(obj(a, [(0, 1, 2)] * 4)))
        # Native resource limits are fixed, not monkeypatchable by SDK callers.
        with self.assertRaisesRegex(ValueError, "100000 exact candidates"):
            check_self_intersections(self.write(obj(a, [(0, 1, 2)] * 448)))


if __name__ == "__main__":
    unittest.main()
