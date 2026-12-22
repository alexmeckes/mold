"""Independent solid-policy tests; native integrations explicitly use CPU reference."""
from pathlib import Path
import sys
import tempfile
import unittest
sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'sdk/python'))
from mold._legacy.mesh_solid_policy import box_union_policy, faceted_sections_policy
from mold._legacy.mesh_panel_check import check_panels


class SolidPolicyTests(unittest.TestCase):
    def options(self):
        return dict(tolerance=1e-5, volume_tolerance=1e-4, max_triangles=200)

    def test_box_union_void_and_components(self):
        boxes = []
        for axis in range(3):
            for interval in ([0,1],[2,3]):
                lo,hi = [0,0,0],[3,3,3]
                lo[axis],hi[axis] = interval
                boxes.append({'min': lo, 'max': hi})
        p = box_union_policy(boxes, **self.options())
        self.assertEqual(p['checks']['components'], 2)
        self.assertEqual(p['checks']['euler_characteristic'], 4)
        self.assertLessEqual(p['checks']['volume']['min'], 26)
        self.assertGreaterEqual(p['checks']['volume']['max'], 26)
        self.assertFalse(p['export_checks']['box_union']['grid_panels'])
        separate = [{'min':[0,0,0], 'max':[1,1,1]},
                    {'min':[2,0,0], 'max':[3,1,1]}]
        p = box_union_policy(separate, grid_panels=True, **self.options())
        self.assertEqual(p['checks']['components'], 2)
        self.assertEqual(p['checks']['euler_characteristic'], 4)

    def test_box_union_tunnel(self):
        boxes = [{'min':[0,0,0], 'max':[1,3,1]},
                 {'min':[2,0,0], 'max':[3,3,1]},
                 {'min':[0,0,0], 'max':[3,1,1]},
                 {'min':[0,2,0], 'max':[3,3,1]}]
        p = box_union_policy(boxes, **self.options())
        self.assertEqual(p['checks']['components'], 1)
        self.assertEqual(p['checks']['euler_characteristic'], 0)
        self.assertLessEqual(p['checks']['volume']['min'], 8)
        self.assertGreaterEqual(p['checks']['volume']['max'], 8)

    def test_nonmanifold_boxes_reject(self):
        for lo in ([1,1,0], [1,1,1]):
            with self.assertRaises(ValueError):
                box_union_policy([{'min':[0,0,0], 'max':[1,1,1]},
                    {'min':lo, 'max':[x+1 for x in lo]}], **self.options())

    def test_section_bounds_and_domain(self):
        sections = [{'station':-1, 'radius':1},
                    {'station':2, 'radius':2, 'center':[.25,.5]},
                    {'station':3, 'radius':.5}]
        for plane,axis in [('xy',2),('xz',1),('yz',0)]:
            p = faceted_sections_policy(sections, sides=8, plane=plane, **self.options())
            self.assertEqual(p['checks']['components'],1)
            self.assertEqual(p['checks']['euler_characteristic'],2)
            self.assertEqual(len(p['export_checks']['panels']['vertices']),24)
            self.assertEqual(p['checks']['bounds']['min'][axis], -3 if plane=='xz' else -1)
        for bad in ([], sections[::-1], [{'station':0,'radius':0},{'station':1,'radius':1}]):
            with self.assertRaises(ValueError):
                faceted_sections_policy(bad, sides=8, **self.options())
        with self.assertRaises(ValueError):
            faceted_sections_policy(sections*12, sides=64, **self.options())

    def test_native_loft_accepts_and_wrong_facets_reject(self):
        from mesh import parallel_loft, RegularPolygon, build
        root = Path(__file__).resolve().parents[1]
        binary = root/'target/release/mesh-cli'
        if not binary.is_file():
            self.skipTest('existing release CLI required')
        sections = [{'station':0,'radius':1},
                    {'station':1,'radius':1.5,'center':[.25,0]},
                    {'station':2,'radius':.75,'center':[.1,.2]}]
        program = parallel_loft([(s['station'], RegularPolygon(s['radius'], sides=8,
                                  center=s.get('center',(0,0)))) for s in sections])
        policy = faceted_sections_policy(sections, sides=8, **self.options())
        local = root/'artifacts/local'
        local.mkdir(exist_ok=True)
        out = Path(tempfile.mkdtemp(prefix='solid-policy-', dir=local))
        result = build(program, binary=binary, out=out/'accepted', reference=True, **policy)
        self.assertTrue(result['ok'])
        wrong = faceted_sections_policy(sections, sides=7, **self.options())
        with self.assertRaises(ValueError):
            build(program, binary=binary, out=out/'wrong', reference=True, **wrong)


if __name__ == '__main__':
    unittest.main()
