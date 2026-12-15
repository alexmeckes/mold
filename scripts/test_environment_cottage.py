"""Independent regressions for environment placement and architectural probes."""
import copy
import unittest
import json
import tempfile
from pathlib import Path

from verify_environment_cottage import fixture, opened, placed_snapshot, rotate, scene_checks, segment_hits, write_view


def panel(name='cottage_door', y=-2.2):
    return dict(positions=[[-1, y, 0], [1, y, 0], [1, y, 3], [-1, y, 3]],
                triangles=[[0, 1, 2], [0, 2, 3]],
                triangle_faces=[name + ':1', name + ':2'])


def empty():
    return dict(positions=[], triangles=[], triangle_faces=[])


class SegmentTests(unittest.TestCase):
    def test_segment_crosses_triangle_in_both_directions_and_deduplicates(self):
        mesh = panel()
        a, b = [0, -3, 1.5], [0, -1, 1.5]
        self.assertEqual(segment_hits(mesh, a, b), ['cottage_door'])
        self.assertEqual(segment_hits(mesh, b, a), ['cottage_door'])

    def test_infinite_ray_extension_is_not_a_segment_hit(self):
        for a, b in [([0, -4, 1], [0, -3, 1]),
                     ([0, -1, 1], [0, 0, 1])]:
            with self.subTest(start=a):
                self.assertEqual(segment_hits(panel(), a, b), [])

    def test_barycentric_bounds_parallel_and_zero_segments(self):
        mesh = panel()
        for a, b in [([2, -3, 1], [2, -1, 1]),
                     ([0, -3, 4], [0, -1, 4]),
                     ([0, -3, 1], [.5, -3, 1]),
                     ([0, -2.2, 1], [0, -2.2, 1])]:
            with self.subTest(start=a, end=b):
                self.assertEqual(segment_hits(mesh, a, b), [])

    def test_prefix_filters_unrelated_geometry(self):
        mesh = panel('tree_leaf')
        self.assertEqual(segment_hits(mesh, [0, -3, 1], [0, -1, 1]), [])
        self.assertEqual(segment_hits(mesh, [0, -3, 1], [0, -1, 1], 'tree_'), ['tree_leaf'])


class PlacementTests(unittest.TestCase):
    def test_placement_preserves_authored_corner_uvs_and_legacy_absence(self):
        source = dict(document='source', revision='8', backend='reference',
                      positions=[[0, 0, 0], [1, 0, 0], [0, 1, 0]],
                      triangles=[[0, 1, 2], [2, 1, 0]], triangle_faces=['9', '10'],
                      corner_normals=[[[0, 0, 1]] * 3] * 2,
                      corner_uvs=[[[0, 0], [1, 0], [0, 1]],
                                  [[4, 5], [6, 7], [8, 9]]],
                      faces=[dict(id='9', material=0), dict(id='10', material=1)],
                      edges=[[0, 1]])
        resolved = dict(parts=dict(part=dict(mesh=dict(faces=['9', '10']), pivot=[0, 0, 0])),
                        instances=[dict(name='placed', part='part', frame=dict(
                            rotation=[[0, -1, 0], [1, 0, 0], [0, 0, 1]],
                            translation=[2, 3, 4]))])
        source['viewer'] = dict(
            textures=dict(texture_0='data:image/png;base64,fixture'),
            material_properties={'0': dict(base_color_texture='texture_0', roughness=0.7)})
        original = copy.deepcopy(source)
        result = placed_snapshot(source, resolved)
        self.assertEqual(result['corner_uvs'], source['corner_uvs'])
        self.assertEqual(result['triangle_faces'], ['placed:9', 'placed:10'])
        self.assertEqual(result['positions'][1], [2, 4, 4])
        self.assertEqual(result['viewer'], source['viewer'])
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / 'assembly.html'
            write_view(path, result, {0: dict(base_color=[0.2, 0.3, 0.4, 1], metallic=0.5)})
            data = path.read_text().split('id="mesh-data">', 1)[1].split('</script>', 1)[0]
            displayed = json.loads(data)['viewer']
            self.assertEqual(displayed['textures'], source['viewer']['textures'])
            self.assertEqual(displayed['material_properties']['0'], dict(
                base_color_texture='texture_0', roughness=0.7,
                base_color=[0.2, 0.3, 0.4, 1], metallic=0.5))
        result['corner_uvs'][0][0][0] = 99
        self.assertEqual(source, original)
        del source['corner_uvs']
        del source['viewer']
        legacy = placed_snapshot(source, resolved)
        self.assertNotIn('corner_uvs', legacy)
        self.assertNotIn('viewer', legacy)

    def test_opening_changes_only_door_rotation_and_does_not_mutate_input(self):
        assembly = fixture()['assembly']
        original = copy.deepcopy(assembly)
        result = opened(assembly)
        self.assertEqual(assembly, original)
        before = next(i for i in assembly['instances'] if i['name'] == 'cottage_door')
        after = next(i for i in result['instances'] if i['name'] == 'cottage_door')
        self.assertEqual(after['placement']['frame']['translation'],
                         before['placement']['frame']['translation'])
        self.assertEqual(rotate(after['placement']['frame']['rotation'], [1, 0, 0]), [0, 1, 0])
        after['placement']['frame']['rotation'] = before['placement']['frame']['rotation']
        self.assertEqual(result, original)

    def test_fixture_names_and_part_references_are_unique_and_resolvable(self):
        spec = fixture()
        for group in [spec['program']['steps'], spec['assembly']['parts'], spec['assembly']['instances']]:
            self.assertEqual(len(group), len({item['name'] for item in group}))
        parts = {p['name']: p for p in spec['assembly']['parts']}
        self.assertTrue(all(i['part'] in parts for i in spec['assembly']['instances']))
        steps = {s['name'] for s in spec['program']['steps']}
        for part in parts.values():
            self.assertTrue(part['selection'].endswith('.faces'))
            self.assertIn(part['selection'][:-6], steps)


class SceneProbeTests(unittest.TestCase):
    # Synthetic planes exercise probe assertions without depending on retained
    # artifacts, CLI availability, or the detailed production cottage topology.
    def test_clear_open_door_passes_all_nine_door_probes(self):
        report = scene_checks(panel(), empty(), dict(parts={}, instances=[]))
        self.assertEqual(len(report['doorway_probes']), 9)
        self.assertTrue(all(p['closed_hits'] == ['cottage_door'] and not p['open_hits']
                            for p in report['doorway_probes']))

    def test_open_doorway_obstruction_is_rejected(self):
        with self.assertRaises(AssertionError):
            scene_checks(panel(), panel('cottage_lintel'), dict(parts={}, instances=[]))

    def test_missing_closed_door_is_rejected(self):
        with self.assertRaises(AssertionError):
            scene_checks(panel('cottage_wall'), empty(), dict(parts={}, instances=[]))

    def test_blocked_fence_gate_is_rejected(self):
        closed, fence = panel(), panel('setting_fence_rail', -4.6)
        offset = len(closed['positions'])
        closed['positions'].extend(fence['positions'])
        closed['triangles'].extend([[i + offset for i in t] for t in fence['triangles']])
        closed['triangle_faces'].extend(fence['triangle_faces'])
        with self.assertRaises(AssertionError):
            scene_checks(closed, empty(), dict(parts={}, instances=[]))


if __name__ == '__main__':
    unittest.main()
