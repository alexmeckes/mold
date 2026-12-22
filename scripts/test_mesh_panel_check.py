"""Focused standard-library tests for independent panel correspondence."""
import sys
from pathlib import Path
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
from mold._legacy.mesh_panel_check import check_panels, simple_prism_checks


class PanelTests(unittest.TestCase):
    def test_prism_native_concave_frames_and_winding(self):
        from mesh import extrude, Plane
        from mold._legacy.mesh_solid import SolidDocument
        from mold._legacy.mesh_kernel import Client
        root = Path(__file__).resolve().parents[1]
        binary = root / 'target/release/mesh-cli'
        if not binary.is_file():
            self.skipTest('existing release CLI required')
        local = root / 'artifacts/local'
        local.mkdir(exist_ok=True)
        out = Path(tempfile.mkdtemp(prefix='prism-check-', dir=local))
        outline = [(0,0),(2,0),(1,1),(2,2),(0,2)]
        origin = (3,4,5)
        for plane in ('xy', 'xz', 'yz'):
            for reverse in (False, True):
                loop = list(reversed(outline)) if reverse else outline
                spec = simple_prism_checks(loop, .5, plane=plane, origin=origin, tolerance=1e-6)['panels']
                path = out / f'{plane}-{reverse}.obj'
                with Client(binary, reference=True) as client:
                    client.describe_operation('extrude_profile')
                    doc = SolidDocument(client)
                    doc.build(extrude(loop, .5, plane=getattr(Plane, plane)(origin)))
                    doc.export_obj(path)
                self.assertTrue(check_panels(path, **spec)['ok'])
                axis, sign = {'xy': (2,1), 'xz': (1,-1), 'yz': (0,1)}[plane]
                self.assertEqual(spec['vertices'][len(loop)][axis], origin[axis]+sign*.5)
        # The helper is directly consumable by staged delivery, including a
        # separately authored metre target for a millimetre source program.
        from mesh import build
        target = simple_prism_checks(outline, .5, plane='xz', tolerance=1e-6)
        millimetres = [(u*1000, v*1000) for u,v in outline]
        report = build(extrude(millimetres, 500, plane=Plane.xz()),
                       binary=binary, out=out/'delivery', reference=True,
                       metres_per_model_unit=.001, export_checks=target)
        self.assertTrue(report['export_checks']['panels']['ok'])

    def test_prism_target_guards(self):
        loop = [(0,0),(2,0),(1,1),(2,2),(0,2)]
        spec = simple_prism_checks(loop, 1, tolerance=0)
        self.assertEqual(len(spec['panels']['faces']), 7)
        self.assertEqual(loop, [(0,0),(2,0),(1,1),(2,2),(0,2)])
        for kw in ({'height': 0}, {'height': -1}, {'height': True},
                   {'plane': 'bad'}, {'origin': (0,0)}, {'tolerance': -1},
                   {'origin': (1e30,1e30,1e30)}, {'height': 10**1000}):
            args = {'height': 1, 'tolerance': 0} | kw
            with self.subTest(kw=kw), self.assertRaises(ValueError):
                simple_prism_checks(loop, **args)
        for invalid in (loop+[loop[0]], [(0,0),(2,2),(0,2),(2,0)],
                        [(0,0),(1,0),(2,0),(0,2)], [(0,0)]*65):
            with self.assertRaises(ValueError):
                simple_prism_checks(invalid, 1, tolerance=0)

    def audit(self, vertices, faces, triangles, actual=None, tolerance=0):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/'mesh.obj'
            path.write_text(''.join('v '+' '.join(map(str,p))+'\n' for p in (actual or vertices)) +
                            ''.join('f '+' '.join(str(i+1) for i in t)+'\n' for t in triangles))
            return check_panels(path, vertices, faces, tolerance=tolerance)

    def test_quad_alternate_diagonals(self):
        v = [(0,0,0),(2,0,0),(2,2,0),(0,2,0)]
        for ts in [[(0,1,2),(0,2,3)],[(0,1,3),(1,2,3)]]:
            self.assertTrue(self.audit(v,[[0,1,2,3]],ts)['ok'])

    def test_concave(self):
        v = [(0,0,0),(2,0,0),(1,1,0),(2,2,0),(0,2,0)]
        self.assertTrue(self.audit(v,[list(range(5))],[(0,1,2),(0,2,4),(2,3,4)])['ok'])
        self.assertFalse(self.audit(v,[list(range(5))],[(0,1,2),(0,2,3),(0,3,4)])['ok'])

    def test_bad_triangles(self):
        v = [(0,0,0),(2,0,0),(2,2,0),(0,2,0)]
        for ts in [[(0,2,1),(0,2,3)],[(0,1,2)],[(0,1,2),(0,1,2)],[(0,1,2),(1,2,3)]]:
            self.assertFalse(self.audit(v,[[0,1,2,3]],ts)['ok'])

    def test_bad_cages(self):
        for v in [[(0,0,0),(2,2,0),(0,2,0),(2,0,0)],
                  [(0,0,0),(1,0,0),(2,0,0),(0,2,0)],
                  [(0,0,0),(2,0,0),(2,2,1),(0,2,0)]]:
            with self.assertRaises(ValueError):
                self.audit(v,[[0,1,2,3]],[(0,1,2),(0,2,3)])

    def test_correspondence(self):
        v = [(0,0,0),(2,0,0),(2,2,0),(0,2,0)]
        ts = [(0,1,2),(0,2,3)]
        self.assertFalse(self.audit(v,[[0,1,2,3]],ts,tolerance=3)['ok'])
        self.assertFalse(self.audit(v,[[0,1,2,3]],ts,actual=v+[(4,4,4)])['ok'])
        self.assertFalse(self.audit(v,[[0,1,2,3]],ts,actual=[v[0],v[0],v[2],v[3]])['ok'])
        perturbed = [(0.001,0,0),*v[1:]]
        self.assertTrue(self.audit(v,[[0,1,2,3]],ts,actual=perturbed,tolerance=.002)['ok'])
        self.assertFalse(self.audit(v,[[0,1,2,3]],ts,actual=perturbed,tolerance=.0001)['ok'])

    def test_limits_and_settings(self):
        v = [(0,0,0),(1,0,0),(0,1,0)]
        for tolerance in [-1, float('nan'), float('inf'), True, 10**1000]:
            with self.assertRaises(ValueError):
                self.audit(v,[[0,1,2]],[(0,1,2)],tolerance=tolerance)
        with self.assertRaises(ValueError):
            self.audit([(10**1000,0,0),*v[1:]],[[0,1,2]],[(0,1,2)])
        with self.assertRaises(ValueError):
            self.audit(v,[[0,1,2]]*257,[(0,1,2)])
        self.assertFalse(self.audit(v,[[0,1,2]],[(0,1,2)]*2049)['ok'])

    def test_ambiguous_faces(self):
        v = [(0,0,0),(1,0,0),(0,1,0)]
        self.assertFalse(self.audit(v,[[0,1,2],[0,2,1]],[(0,1,2)])['ok'])

if __name__ == '__main__':
    unittest.main()
