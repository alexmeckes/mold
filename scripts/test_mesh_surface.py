#!/usr/bin/env python3
"""Focused public surface SDK checks; uses an existing CLI, never builds Rust."""
from collections.abc import Sequence
import json
import math
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk" / "python"))
from mold._legacy.mesh_kernel import Client, KernelError
from mold._legacy.mesh_polygon import IndexedMesh, PolygonDocument
from mold._legacy.mesh_surface import profile_surface, sampled_surface


class UnreadSequence(Sequence):
    def __init__(self, length):
        self.length = length

    def __len__(self):
        return self.length

    def __getitem__(self, index):
        raise AssertionError("oversized input must be rejected before reading coordinates")


class SurfaceTests(unittest.TestCase):
    def test_explicit_diagonal_parameter_order_and_flip(self):
        calls = []

        def point(u, v):
            calls.append((u, v))
            return (u, v, u * v)

        mesh = sampled_surface(point, u_count=3, v_count=2,
                               u_range=(2, 4), v_range=(5, 6))
        self.assertIsInstance(mesh, IndexedMesh)
        self.assertEqual(calls, [(2, 5), (3, 5), (4, 5), (2, 6), (3, 6), (4, 6)])
        self.assertEqual(mesh.faces, ((0, 1, 4), (0, 4, 3), (1, 2, 5), (1, 5, 4)))
        flipped = profile_surface([mesh.points[:3], mesh.points[3:]], flip=True)
        self.assertEqual(flipped.faces, tuple(tuple(reversed(f)) for f in mesh.faces))

    def test_periodic_endpoint_and_exact_shared_seam(self):
        calls = []
        mesh = sampled_surface(lambda u, v: calls.append((u, v)) or (u, v, 0),
                               u_count=4, v_count=3, wrap_u=True, wrap_v=True)
        self.assertEqual(len(mesh.points), 12)
        self.assertEqual(len(mesh.faces), 24)
        self.assertEqual(calls[-1], (.75, 2 / 3))
        self.assertEqual(mesh.faces[6:8], ((3, 0, 4), (3, 4, 7)))
        self.assertEqual(mesh.faces[-2:], ((11, 8, 0), (11, 0, 3)))

    def test_poles_are_single_authored_vertices(self):
        rows = [[(0, 0, -1)], [(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0)],
                [(0, 0, 1)]]
        mesh = profile_surface(rows, wrap_u=True)
        self.assertEqual(len(mesh.points), 6)
        self.assertEqual(mesh.faces[:4], ((0, 2, 1), (0, 3, 2), (0, 4, 3), (0, 1, 4)))
        self.assertEqual(mesh.faces[4:], ((1, 2, 5), (2, 3, 5), (3, 4, 5), (4, 1, 5)))
        rows[1][0] = (100, 100, 100)
        self.assertEqual(mesh.points[1], (1, 0, 0))
        # Open u emits a partial fan with two boundary spokes, without caps.
        self.assertEqual(len(profile_surface(rows[:2]).faces), 3)

    def test_reject_before_sampling_or_reading_coordinates(self):
        def forbidden(u, v):
            raise AssertionError("budget must precede callback")

        for counts in ((100001, 2), (400, 251), (300, 200), (True, 2)):
            with self.subTest(counts=counts), self.assertRaises(ValueError):
                sampled_surface(forbidden, u_count=counts[0], v_count=counts[1])
        with self.assertRaises(ValueError):
            profile_surface(UnreadSequence(100001))
        for width, count in ((400, 251), (300, 200)):
            with self.subTest(width=width), self.assertRaises(ValueError):
                profile_surface([UnreadSequence(width)] * count)
        with self.assertRaises(TypeError):
            profile_surface(iter([[(0, 0, 0), (1, 0, 0)]] * 2))

    def test_reject_invalid_structure_flags_domains_and_numbers(self):
        regular = [(0, 0, 0), (1, 0, 0)]
        for rows, options in (([regular, regular + [(2, 0, 0)]], {}),
                              ([[regular[0]], [regular[0]]], {}),
                              ([regular, [regular[0]], regular], {}),
                              ([[regular[0]], regular, regular], {"wrap_v": True}),
                              ([regular, regular], {"wrap_u": True}),
                              ([regular, regular], {"flip": 1})):
            with self.subTest(rows=rows, options=options), self.assertRaises(ValueError):
                profile_surface(rows, **options)
        for bad in (float("nan"), float("inf"), True, 10**1000):
            with self.subTest(bad=str(bad)[:20]), self.assertRaises(ValueError):
                sampled_surface(lambda u, v: (u, v, bad), u_count=2, v_count=2)
        for domain in ((1, 1), (2, 1), (0, float("inf")), (-1e308, 1e308)):
            with self.subTest(domain=domain), self.assertRaises(ValueError):
                sampled_surface(lambda u, v: (u, v, 0), u_count=2, v_count=2,
                                u_range=domain)

    def test_native_surfaces_roundtrip_orientation_and_strict_rejections(self):
        binary = ROOT / "target" / "release" / "mesh-cli"
        if not binary.is_file():
            self.skipTest("existing release CLI required; no Rust builds performed")
        local = ROOT / "artifacts" / "local"
        local.mkdir(exist_ok=True)
        out = Path(tempfile.mkdtemp(prefix="surface-sdk-test-", dir=local))
        cylinder = lambda u, v: (math.cos(u), math.sin(u), v)
        torus = lambda u, v: ((2 + .5 * math.cos(v)) * math.cos(u),
                              (2 + .5 * math.cos(v)) * math.sin(u), .5 * math.sin(v))
        cases = {
            "patch": (sampled_surface(lambda u, v: (u, v, .2 * u * v),
                                       u_count=3, v_count=3), 8, None),
            "wrapped_u": (sampled_surface(cylinder, u_count=8, v_count=3,
                                           u_range=(0, math.tau), wrap_u=True), 16, None),
            "wrapped_v": (sampled_surface(lambda u, v: cylinder(v, u),
                                           u_count=3, v_count=8,
                                           v_range=(0, math.tau), wrap_v=True, flip=True), 16, None),
            "torus": (sampled_surface(torus, u_count=8, v_count=6,
                                       u_range=(0, math.tau), v_range=(0, math.tau),
                                       wrap_u=True, wrap_v=True), 0, 0),
            "pole_fans": (profile_surface([[(0, 0, -1)],
                           [(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0)],
                           [(0, 0, 1)]], wrap_u=True), 0, 4 / 3),
        }
        report = {"backend": "explicit-reference", "cases": {}}
        for name, (source, boundary_edges, volume) in cases.items():
            with self.subTest(name=name):
                with Client(binary, reference=True) as client:
                    self.assertEqual(client.call({"command": "capabilities"})["backend"],
                                     "explicit-reference")
                    doc = PolygonDocument(client)
                    imported = doc.build(source)
                    self.assertEqual(imported["import"]["welded_vertices"], {})
                    before = doc.inspect()
                    mesh = before["mesh"]
                    self.assertEqual(mesh["vertices"], len(source.points))
                    self.assertEqual(mesh["faces"], len(source.faces))
                    self.assertEqual(mesh["boundary_edges"], boundary_edges)
                    self.assertEqual(mesh["components"], 1)
                    for face in mesh["face_details"]:
                        positions = [mesh["vertex_details"][str(v)] for v in face["vertices"]]
                        center = [sum(p[i] for p in positions) / 3 for i in range(3)]
                        normal = face["normal"]
                        if name == "patch":
                            self.assertGreater(normal[2], 0)
                        elif name in ("wrapped_u", "wrapped_v"):
                            self.assertGreater(sum(center[i] * normal[i] for i in (0, 1)), 0)
                        elif name == "pole_fans":
                            self.assertGreater(sum(center[i] * normal[i] for i in range(3)), 0)
                    if volume is not None:
                        if name == "torus":
                            self.assertGreater(mesh["signed_volume"], 0)
                        else:
                            self.assertAlmostEqual(mesh["signed_volume"], volume)
                    doc.save(out / (name + ".mesh"))
                with Client(binary, reference=True) as client:
                    doc = PolygonDocument(client)
                    doc.load(out / (name + ".mesh"))
                    reopened = doc.inspect()
                    self.assertEqual(reopened["document_id"], before["document_id"])
                    self.assertEqual(reopened["mesh"], before["mesh"])
                    # Exact degeneracy and duplicate coordinates are not welded or repaired.
                    invalid = sampled_surface(lambda u, v: (u, 0, 0), u_count=2, v_count=2)
                    with self.assertRaises(KernelError):
                        doc.build(invalid)
                    # Ordinary conversion guards remain native and strict.
                    with self.assertRaises(KernelError):
                        doc.build(sampled_surface(lambda u, v: (.1 + u, v, 0),
                                                  u_count=2, v_count=2), max_rounding_error=0)
                    after = doc.inspect()
                    self.assertEqual(after["document_id"], reopened["document_id"])
                    self.assertEqual(after["revision"], reopened["revision"])
                    self.assertEqual(after["mesh"], reopened["mesh"])
                report["cases"][name] = {"vertices": mesh["vertices"], "faces": mesh["faces"],
                                        "boundary_edges": boundary_edges,
                                        "signed_volume": mesh["signed_volume"], "native_reopen": True}
        # Existing IndexedMesh still preserves authored quads, with no triangulation.
        with Client(binary, reference=True) as client:
            doc = PolygonDocument(client)
            doc.build(IndexedMesh([(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)],
                                  [(0, 1, 2, 3)]))
            mesh = doc.inspect()["mesh"]
            self.assertEqual(mesh["faces"], 1)
            self.assertEqual(len(mesh["face_details"][0]["vertices"]), 4)
            doc.transform_bounds((1, 0, 0), (1, 1, 0), count=2, offset=(.5, 0, 0))
            self.assertEqual(doc.inspect()["mesh"]["bounds"]["max"], [1.5, 1, 0])
        report["existing_quad_and_local_edit"] = True
        (out / "summary.json").write_text(json.dumps(report, indent=2) + "\n")
        print("Surface SDK native results:", out)


if __name__ == "__main__":
    unittest.main()
