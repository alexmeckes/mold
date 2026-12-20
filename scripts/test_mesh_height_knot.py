"""Guarded height knot edits on native drawings with a hidden local revision."""
import copy
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'sdk/python'))
from mesh import build_drawing, edit_height_knot
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import ProgramDocument

BINARY = Path(os.environ.get("MESH_TEST_BINARY", ROOT/'target/release/mesh-cli')).resolve()


class HeightKnotTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not BINARY.exists():
            raise unittest.SkipTest("existing release CLI required")
        with Client(BINARY, reference=True) as client:
            if "separable_height_grid" not in client.call({"command":"capabilities"}).get("modeling_primitives", {}):
                raise unittest.SkipTest("release CLI requires separable_height_grid")

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(dir=ROOT/"artifacts/local",prefix="height-knot-")
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name)
        self.options = dict(binary=BINARY,reference=True)
        self.spec = dict(kind="separable_height_grid", x=[0, .5, 2], y=[0, 1],
                         f=[-.125, .125, 0], g=[0, .25], base=1, bottom=0,
                         tolerance=1e-6, volume_tolerance=1e-5, max_triangles=32)

    def edit(self, path, out="revision", **updates):
        args=dict(axis="x", station=.5, expected=.125, value=.25)
        args.update(updates)
        return edit_height_knot(path,out=self.path/out,**self.options,**args)

    def test_local_literal_leaves_all_other_drawn_and_native_fields(self):
        self.spec["dimensions"]={"side":.25}
        self.spec["g"][1]={"parameter":"side"}
        built=build_drawing(self.spec,parameter_bounds={"side":{"min":.1,"max":.5}},
                            out=self.path/"original",**self.options)
        source=Path(built["paths"]["native"])
        before=source.read_bytes()
        expected=copy.deepcopy(self.spec);expected["f"][1]=.25
        for invalid in [dict(station=1.),dict(expected=-.125),dict(value=.125 + 1e-12),dict(axis="y",station=1,expected=.25,value=.5)]:
            with self.subTest(invalid=invalid),self.assertRaises(ValueError):
                self.edit(source,**invalid)
            self.assertFalse((self.path/"revision").exists())
        result=self.edit(source)
        self.assertEqual(result["verification"]["dimension_target"]["target"], expected)
        self.assertEqual(result["changed_field_count"],1)
        self.assertEqual(result["document_id"],built["document_id"])
        self.assertEqual(result["revision"],built["revision"]+1)
        self.assertTrue(result["verification"]["submitted_export_from_second_fresh_process"])
        self.assertEqual(hashlib.sha256(before).hexdigest(),result["edit_receipt"]["source_sha256"])
        self.assertEqual(source.read_bytes(),before)

    def test_reject_wrong_drawing_at_an_unaffected_knot(self):
        built=build_drawing(self.spec,parameter_bounds={},out=self.path/"original",**self.options)
        original=self.path/"mismatched.json"
        with Client(BINARY,reference=True) as client:
            snap=ProgramDocument(client).load(built["paths"]["native"])
            wrong=copy.deepcopy(self.spec);wrong["g"][0] = .1
            client.call(dict(command="save_with_dimension_target",path=str(original),
                             expected_revision=snap["revision"],target=wrong))
        with self.assertRaisesRegex(ValueError,"disagree"):
            self.edit(original)
        self.assertFalse((self.path/"revision").exists())


if __name__=="__main__":
    unittest.main()
