"""Typed roundtrip comparison checks; no compiler or engine required."""
from copy import deepcopy
import struct
import unittest

from review_attribute_quality import assert_polymesh_f32_exact


def mesh():
    return {'vertices': {'1': [0.7082153, 0., 0.], '2': [1., 0., 0.], '3': [0., 1., 0.]},
            'faces': {'4': {'vertices': [1, 2, 3], 'corner_uvs': [[0.7082153, 0.]] * 3,
                            'material': 0}},
            'edges': {'5': {'vertices': [1, 2], 'seam': True, 'crease': 0.7082153}},
            'game_attributes': {'uv1': {'4': [[0.7082153, 0.]] * 3},
                                'colors': {'4': [[0.7082153, 0., 0., 1.]] * 3}},
            'next_id': 6}


class TypedRoundtrip(unittest.TestCase):
    def test_same_f32_different_decimal_spelling(self):
        source = mesh()
        loaded = deepcopy(source)
        expanded = struct.unpack('>f', struct.pack('>f', 0.7082153))[0]
        self.assertNotEqual(expanded, 0.7082153)
        loaded['vertices']['1'][0] = expanded
        loaded['faces']['4']['corner_uvs'][0][0] = expanded
        loaded['edges']['5']['crease'] = expanded
        loaded['game_attributes']['uv1']['4'][0][0] = expanded
        loaded['game_attributes']['colors']['4'][0][0] = expanded
        result = assert_polymesh_f32_exact(source, loaded)
        self.assertTrue(result['passed'])
        self.assertEqual(result['f32_scalars'], 34)

    def test_one_ulp_change_rejected_in_each_declared_domain(self):
        bits = struct.unpack('>I', struct.pack('>f', 0.7082153))[0]
        changed = struct.unpack('>f', struct.pack('>I', bits+1))[0]
        paths = [('vertices', '1', 0), ('faces', '4', 'corner_uvs', 0, 0),
                 ('edges', '5', 'crease'), ('game_attributes', 'uv1', '4', 0, 0),
                 ('game_attributes', 'colors', '4', 0, 0)]
        for path in paths:
            with self.subTest(path=path):
                source = mesh()
                loaded = deepcopy(source)
                parent = loaded
                for part in path[:-1]:
                    parent = parent[part]
                parent[path[-1]] = changed
                with self.assertRaises(AssertionError):
                    assert_polymesh_f32_exact(source, loaded)

    def test_id_change_rejected(self):
        source = mesh()
        loaded = deepcopy(source)
        loaded['faces']['4']['vertices'][0] = 2**53+1
        with self.assertRaises(AssertionError):
            assert_polymesh_f32_exact(source, loaded)
        loaded['faces']['4']['vertices'][0] = 1.0
        with self.assertRaises(AssertionError):
            assert_polymesh_f32_exact(source, loaded)

    def test_shape_change_rejected(self):
        source = mesh()
        loaded = deepcopy(source)
        loaded['game_attributes']['colors']['4'][0] = [0., 0., 0.]
        with self.assertRaises(ValueError):
            assert_polymesh_f32_exact(source, loaded)


if __name__ == '__main__':
    unittest.main()
