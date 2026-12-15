"""Staged geometry checks on actual native builds and parameter revisions."""
import os
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
from mesh import build, revise, extrude, Rectangle, Parameter


@unittest.skipUnless(os.environ.get("MESH_TEST_BINARY"), "Set MESH_TEST_BINARY to the existing CLI")
class ExportCheckTests(unittest.TestCase):
    def test_staged_checks_use_metres_and_reject_before_publication(self):
        dims = Parameter("height", 25, 15, 40)
        shape = extrude(Rectangle((10, 20)), dims)
        with tempfile.TemporaryDirectory(dir=ROOT/'artifacts/local') as tmp:
            root = Path(tmp)
            opts = dict(binary=Path(os.environ["MESH_TEST_BINARY"]).resolve(),
                        reference=True, verify=True, metres_per_model_unit=.001)
            checks = {"panels": {"tolerance": 1e-8},
                      "landmarks": {"points": [[.005, .01, .025]], "tolerance": 1e-8}}
            first = build(shape, out=root/'first', export_checks=checks, **opts)
            self.assertEqual(first['export_checks']['panels']['counts']['faces'], 6)
            source = Path(first['paths']['native'])
            old = source.read_bytes()
            failed = root/'failed'
            with self.assertRaisesRegex(ValueError, 'landmarks'):
                revise(source, {'height': 35}, out=failed, export_checks=checks, **opts)
            self.assertFalse(failed.exists())
            self.assertEqual(source.read_bytes(), old)
            checks['landmarks']['points'] = [[.005, .01, .035]]
            edited = revise(source, {'height': 35}, out=root/'edited', export_checks=checks, **opts)
            self.assertTrue(edited['verification']['submitted_export_from_second_fresh_process'])
            self.assertTrue(edited['export_checks']['landmarks']['ok'])
            self.assertEqual(edited['export_checks']['panels']['source'], 'native_face_loops')


if __name__ == '__main__':
    unittest.main()
