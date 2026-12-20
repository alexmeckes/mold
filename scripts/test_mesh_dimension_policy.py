"""Independent dimension policy arithmetic and composition tests (CPU Python)."""
from fractions import Fraction as F
from pathlib import Path
import sys
import unittest
sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'sdk/python'))
from mesh import simple_prism_policy, rectangular_profile_policy


class DimensionPolicyTests(unittest.TestCase):
    def prism(self, outline, **kw):
        return simple_prism_policy(outline, .5, tolerance=1e-6,
                                   volume_tolerance=1e-9, max_triangles=100, **kw)

    def test_concave_signs_frames(self):
        loop = [(0,0),(2,0),(1,1),(2,2),(0,2)]
        for plane in ('xy','xz','yz'):
            for points in (loop, list(reversed(loop))):
                p = self.prism(points, plane=plane, origin=(3,4,5))
                c = p['checks']
                self.assertEqual((c['components'], c['boundary_loop_count'], c['euler_characteristic']), (1,0,2))
                self.assertLessEqual(c['volume']['min'], 1.5)
                self.assertGreaterEqual(c['volume']['max'], 1.5)
                self.assertEqual(p['export_checks']['panels']['tolerance'], 1e-6)

    def test_interval_is_within_requested_error(self):
        from mold._legacy.mesh_dimension_policy import _volume_interval
        center, tol = F(1,3), 1e-12
        interval = _volume_interval(center, tol)
        self.assertLessEqual(F(interval['min']), center)
        self.assertGreaterEqual(F(interval['max']), center)
        self.assertGreaterEqual(F(interval['min']), center-F(tol))
        self.assertLessEqual(F(interval['max']), center+F(tol))
        with self.assertRaises(ValueError):
            _volume_interval(center, 0)
        self.assertEqual(_volume_interval(F(2), 0), {'min': 2., 'max': 2.})

    def test_profile_holes_and_samples(self):
        outer = {'min': [0,0], 'max': [10,10]}
        holes = [{'min': [2,2], 'max': [4,4]}]
        for axis in 'XYZ':
            p = rectangular_profile_policy(outer, holes, axis=axis, interval=[-2,3],
                tolerance=1e-6, volume_tolerance=0, max_triangles=300)
            self.assertEqual(p['checks']['volume'], {'min': 480., 'max': 480.})
            self.assertEqual(p['checks']['euler_characteristic'], 0)
            self.assertFalse(p['checks']['samples']['hole_0_axial_miss']['hit'])
            self.assertIn('extruded_profile', p['export_checks'])
        p = rectangular_profile_policy(outer, holes, axis='Z', interval=[-2,3],
            tolerance=2, volume_tolerance=0, max_triangles=300)
        self.assertEqual(p['checks']['samples'], {})

    def test_dispatcher(self):
        from mold._legacy.mesh_dimension_policy import dimension_policy_from_spec
        spec = dict(kind='simple_prism', outline=[[0,0],[1,0],[0,1]],
                    height=2, tolerance=0, volume_tolerance=0, max_triangles=8)
        self.assertEqual(dimension_policy_from_spec(spec)['checks']['volume'],
                         {'min': 1., 'max': 1.})
        for bad in ({**spec, 'extra': 1}, {**spec, 'kind': 'other'},
                    {k:v for k,v in spec.items() if k != 'height'}):
            with self.assertRaises(ValueError):
                dimension_policy_from_spec(bad)

    def test_named_hole_width_and_guards(self):
        from mold._legacy.mesh_dimension_policy import dimension_policy_from_spec
        target = dict(kind="rectangular_profile", dimensions={"width": .5}, axis="Z",
            interval=[0,1], outer={"min":[-2,-2],"max":[2,2]},
            holes=[{"min":[{"parameter":"width","scale":-.5,"offset":1},-.5],
                    "max":[{"parameter":"width","scale":.5,"offset":1},.5]}],
            tolerance=0, volume_tolerance=0, max_triangles=100)
        compiled = dimension_policy_from_spec(target, target_values={"width": 1})
        self.assertEqual(compiled["checks"]["volume"], {"min":15., "max":15.})
        self.assertEqual(dimension_policy_from_spec(target)["checks"]["volume"]["min"], 15.5)
        for spec, overrides in ((target, {"Width":1}), ({**target,"dimensions":{"other":1}}, None),
                ({**target,"dimensions":{"width":.5,"typo":1}}, None),
                ({**target,"tolerance":{"parameter":"width"}}, None),
                (target, {"width":2**53+1})):
            with self.assertRaises(ValueError):
                dimension_policy_from_spec(spec, target_values=overrides)

    def test_rejections(self):
        for args in ({'volume_tolerance': -1}, {'max_triangles': True}):
            opts = dict(tolerance=0, volume_tolerance=0, max_triangles=10)
            opts.update(args)
            with self.assertRaises(ValueError):
                simple_prism_policy([(0,0),(1,0),(0,1)], 1, **opts)
        with self.assertRaises(ValueError):
            self.prism([(0,0),(1,1),(0,1),(1,0)])


if __name__ == '__main__':
    unittest.main()
