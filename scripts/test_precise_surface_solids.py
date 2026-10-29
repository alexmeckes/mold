"""Calibrate the independent export reader and preserve original canopy inputs."""
import json
import struct
import tempfile
import unittest
from pathlib import Path

from connected_surface_canopy import recipe
from verify_precise_surface_solids import audit_oriented_triangles, glb_points, source_program


class PreciseSurfaceSolidsTests(unittest.TestCase):
    def test_source_keeps_original_controls_and_all_other_steps(self):
        for changed in (False, True):
            spec = recipe(changed)
            source = source_program(spec)
            self.assertEqual(source['parameters'], spec['program']['parameters'])
            self.assertEqual({step['name']: step for step in source['steps']},
                             {step['name']: step for step in spec['program']['steps']
                              if step['name'] not in ('roof', 'roof_stage')})
            names = [step['name'] for step in source['steps']]
            self.assertLess(names.index('gutter_stage'), names.index('roof_sheet'))
            self.assertLess(names.index('unrelated_stage'), names.index('roof_sheet'))
            self.assertEqual(len(spec['program']['steps']) - len(source['steps']), 2)

    def test_decode_actual_float_buffer_offsets_and_nested_node_transforms(self):
        document = dict(asset=dict(version='2.0'), scene=0, scenes=[dict(nodes=[0])],
            nodes=[dict(matrix=[1, 0, 0, 0, 0, 0, -1, 0, 0, 1, 0, 0, 0, 0, 0, 1],
                        children=[1]),
                   dict(translation=[8, 4, 2], scale=[2, 2, 2], children=[2]),
                   dict(mesh=0, translation=[1, 0, 0])],
            meshes=[dict(primitives=[dict(attributes=dict(POSITION=0))])],
            buffers=[dict(byteLength=52)],
            bufferViews=[dict(buffer=0, byteOffset=4, byteLength=48, byteStride=16)],
            accessors=[dict(bufferView=0, byteOffset=4, componentType=5126, count=3, type='VEC3')])
        encoded = json.dumps(document).encode()
        encoded += b' ' * (-len(encoded) % 4)
        binary = b'\x00' * 4 + (b'\x00' * 4 + struct.pack('<fff', 0.25, 0.5, -0.75)) * 3
        data = struct.pack('<III', 0x46546C67, 2, 28 + len(encoded) + len(binary))
        data += struct.pack('<II', len(encoded), 0x4E4F534A) + encoded
        data += struct.pack('<II', len(binary), 0x004E4942) + binary
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / 'calibration.glb'
            path.write_bytes(data)
            self.assertEqual(glb_points(path), [[10.5, 5.0, 0.5]] * 3)
            path.write_bytes(data[:-1])
            with self.assertRaises(AssertionError):
                glb_points(path)


    def test_oriented_triangle_audit_rejects_point_cloud_equivalent_corruption(self):
        points = {'1': [0., 0., 0.], '2': [1., 0., 0.],
                  '3': [1., 1., 0.], '4': [0., 1., 0.]}
        mesh = dict(vertices=points, faces={'5': dict(vertices=[1, 2, 3, 4],
                                                     quad_diagonal='zero_two')})
        a, b, c, d = [points[str(i)] for i in range(1, 5)]
        self.assertTrue(audit_oriented_triangles([(a, b, c), (a, c, d)], mesh, [0, 0, 0])
                        ['oriented_triangle_multiset_passed'])
        # Cyclic rotations and primitive reordering preserve oriented connectivity.
        audit_oriented_triangles([(c, d, a), (b, c, a)], mesh, [0, 0, 0])
        for triangles in ([(a, c, b), (a, c, d)],  # one reversed winding
                          [(a, b, d), (b, c, d)],  # changed diagonal, same vertices
                          [(a, b, c), (a, c, d), (a, b, c)],  # duplicate
                          [(a, b, c)]):  # missing
            with self.subTest(triangles=triangles), self.assertRaises(AssertionError):
                audit_oriented_triangles(triangles, mesh, [0, 0, 0])
        mesh['faces']['5']['quad_diagonal'] = 'one_three'
        audit_oriented_triangles([(a, b, d), (b, c, d)], mesh, [0, 0, 0])
        with self.assertRaises(AssertionError):
            audit_oriented_triangles([(a, b, c), (a, c, d)], mesh, [0, 0, 0])


if __name__ == '__main__':
    unittest.main()
