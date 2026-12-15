"""Drawing compilation preserves the explicit cap policy and geometric target."""
import copy
from pathlib import Path
import sys
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mesh import compile_drawing, dimension_policy_from_spec, describe_drawing


def drawing():
    return dict(kind='plane_capped_profile', outer=[[0, 0], [2, 0], [2, 1], [0, 1]],
                lower=[0, 0, 0], upper=[1, 0, 0], tolerance=1e-6,
                volume_tolerance=1e-6, max_triangles=32)


class CapPolicyTests(unittest.TestCase):
    def test_explicit_quality_retained_without_altering_target(self):
        spec = drawing()
        baseline = dimension_policy_from_spec(spec)
        spec['cap_triangulation'] = 'quality_ears_v1'
        before = copy.deepcopy(spec)
        action = compile_drawing(spec).program()['steps'][0]['action']
        self.assertEqual(action['params']['cap_triangulation'], 'quality_ears_v1')
        self.assertEqual(dimension_policy_from_spec(spec), baseline)
        self.assertEqual(spec, before)

    def test_omitted_and_explicit_legacy_compile_identically(self):
        spec = drawing()
        baseline = compile_drawing(spec).program()
        spec['cap_triangulation'] = 'legacy_first_ear'
        self.assertEqual(compile_drawing(spec).program(), baseline)
        self.assertNotIn('cap_triangulation', baseline['steps'][0]['action']['params'])

    def test_invalid_policy_rejected_before_execution(self):
        for value in (None, True, 1, {}, 'quality', 'QUALITY_EARS_V1'):
            with self.subTest(value=value), self.assertRaises(ValueError):
                compile_drawing(dict(drawing(), cap_triangulation=value))

    def test_discovery_mentions_quality_policy(self):
        self.assertIn('quality_ears_v1', str(describe_drawing('plane_capped_profile')))


if __name__ == '__main__':
    unittest.main()
