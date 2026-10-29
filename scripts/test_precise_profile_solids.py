"""Calibrate frozen precise profile controls, dimensions and output identity."""
import copy
import json
import unittest
from unittest.mock import patch
from pathlib import Path

from verify_precise_profile_solids import (
    CHANGED_STATIONS, FIXTURES, KINDS, TOLERANCE, edit_command, feature_command,
    export_correspondence, export_gate, frozen_fixtures, oracle_args, parameters, profile_source, solid_outputs,
)
from verify_profile_solid_construction import expected_points, gate, integral
from test_profile_solid_construction import draft_mesh
from test_precise_feature_stack import quad, renumber


def triangle_draft():
    """Independent fixed cap tiling; no production planner or face-count gate."""
    mesh = draft_mesh()
    original = mesh['faces']
    triangles = [(0,1,9),(0,9,6),(1,2,8),(1,8,9),(2,3,8),
                 (8,3,7),(3,4,7),(4,5,7),(5,0,6),(5,6,7)]
    faces = {}
    def add(ids, uv):
        faces[str(len(faces))] = dict(vertices=list(ids),corner_uvs=uv,material=3)
    for triangle in triangles:
        for offset, indices in [(0,list(reversed(triangle))), (10,list(triangle))]:
            ids = [i+offset for i in indices]
            add(ids,[mesh['vertices'][str(i)][:2] for i in ids])
    for face in list(original.values())[2:]:
        ids = face['vertices']
        for indices in ((0,1,2),(0,2,3)):
            add([ids[i] for i in indices],[face['corner_uvs'][i] for i in indices])
    pairs = {tuple(sorted((a,b))) for face in faces.values()
             for a,b in zip(face['vertices'],face['vertices'][1:]+face['vertices'][:1])}
    mesh.update(faces=faces, edges={str(i):dict(vertices=list(pair)) for i,pair in enumerate(sorted(pairs))},
                game_attributes=dict(colors={k:[[.25,.5,.75,1.]]*3 for k in faces},
                                     uv1={k:face['corner_uvs'] for k,face in faces.items()}))
    return mesh


class PreciseProfileSolidTests(unittest.TestCase):
    def test_frozen_oracle_accepts_different_cap_faces_and_detects_faults(self):
        mesh = triangle_draft()
        report = gate(mesh,'draft')
        self.assertEqual(report['signed_volume'],348.375)
        self.assertEqual(report['euler_characteristic'],0)
        for mutation in ('winding','duplicate','position','material','uv'):
            bad=copy.deepcopy(mesh)
            if mutation == 'winding':
                bad['faces']['0']['vertices'].reverse()
            elif mutation == 'duplicate':
                bad['faces']['999']=copy.deepcopy(bad['faces']['0'])
            elif mutation == 'position':
                bad['vertices']['0'][0] += 1e-5
            elif mutation == 'material':
                bad['faces']['0']['material']=4
            else:
                bad['faces']['0']['corner_uvs']=[[0.,0.]]*3
            with self.subTest(mutation=mutation),self.assertRaises(AssertionError):
                gate(bad,'draft')

    def test_export_correspondence_rejects_winding_missing_and_duplicate_triangles(self):
        mesh=triangle_draft()
        triangles=[[mesh['vertices'][str(v)] for v in f['vertices']] for f in mesh['faces'].values()]
        self.assertTrue(export_correspondence(triangles,mesh)['oriented_triangle_multiset_passed'])
        for mutation in ('reverse','missing','duplicate'):
            bad=copy.deepcopy(triangles)
            if mutation == 'reverse':
                bad[0].reverse()
            elif mutation == 'missing':
                bad.pop()
            else:
                bad.append(bad[0])
            with self.subTest(mutation=mutation),self.assertRaises(AssertionError):
                export_correspondence(bad,mesh)

    def test_export_keeps_position_gate_and_reports_volume_separately(self):
        mesh=triangle_draft()
        for i in range(10,20):
            mesh['vertices'][str(i)][2] += 1e-7
        triangles=[[mesh['vertices'][str(v)] for v in f['vertices']] for f in mesh['faces'].values()]
        with patch('verify_precise_profile_solids.glb_triangles',return_value=triangles):
            report=export_gate(Path('unused.glb'),'draft')
        self.assertTrue(report['position_gate_passed'])
        self.assertFalse(report['volume_gate_passed'])
        self.assertTrue(report['exported_volume_is_diagnostic'])
        triangles[0][0]=[99.,99.,99.]
        with patch('verify_precise_profile_solids.glb_triangles',return_value=triangles),self.assertRaises(AssertionError):
            export_gate(Path('unused.glb'),'draft')

    def test_original_manifests_and_coordinates_are_unchanged(self):
        manifests = frozen_fixtures()
        self.assertEqual(set(manifests), {'manifest.json', 'controls-manifest.json'})
        source = profile_source()
        fixture = json.loads((FIXTURES / 'enclosure-controls.json').read_text())
        action = fixture['program']['steps'][0]['action']
        self.assertEqual(source['outer'], action['outer']['points'])
        self.assertEqual(source['holes'], [dict(name=h['name'],points=h['shape']['points']) for h in action['holes']])
        self.assertEqual(len(source['colors']), 10)
        self.assertTrue(source['uv1'])
        self.assertEqual(TOLERANCE, 2e-6)

    def test_combined_edit_changes_only_three_original_controls(self):
        old = parameters('hollow-controls')
        changed = parameters('hollow-controls', True)
        expected = copy.deepcopy(old)
        expected['wall'] = .625
        expected['stations'][1]['offset'] = .25
        expected['stations'][-1]['height'] = 4.
        self.assertEqual(changed, expected)
        self.assertEqual([(s['height'],s['offset']) for s in changed['stations']], CHANGED_STATIONS)
        args = oracle_args('hollow-controls', True)
        volume = integral(args['stations']) - integral([(z,d-args['wall']) for z,d in args['stations']], .5)
        self.assertEqual(volume, 171.6875)
        points = expected_points('hollow-controls', **args)
        self.assertIn([.625-.5/12, .625-.5/12, .5], points)
        self.assertEqual(len(points), 80)

    def test_all_cases_keep_source_immutable_and_replace_complete_same_kind_params(self):
        for kind in KINDS:
            feature = feature_command(kind)['action']['features'][0]
            self.assertNotIn('target', feature)
            self.assertEqual(feature['operation']['profile'], profile_source())
            self.assertEqual(feature['operation']['params'], parameters(kind))
            edit = edit_command(kind, True)['action']
            self.assertEqual(edit, dict(action='edit_profile_solid',name='solid',params=parameters(kind,True)))
            self.assertEqual(edit['params']['kind'], feature['operation']['params']['kind'])
            self.assertEqual(edit_command(kind, False)['action']['params'], feature['operation']['params'])

    def test_named_outputs_allow_new_ids_and_reject_membership_role_kind_damage(self):
        mesh = quad()
        outputs = {'solid.faces': dict(entities=[dict(kind='face',id=5)]),
                   'solid.vertices.bottom': dict(entities=[dict(kind='vertex',id=1)])}
        changed = renumber(mesh)
        moved = copy.deepcopy(outputs)
        for selection in moved.values():
            for entity in selection['entities']:
                entity['id'] += 1000
        self.assertEqual(solid_outputs(mesh, outputs),solid_outputs(changed,moved))
        for mutation in ('member','name','kind','duplicate'):
            bad = copy.deepcopy(outputs)
            if mutation == 'member':
                bad['solid.vertices.bottom']['entities'][0]['id'] = 2
            elif mutation == 'name':
                bad['solid.vertices.other'] = bad.pop('solid.vertices.bottom')
            elif mutation == 'kind':
                bad['solid.vertices.bottom']['entities'] = [dict(kind='edge',id=6)]
            else:
                bad['solid.vertices.bottom']['entities'] *= 2
            self.assertNotEqual(solid_outputs(mesh,outputs), solid_outputs(mesh,bad))
        bad=copy.deepcopy(outputs)
        bad['solid.faces']['entities'] *= 2
        with self.assertRaises(AssertionError):
            solid_outputs(mesh,bad)


if __name__ == '__main__':
    unittest.main()
