"""Explicit XY stations, closed grid orientation, editable heights and delivery."""
from pathlib import Path
import sys
import tempfile
import unittest
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "sdk/python"))
from mesh import (Parameter, Program, build_indexed_solid, cage_policy,
                  height_grid_solid, move_indexed_region)


class HeightGridTests(unittest.TestCase):
    def test_axis_and_height_guards(self):
        for x, y, heights, bottom in [
            ([1, 0], [0, 1], [[1, 2], [2, 3]], 0),
            ([0, 1], [1, 1], [[1, 2], [2, 3]], 0),
            ([0, 1], [0, 1], [[1, 2]], 0),
            ([0, 1], [0, 1], [[1, 2], [2, 0]], 0),
            ([0, 1], [0, 1], [[1, 2], [2, Parameter("h", 1, 0, 2)]], 0),
        ]:
            with self.subTest(x=x, y=y, heights=heights), self.assertRaises(ValueError):
                height_grid_solid(x, y, heights, bottom=bottom)
        ref = Parameter("h", 1, .5, 2).ref(scale=-1, offset=3)
        action = height_grid_solid([0, .5], [0, 1], [[1, 1], [ref, ref]], bottom=0)
        program = Program().add("body", action).program()
        self.assertEqual(program["parameters"]["h"], {"value": 1, "min": .5, "max": 2})
        self.assertEqual(program["steps"][0]["action"]["params"]["positions"][-1][2],
                         {"parameter": "h", "scale": -1, "offset": 3})

    def test_diagonals_and_orientation(self):
        for mode, corners in [("southwest_northeast", [[4, 5, 7], [4, 7, 6]]),
                              ("southeast_northwest", [[4, 5, 6], [5, 7, 6]])]:
            params = height_grid_solid([0, 1], [0, 2], [[1, 1], [1, 2]],
                                       bottom=-1, diagonal=mode)["params"]
            self.assertEqual([params["faces"][i] for i in params["face_groups"]["top"]], corners)
            cage_policy(params["positions"], params["faces"], tolerance=1e-10, max_triangles=12)
        params = height_grid_solid([0, 1], [0, 2], [[1, 1], [1, 2]], bottom=-1)["params"]
        with self.assertRaisesRegex(ValueError, 'nonplanar'):
            cage_policy(params["positions"], params["faces"], tolerance=1e-10, max_triangles=12)

    def test_literal_grid_delivery_and_named_row_edit(self):
        binary = ROOT/"target/release/mesh-cli"
        if not binary.is_file():
            self.skipTest("existing release CLI required")
        x, y = [0, .2, .8], [0, .4, .5]
        params = height_grid_solid(x, y, [[.3]*3, [.6]*3, [.4]*3], bottom=0)["params"]
        with tempfile.TemporaryDirectory(dir=ROOT/"artifacts/local") as tmp:
            options = dict(binary=binary, reference=True, tolerance=1e-6)
            original = build_indexed_solid(**params, max_triangles=80, out=Path(tmp)/"initial", **options)
            moved = move_indexed_region(original["paths"]["native"], step="body", group="top",
                                        where={"y": .4}, count=3, axis="z", delta=.125,
                                        out=Path(tmp)/"revised", **options)
            self.assertTrue(moved["verification"]["submitted_export_from_second_fresh_process"])
            self.assertEqual(moved["target_domain"]["original_local_indices"], [12, 13, 14])
            self.assertEqual(moved["document_id"], original["document_id"])


if __name__ == "__main__":
    unittest.main()
