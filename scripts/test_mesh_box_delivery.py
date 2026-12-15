"""Integration of physical box-union checks and guarded native revision."""
from pathlib import Path
import os
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mesh import Parameter, Program, box_solid, build, revise


def brackets(height, thickness):
    return [
        {"min": [0, 0, 0], "max": [15, 5, 30]},
        {"min": [0, 0, height], "max": [15, 12, thickness]},
    ]


@unittest.skipUnless(os.environ.get('MESH_TEST_BINARY'), 'Set MESH_TEST_BINARY for native integration')
class BoxDeliveryTests(unittest.TestCase):
    def test_native_units_guarded_edit_and_export_gate(self):
        h = Parameter("height", 10, 2, 20)
        program = Program().add("joined", box_solid(brackets(h, h.ref(offset=2))))
        opts = dict(binary=Path(os.environ["MESH_TEST_BINARY"]).resolve(),
                    reference=True, verify=True, receipt=True, metres_per_model_unit=.001)

        def policy(height):
            expected = [{"min": [x*.001 for x in b["min"]], "max": [x*.001 for x in b["max"]]}
                        for b in brackets(height, height + 2)]
            return {"box_union": {"boxes": expected, "tolerance": 1e-7, "grid_panels": True}}

        with tempfile.TemporaryDirectory(dir=ROOT / "artifacts/local") as directory:
            root = Path(directory)
            initial = build(program, out=root/"build", export_checks=policy(10), **opts)
            source = Path(initial["paths"]["native"])
            original = source.read_bytes()
            with self.assertRaisesRegex(ValueError, 'box_union'):
                revise(source, {"height": 14}, expected_parameters={"height": 10},
                       out=root/"rejected", export_checks=policy(10), **opts)
            self.assertFalse((root/"rejected").exists())
            edited = revise(source, {"height": 14}, expected_parameters={"height": 10},
                            out=root/"edit", export_checks=policy(14), **opts)
            self.assertEqual(source.read_bytes(), original)
            for result in (initial, edited):
                self.assertTrue(result["export_checks"]["box_union"]["ok"])
                self.assertTrue(result["verification"]["reproducible_export_bytes"])
            self.assertEqual(edited["edit_receipt"]["expected_parameters"], {"height": 10})


if __name__ == "__main__":
    unittest.main()
