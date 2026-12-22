"""Bounded indexed authoring checks; optionally exercise an existing native CLI."""
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mold._legacy.mesh_author import build, revise
from mold._legacy.mesh_indexed import Parameter, Program, indexed_surface, ring_solid
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import ProgramDocument, output_target


def rings(height=1):
    return [[(0,0,0), (2,0,0), (2,1,0), (0,1,0)],
            [(0,0,height), (2,0,height), (2,1,height), (0,1,height)]]


class IndexedTests(unittest.TestCase):
    def test_preserves_scalar_and_snapshot(self):
        height = Parameter("height", 1, .5, 2)
        rows = rings(height.ref(scale=1.25, offset=-.125))
        action = ring_solid(rows, side_triangles=True)
        rows[0][0] = (9,9,9)
        program = Program().add("body", action).program()
        params = program["steps"][0]["action"]["params"]
        self.assertEqual(params["positions"][0], [0,0,0])
        self.assertEqual(params["positions"][4][2],
                         {"parameter": "height", "scale": 1.25, "offset": -.125})
        self.assertEqual(program["parameters"]["height"], {"value": 1, "min": .5, "max": 2})
        self.assertEqual(params["faces"][-2:], [[3,2,1,0], [4,5,6,7]])
        self.assertEqual(params["vertex_groups"]["row_1"], [4,5,6,7])
        self.assertEqual(params["face_groups"], {"side": list(range(8)), "start_cap": [8], "end_cap": [9]})

    def test_affine_guards_are_authored_without_python_evaluation(self):
        guard = Parameter("guard", 1, -2, 3)
        action = indexed_surface(rings()[0], [[0,1,2,3]],
                                 coordinate_bound=guard.ref(scale=-2, offset=1),
                                 max_rounding_error={"parameter": "guard", "scale": .01})
        encoded = Program().add("sheet", action).program()["steps"][0]["action"]["params"]
        self.assertEqual(encoded["coordinate_bound"],
                         {"parameter": "guard", "scale": -2, "offset": 1})
        self.assertEqual(encoded["max_rounding_error"], {"parameter": "guard", "scale": .01})

    def test_ring_topology_and_fixed_orientation(self):
        for triangles in (True, False):
            params = ring_solid(rings(), side_triangles=triangles)["params"]
            directed = {}
            for face in params["faces"]:
                for a,b in zip(face, face[1:]+face[:1]):
                    directed[(a,b)] = directed.get((a,b), 0) + 1
            self.assertTrue(all(n == 1 and directed.get((b,a)) == 1 for (a,b), n in directed.items()))
            self.assertEqual(8-len(directed)//2+len(params["faces"]), 2)
            self.assertEqual(params["faces"][0], [0,1,5] if triangles else [0,1,5,4])
        open_action = ring_solid(rings(), side_triangles=True, cap_start=False, cap_end=False)
        self.assertEqual(set(open_action["params"]["face_groups"]), {"side"})

    def test_concave_cap_is_retained_as_polygon(self):
        row = [(0,0,0), (2,0,0), (1,1,0), (2,2,0), (0,2,0)]
        params = ring_solid([row, [(x,y,1) for x,y,z in row]], side_triangles=True)["params"]
        self.assertEqual(params["faces"][-1], [5,6,7,8,9])
        self.assertEqual(len(params["faces"]), 12)

    def test_malformed_and_bounds(self):
        for kwargs in ({"coordinate_bound": -1}, {"max_rounding_error": -.1},
                       {"coordinate_bound": float("inf")}, {"material": True},
                       {"face_groups": {"bad.name": [0]}}, {"vertex_groups": {"row": [0,0]}},
                       {"face_groups": {"side": [999]}}):
            with self.subTest(kwargs=kwargs), self.assertRaises(ValueError):
                indexed_surface(rings()[0], [[0,1,2,3]], **kwargs)
        for point in ((2**53+1,0,0), (True,0,0), ("height*2",0,0), ({"parameter": "x", "scale": float("nan")},0,0)):
            with self.subTest(point=point), self.assertRaises(ValueError):
                indexed_surface([point,(1,0,0),(0,1,0)], [[0,1,2]])
        for rows in ([], [rings()[0]], [rings()[0], rings()[0][:3]], rings()*33):
            with self.subTest(rows=len(rows)), self.assertRaises(ValueError):
                ring_solid(rows, side_triangles=True)
        with self.assertRaises(TypeError):
            ring_solid(rings())
        with self.assertRaises(ValueError):
            indexed_surface([(0,0,0)]*16385, [[0,1,2]])
        with self.assertRaises(ValueError):
            indexed_surface([(0,0,0)]*65, [list(range(65))])


@unittest.skipUnless(os.environ.get("MESH_TEST_BINARY"), "Set MESH_TEST_BINARY to an indexed_surface CLI; no Rust build is performed")
class NativeIndexedTests(unittest.TestCase):
    def test_native_negative_affine_guard_rejects_atomically(self):
        binary = Path(os.environ["MESH_TEST_BINARY"]).resolve()
        guard = Parameter("guard", 1, -2, 3)
        program = Program().add("sheet", indexed_surface(rings()[0], [[0,1,2,3]],
                                  coordinate_bound=guard.ref(scale=-2, offset=1)))
        with Client(binary, reference=True) as c:
            doc = ProgramDocument(c)
            before = doc.inspect()
            with self.assertRaises(RuntimeError):
                doc.build(program)
            self.assertEqual(doc.inspect(), before)

    def test_build_revise_full_history_and_atomic_rejection(self):
        binary = Path(os.environ["MESH_TEST_BINARY"]).resolve()
        checks = {"components": 1, "euler_characteristic": 2, "boundary_loop_count": 0,
                  "volume": {"outward": True}}
        (ROOT / "artifacts/local").mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts/local") as d:
            root = Path(d)
            height = Parameter("height", 1, .5, 2)
            program = Program().add("body", ring_solid(rings(height), side_triangles=True))
            first = build(program, binary=binary, out=root/"first", reference=True, verify=True, checks=checks)
            second = revise(first["paths"]["native"], {"height": 1.5}, binary=binary,
                            out=root/"second", reference=True, verify=True, checks=checks)
            self.assertAlmostEqual(first["mesh"]["signed_volume"], 2)
            self.assertAlmostEqual(second["mesh"]["signed_volume"], 3)
            with Client(binary, reference=True) as c:
                doc = ProgramDocument(c)
                doc.load(second["paths"]["native"])
                before = doc.inspect()
                with self.assertRaises(RuntimeError):
                    doc.set_parameters(height=3)
                self.assertEqual(doc.inspect(), before)
                target = output_target("body", "vertices.group_row_1", "vertex", count=4)
                c.resolve_target(target)
                c.resolve_target(output_target("body", "group_start_cap", "face", count=1))
                self.assertEqual(before["program"]["parameters"]["height"]["value"], 1.5)
            concave = [(0,0,0), (2,0,0), (1,1,0), (2,2,0), (0,2,0)]
            program = Program().add("body", ring_solid(
                [concave, [(x,y,1) for x,y,z in concave]], side_triangles=True))
            result = build(program, binary=binary, out=root/"concave", reference=True, verify=True, checks=checks)
            self.assertAlmostEqual(result["mesh"]["signed_volume"], 3)


if __name__ == "__main__":
    unittest.main()
