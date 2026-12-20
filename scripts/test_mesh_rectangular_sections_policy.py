"""Independent rectangle-station volume, precision and complete panel audit."""
from copy import deepcopy
from fractions import Fraction as F
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'sdk/python'))
from mold._legacy.mesh_dimension_policy import dimension_policy_from_spec, retained_dimension_policy
from mold._legacy.mesh_panel_check import check_panels
from mold._legacy.mesh_solid_policy import _signed_volume


def example():
    return dict(kind='rectangular_sections', axis='Z', sections=[
        {'station': -1, 'min': [0, 0], 'max': [2, 3]},
        {'station': 2, 'min': [1, -1], 'max': [5, 4]},
        {'station': 4, 'min': [-1, 0], 'max': [1, 3]}],
        tolerance=1e-6, volume_tolerance=1e-6, max_triangles=100)


class RectangularSectionsPolicyTests(unittest.TestCase):
    def test_independent_integral_world_frames_and_topology(self):
        # widths/heights interpolate from 2x3 to 4x5 then back to 2x3:
        # integral area is 37/3 on either interval; total volume is 185/3.
        for axis in 'XYZ':
            result = dimension_policy_from_spec({**example(), 'axis': axis})
            checks, cage = result['checks'], result['export_checks']['panels']
            self.assertEqual((checks['components'], checks['boundary_loop_count'],
                              checks['euler_characteristic']), (1, 0, 2))
            from mold._legacy.mesh_measure import _specification
            _specification(checks)
            self.assertGreater(checks['volume']['min'], 0)
            self.assertEqual((len(cage['vertices']), len(cage['faces'])), (12, 10))
            interval = checks['volume']
            center = F(185, 3)
            self.assertLessEqual(F(interval['min']), center)
            self.assertGreaterEqual(F(interval['max']), center)
            self.assertGreaterEqual(F(interval['min']), center-F(1e-6))
            self.assertLessEqual(F(interval['max']), center+F(1e-6))
            self.assertEqual(_signed_volume(cage['vertices'], cage['faces']), center)
            d = 'XYZ'.index(axis)
            uv = [i for i in range(3) if i != d]
            self.assertEqual({tuple(p[i] for i in uv) for p in cage['vertices'][:4]},
                             {(0, 0), (2, 0), (2, 3), (0, 3)})
            self.assertEqual({p[d] for p in cage['vertices'][:4]}, {-1})

    def test_named_affine_target_and_equal_revision_guards(self):
        spec = example()
        spec['dimensions'] = {'span': 2}
        spec['sections'][1]['max'][0] = {'parameter': 'span', 'scale': 2, 'offset': 1}
        spec['sections'][2]['station'] = {'parameter': 'span', 'offset': 2}
        retained, result = retained_dimension_policy(spec, target_values={'span': 3})
        self.assertEqual(retained['sections'], spec['sections'])
        self.assertEqual(retained['dimensions'], {'span': 3})
        self.assertEqual(spec['dimensions'], {'span': 2})
        self.assertEqual(result['checks']['bounds']['max'], [7, 4, 5])
        for value in (-3, 0, 2**53+1):
            for candidate, override in ((spec, {'span': value}),
                                         ({**spec, 'dimensions': {'span': value}}, None)):
                with self.subTest(value=value), self.assertRaises(ValueError):
                    dimension_policy_from_spec(candidate, target_values=override)

    def test_invalid_fields_rows_and_precision(self):
        fields = [dict(axis='y'), dict(axis=True), dict(sections=[]),
                  dict(sections=example()['sections']*11), dict(tolerance=True),
                  dict(coordinate_bound=0), dict(max_rounding_error=-1),
                  dict(coordinate_bound=1), dict(max_triangles=19),
                  dict(volume_tolerance=0), dict(holes=[])]
        for change in fields:
            with self.subTest(change=change), self.assertRaises(ValueError):
                dimension_policy_from_spec({**example(), **change})
        for key, value in [('station', True), ('station', 2), ('min', [0, 0, 0]),
                           ('max', [0, 3]), ('max', [2, float('inf')]),
                           ('extra', 1)]:
            spec = example()
            spec['sections'][0][key] = value
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                dimension_policy_from_spec(spec)
        for coordinate, message in ((1e-50, 'rounding'), (1.1, 'rounding')):
            spec = example()
            spec['max_rounding_error'] = 0
            spec['sections'][0]['min'][0] = coordinate
            with self.assertRaisesRegex(ValueError, message):
                dimension_policy_from_spec(spec)
        spec = example()
        spec['sections'][0]['max'][0] = 1+1e-8
        spec['sections'][0]['min'][0] = 1
        with self.assertRaisesRegex(ValueError, 'collapses'):
            dimension_policy_from_spec(spec)
        spec = example()
        spec['sections'][0]['station'] = 2-1e-8
        with self.assertRaisesRegex(ValueError, 'collapses increasing'):
            dimension_policy_from_spec(spec)

    def test_precision_volume_envelope_is_independent(self):
        spec = dict(kind='rectangular_sections', axis='Z', sections=[
            {'station': 0, 'min': [0, 0], 'max': [1.1, 1]},
            {'station': 1, 'min': [0, 0], 'max': [1.1, 1]}],
            tolerance=1e-6, volume_tolerance=0, max_triangles=12)
        with self.assertRaisesRegex(ValueError, 'volume_tolerance'):
            dimension_policy_from_spec(spec)
        result = dimension_policy_from_spec({**spec, 'volume_tolerance': 1e-6})
        self.assertEqual(result['export_checks']['panels']['vertices'][1][0], 1.1)
        exact = dimension_policy_from_spec({**spec, 'sections': [
            {'station': 0, 'min': [0, 0], 'max': [1, 1]},
            {'station': 1, 'min': [0, 0], 'max': [1, 1]}]})
        self.assertEqual(exact['checks']['volume'], {'min': 1., 'max': 1.})

    def test_export_full_coverage_both_diagonals_and_defects(self):
        for axis in 'XYZ':
            cage = dimension_policy_from_spec({**example(), 'axis': axis})['export_checks']['panels']
            vertices = cage['vertices']
            def audit(points, triangles):
                with tempfile.TemporaryDirectory() as directory:
                    path = Path(directory)/'mesh.obj'
                    path.write_text(''.join('v '+' '.join(map(str, p))+'\n' for p in points)
                                    + ''.join('f '+' '.join(str(i+1) for i in t)+'\n' for t in triangles))
                    return check_panels(path, **cage)['ok']
            for alternate in (False, True):
                triangles = []
                for a,b,c,d in cage['faces']:
                    triangles += [[a,b,d], [b,c,d]] if alternate else [[a,b,c], [a,c,d]]
                self.assertTrue(audit(vertices, triangles))
                self.assertFalse(audit(vertices, triangles[:-1]))
                self.assertFalse(audit(vertices, triangles+[triangles[-1]]))
                reversed_triangle = deepcopy(triangles)
                reversed_triangle[0].reverse()
                self.assertFalse(audit(vertices, reversed_triangle))
                for index in (0, 5, 11):
                    moved = deepcopy(vertices)
                    moved[index][0] += .01
                    self.assertFalse(audit(moved, triangles))


if __name__ == '__main__':
    unittest.main()
