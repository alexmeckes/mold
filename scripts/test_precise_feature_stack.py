"""Calibrate persistent-canopy source, correspondence and atomicity checks."""
import copy
import unittest
from pathlib import Path

from connected_surface_canopy import recipe
from verify_precise_feature_stack import (
    canonical_mesh, canonical_outputs, feature_command, published_unchanged,
    mesh_bits, request_sequence, thickness_command, thickness_spec,
)
from verify_precise_surface_solids import source_program


def quad():
    return dict(vertices={'1': [0., 0., 0.], '2': [1., 0., 0.],
                          '3': [1., 1., 0.], '4': [0., 1., 0.]},
        faces={'5': dict(vertices=[1, 2, 3, 4], corner_uvs=[[0, 0], [1, 0], [1, 1], [0, 1]],
                        material=7, shading='smooth', quad_diagonal='zero_two')},
        edges={str(6 + i): dict(vertices=[a, b], crease=0.25)
               for i, (a, b) in enumerate([(1, 2), (2, 3), (3, 4), (4, 1)])},
        game_attributes=dict(colors={'5': [[1, 0, 0, 1], [0, 1, 0, 1], [0, 0, 1, 1], [1, 1, 0, 1]]},
                             uv1={'5': [[0, .1], [.2, .3], [.4, .5], [.6, .7]]}), next_id=10)


def renumber(mesh):
    result = copy.deepcopy(mesh)
    mapping = {str(i): i + 1000 for i in range(1, 10)}
    result['vertices'] = {str(mapping[key]): value for key, value in mesh['vertices'].items()}
    result['faces'] = {str(mapping[key]): dict(value, vertices=[mapping[str(v)] for v in value['vertices']])
                       for key, value in mesh['faces'].items()}
    result['edges'] = {str(mapping[key]): dict(value, vertices=[mapping[str(v)] for v in value['vertices']])
                       for key, value in mesh['edges'].items()}
    result['game_attributes'] = {channel: {str(mapping[key]): value for key, value in values.items()}
                                 for channel, values in mesh['game_attributes'].items()}
    result['next_id'] = 2000
    return result


class PreciseFeatureStackTests(unittest.TestCase):
    def test_thickness_cycle_keeps_original_source_and_all_other_controls_frozen(self):
        original = recipe(False)
        for thickness in (0.1, 0.12, 0.1):
            spec = thickness_spec(thickness)
            self.assertEqual(spec['program'], original['program'])
            self.assertEqual(spec['assembly'], original['assembly'])
            self.assertEqual(spec['materials'], original['materials'])
            self.assertEqual({key: value for key, value in spec['controls'].items() if key != 'roof_thickness'},
                             {key: value for key, value in original['controls'].items() if key != 'roof_thickness'})
            self.assertEqual(spec['controls']['roof_thickness'], thickness)
            self.assertEqual(source_program(spec), source_program(original))
        self.assertNotEqual(thickness_spec(0.12)['controls'], recipe(True)['controls'])

    def test_downstream_placement_is_retained_as_dependency_not_reapplied_edit(self):
        command = feature_command()
        features = command['action']['features']
        self.assertEqual([feature['name'] for feature in features], ['roof', 'roof_stage'])
        self.assertEqual(features[0]['operation'], dict(operation='quad_shell', thickness=0.1, placement='inward'))
        self.assertEqual(features[0]['target']['min_count'], 24)
        self.assertEqual(features[0]['target']['max_count'], 24)
        self.assertEqual(features[1]['target']['source'], dict(kind='output', step='roof', role='faces'))
        self.assertEqual(features[1]['target']['min_count'], 68)
        self.assertEqual(features[1]['target']['max_count'], 68)
        for thickness in (.1, .12, .1):
            self.assertEqual(thickness_command(thickness), dict(command='precise_feature_stack',
                action=dict(action='edit_shell', name='roof', thickness=thickness)))

    def test_exact_correspondence_allows_new_ids_and_cyclic_corners(self):
        original = quad()
        changed = renumber(original)
        self.assertEqual(canonical_mesh(original), canonical_mesh(changed))
        face = changed['faces']['1005']
        for name in ('vertices', 'corner_uvs'):
            face[name] = face[name][1:] + face[name][:1]
        face['quad_diagonal'] = 'one_three'
        for values in changed['game_attributes'].values():
            values['1005'] = values['1005'][1:] + values['1005'][:1]
        self.assertEqual(canonical_mesh(original), canonical_mesh(changed))

    def test_correspondence_rejects_winding_diagonal_fields_and_accumulated_placement(self):
        expected = canonical_mesh(quad())
        mutations = []
        mesh = quad()
        mesh['faces']['5']['vertices'].reverse()
        mutations.append(mesh)
        mesh = quad()
        mesh['faces']['5']['quad_diagonal'] = 'one_three'
        mutations.append(mesh)
        mesh = quad()
        mesh['faces']['5']['material'] += 1
        mutations.append(mesh)
        mesh = quad()
        mesh['faces']['5']['shading'] = 'flat'
        mutations.append(mesh)
        mesh = quad()
        mesh['faces']['5']['corner_uvs'][0][0] = 0.5
        mutations.append(mesh)
        for channel in ('colors', 'uv1'):
            mesh = quad()
            mesh['game_attributes'][channel]['5'][0][0] += .01
            mutations.append(mesh)
        mesh = quad()
        mesh['edges']['6']['crease'] += .1
        mutations.append(mesh)
        mesh = quad()
        for point in mesh['vertices'].values():
            point[0] += 16  # A feature incorrectly staged a second time.
        mutations.append(mesh)
        mesh = quad()
        mesh['vertices']['1'][0] += 1e-15  # Exact cycle check does not round f64.
        mutations.append(mesh)
        for index, mesh in enumerate(mutations):
            with self.subTest(mutation=index):
                self.assertNotEqual(expected, canonical_mesh(mesh))
        mesh = quad()
        mesh['faces']['10'] = copy.deepcopy(mesh['faces']['5'])
        self.assertNotEqual(expected, canonical_mesh(mesh), 'duplicate polygons must not disappear')

    def test_output_correspondence_preserves_names_kinds_counts_and_membership(self):
        mesh = quad()
        selection = dict(entities=[dict(kind='face', id=5)])
        outputs = {'roof.faces': selection, 'roof_stage.faces': copy.deepcopy(selection),
                   'roof.vertices.front': dict(entities=[dict(kind='vertex', id=1)])}
        moved = renumber(mesh)
        new_outputs = copy.deepcopy(outputs)
        for selection in new_outputs.values():
            for entity in selection['entities']:
                entity['id'] += 1000
        expected = canonical_outputs(mesh, outputs)
        self.assertEqual(expected, canonical_outputs(moved, new_outputs))
        for mutation in ('membership', 'count', 'role', 'kind'):
            bad = copy.deepcopy(outputs)
            if mutation == 'membership':
                bad['roof.vertices.front']['entities'][0]['id'] = 2
            elif mutation == 'count':
                bad['roof.faces']['entities'] *= 2
            elif mutation == 'role':
                bad['roof.vertices.other'] = bad.pop('roof.vertices.front')
            else:
                bad['roof.vertices.front']['entities'] = [dict(kind='edge', id=6)]
            with self.subTest(mutation=mutation):
                self.assertNotEqual(expected, canonical_outputs(mesh, bad))

    def test_unknown_attributes_and_ambiguous_coordinates_do_not_silently_pass(self):
        for modification in ('channel', 'owner', 'coordinates'):
            mesh = quad()
            if modification == 'channel':
                mesh['game_attributes']['skin'] = {}
            elif modification == 'owner':
                mesh['game_attributes']['colors']['999'] = [[1, 1, 1, 1]]
            else:
                mesh['vertices']['2'] = mesh['vertices']['1'][:]
            with self.subTest(modification=modification), self.assertRaises(AssertionError):
                canonical_mesh(mesh)

    def test_f32_decimal_spelling_normalizes_but_f64_bits_and_signed_zero_remain_exact(self):
        native, response = quad(), quad()
        native['faces']['5']['corner_uvs'][0][0] = 0.1
        response['faces']['5']['corner_uvs'][0][0] = 0.10000000149011612
        self.assertEqual(mesh_bits(native), mesh_bits(response))
        self.assertEqual(canonical_mesh(native), canonical_mesh(response))
        response['vertices']['1'][0] = -0.0
        self.assertNotEqual(mesh_bits(native), mesh_bits(response))
        self.assertNotEqual(canonical_mesh(native), canonical_mesh(response))
        response = copy.deepcopy(native)
        response['vertices']['1'][0] = 1e-300
        self.assertNotEqual(mesh_bits(native), mesh_bits(response))
        self.assertNotEqual(canonical_mesh(native), canonical_mesh(response))

    def test_atomicity_allows_reserved_ids_and_rejects_any_published_mutation(self):
        before = dict(next_id=10, revision=2, content=dict(mesh=quad(), features=['roof']))
        after = copy.deepcopy(before)
        after['next_id'] = 20
        published_unchanged(before, after)
        for modification in ('allocator_regression', 'mesh', 'features', 'revision'):
            after = copy.deepcopy(before)
            if modification == 'allocator_regression':
                after['next_id'] = 9
            elif modification == 'mesh':
                after['content']['mesh']['vertices']['1'][0] += 1e-15
            elif modification == 'features':
                after['content']['features'].append('bad')
            else:
                after['revision'] += 1
            with self.subTest(modification=modification), self.assertRaises(AssertionError):
                published_unchanged(before, after)

    def test_paired_requests_normalize_only_session_paths_and_private_tokens(self):
        first = [dict(request=dict(command='precise_save', path='/tmp/cpu/a.json')),
                 dict(request=dict(command='precise_commit', token='precise:cpu:0:1')),
                 dict(request=dict(command='precise_commit', token='precise:cpu:0:2'))]
        second = copy.deepcopy(first)
        second[0]['request']['path'] = '/tmp/gpu/a.json'
        second[1]['request']['token'] = 'precise:gpu:0:10'
        second[2]['request']['token'] = 'precise:gpu:0:11'
        expected = request_sequence(first, Path('/tmp/cpu'))
        self.assertEqual(expected, request_sequence(second, Path('/tmp/gpu')))
        second[2]['request']['token'] = second[1]['request']['token']
        self.assertNotEqual(expected, request_sequence(second, Path('/tmp/gpu')))
        second[1]['request']['expected_revision'] = 99
        self.assertNotEqual(expected, request_sequence(second, Path('/tmp/gpu')))


if __name__ == '__main__':
    unittest.main()
