import unittest
from localize_precise_panel_quality import localize
from verify_precise_junction_finishing import checked_commands
from prepare_precise_panel_finishing import stages
from verify_full_profile_junctions import read
from check import ROOT


class JunctionDiagnosticsTests(unittest.TestCase):
    def test_plane_localization_retains_every_sample_and_incident_face(self):
        mesh=dict(vertices={'1':[0.,0.,0.],'2':[1.,0.,0.],'3':[1.,1.,0.],'4':[0.,1.,0.]},
                  faces={'9007199254740993':dict(vertices=[1,2,3,4])})
        region=dict(x_min=0.,x_max=1.,y_min=0.,y_max=1.,nx=3,ny=3)
        result=localize(mesh,region,lambda x,y:0.)
        self.assertEqual(result['samples'],9)
        self.assertEqual(result['removed_samples'],0)
        self.assertEqual(result['height_error_max'],0.)
        self.assertEqual(result['finite_normal_variation_max_radians_per_unit'],0.)
        self.assertTrue(all(s['faces']==['9007199254740993'] for s in result['worst_height_samples']))

    def test_uncovered_sample_is_never_dropped(self):
        mesh=dict(vertices={'1':[0.,0.,0.],'2':[1.,0.,0.],'3':[0.,1.,0.]},faces={'1':dict(vertices=[1,2,3])})
        with self.assertRaisesRegex(ValueError,'no represented surface'):
            localize(mesh,dict(x_min=0.,x_max=1.,y_min=0.,y_max=1.,nx=3,ny=3),lambda x,y:0.)

    def test_original_stages_use_multidepth_rows_and_returned_control_pins(self):
        mesh=read(ROOT/'artifacts/precise-modeling-boundary/original-quality-2/reference/cage.mesh.json.gz')
        authored=stages(mesh)
        for commands in authored: checked_commands(commands)
        self.assertEqual(len(authored),1)
        rows=authored[0][-2]['operation']['params']['rows'][0]
        self.assertEqual(len(rows['spacing']),2)
        self.assertEqual(len(rows['directions']),2)
        self.assertEqual(authored[0][-1]['operation']['pins'],'joining_rows.vertices.controls')
        self.assertEqual(authored[0][-1]['target']['max_count'],40)

    def test_direct_numeric_geometry_cannot_enter_finishing_transaction(self):
        with self.assertRaisesRegex(AssertionError,'semantic target commands'):
            checked_commands([dict(command='operation',operation=dict(kind='subdivision_constrained_fair',faces=[1,2,3,4]))])

    def test_finishing_requires_count_checked_semantic_dependencies(self):
        target=dict(source=dict(kind='named',name='patch'),entity_kind='face',min_count=4,max_count=4)
        command=dict(command='apply_to_target',target=target,operation=dict(kind='subdivision_constrained_fair'))
        self.assertEqual(checked_commands([command]),[command])
        target['max_count']=5
        with self.assertRaisesRegex(AssertionError,'exact counts'): checked_commands([command])
        target.update(max_count=4,source=dict(kind='ids',ids=[1,2,3,4]))
        with self.assertRaisesRegex(AssertionError,'named/output'): checked_commands([command])

if __name__=='__main__': unittest.main()
