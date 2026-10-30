"""Calibrate independent solid-detail oracles with manually authored topology."""
import copy
import unittest

from verify_precise_solid_detailing import (
    CHECKPOINT_BUDGET, TOLERANCE, base_volume, boss_target_domains, detail_points, edit_commands, edits,
    contains_xy, geometry_gate, provenance_gate, ring, roles_gate, source_profile, specs_for, volume_delta,
)
from verify_precise_profile_solids import frozen_fixtures, parameters, profile_source
from verify_profile_solid_construction import rings


def authored_pad_mesh():
    """Fixed rectangular annulus/prism/frustum, independent of kernel triangulation."""
    spec=specs_for('triangle-pad')[0]
    points=[[x,y,z] for z in (0.,4.) for x,y in ((0.,0.),(10.,0.),(10.,10.),(0.,10.))]
    points+=detail_points(spec)
    polygons=[[3,2,1,0]]
    for i in range(4):
        j=(i+1)%4
        polygons += [[i,j,4+j,4+i], [4+i,4+j,8+j,8+i],
                     [8+i,8+j,12+j,12+i], [12+i,12+j,16+j,16+i]]
    polygons += [[16,17,18],[16,18,19]]
    faces={str(i):dict(vertices=p,corner_uvs=([[0.,0.],[1.,0.],[1.,1.],[0.,1.]] if len(p)==4 else [[0.,0.],[1.,0.],[0.,1.]]),
                       material=3,shading='flat') for i,p in enumerate(polygons)}
    pairs={tuple(sorted((a,b))) for p in polygons for a,b in zip(p,p[1:]+p[:1])}
    return dict(vertices={str(i):p for i,p in enumerate(points)}, faces=faces,
        edges={str(i):dict(vertices=list(pair),seam=True,crease=0.) for i,pair in enumerate(sorted(pairs))},
        game_attributes=dict(colors={k:[[.25,.5,.75,1.]]*len(f['vertices']) for k,f in faces.items()},
                             uv1={k:f['corner_uvs'] for k,f in faces.items()}))


class PreciseSolidDetailingTests(unittest.TestCase):
    def test_independent_pad_geometry_and_corruption_detection(self):
        mesh=authored_pad_mesh()
        specs=specs_for('triangle-pad')
        report=geometry_gate(mesh,'triangle-pad',specs)
        self.assertAlmostEqual(report['signed_volume'],400.+3.-4.*.125**2+4.*.125**3/3)
        for mutation in ('position','winding','missing','duplicate','material','color','uv','crease'):
            bad=copy.deepcopy(mesh)
            if mutation=='position':
                bad['vertices']['16'][2]+=1e-4
            elif mutation=='winding':
                bad['faces']['0']['vertices'].reverse()
            elif mutation=='missing':
                bad['faces'].pop('0')
            elif mutation=='duplicate':
                bad['faces']['999']=copy.deepcopy(bad['faces']['0'])
            elif mutation=='material':
                bad['faces']['0']['material']=1
            elif mutation=='color':
                bad['game_attributes']['colors']['0'][0]=[1.,0.,0.,1.]
            elif mutation=='uv':
                bad['faces']['0']['corner_uvs']=[[0.,0.]]*4
            else:
                bad['edges']['0']['crease']=.5
            with self.subTest(mutation=mutation),self.assertRaises(AssertionError):
                geometry_gate(bad,'triangle-pad',specs)

    def test_named_output_oracle_detects_role_damage_with_unchanged_geometry(self):
        mesh=authored_pad_mesh()
        def selection(kind,ids):
            return dict(entities=[dict(kind=kind,id=i) for i in ids])
        outputs={'solid.faces':selection('face',[0,1,5,9,13]),
                 'detail.surface':selection('face',[2,6,10,14]),
                 'detail.walls':selection('face',[3,7,11,15]),
                 'detail.chamfer':selection('face',[4,8,12,16]),
                 'detail.top':selection('face',[17,18]),
                 'detail.faces':selection('face',[i for i in range(19) if i not in (0,1,5,9,13)]),
                 'detail.vertices.opening':selection('vertex',range(8,12)),
                 'detail.vertices.terminal':selection('vertex',range(16,20))}
        for role in ('exit_surface','floor'):
            outputs['detail.'+role]=selection('face',[])
        for role,vertices in [('opening',list(range(8,12))),('terminal',list(range(16,20)))]:
            pairs={frozenset(pair) for pair in zip(vertices,vertices[1:]+vertices[:1])}
            outputs['detail.edges.'+role]=selection('edge',[
                int(key) for key,edge in mesh['edges'].items() if frozenset(edge['vertices']) in pairs])
        roles_gate(mesh,outputs,specs_for('triangle-pad'))
        for mutation in ('terminal','cap','coverage','wall_count','wall_duplicate','wall_chamfer_swap','edge_loop','entity_kind'):
            bad=copy.deepcopy(outputs)
            if mutation=='terminal':
                bad['detail.vertices.terminal']=bad['detail.vertices.opening']
            elif mutation=='cap':
                bad['detail.top']=selection('face',[2,6])
            elif mutation=='coverage':
                bad['solid.faces']['entities'].pop(0)
            elif mutation=='wall_count':
                bad['detail.walls']['entities'].pop()
            elif mutation=='wall_duplicate':
                bad['detail.walls']['entities'][0]=bad['detail.walls']['entities'][1]
            elif mutation=='wall_chamfer_swap':
                bad['detail.walls'],bad['detail.chamfer']=bad['detail.chamfer'],bad['detail.walls']
            elif mutation=='edge_loop':
                bad['detail.edges.opening']=bad['detail.edges.terminal']
            else:
                bad['detail.top']['entities'][0]['kind']='vertex'
            with self.subTest(mutation=mutation),self.assertRaises(AssertionError):
                roles_gate(mesh,bad,specs_for('triangle-pad'))

    def test_original_source_and_frozen_tolerances_are_retained(self):
        self.assertEqual(TOLERANCE,2e-6)
        frozen_fixtures()
        source,params=source_profile('enclosure')
        expected=profile_source()
        expected['detail_roles']=True
        self.assertEqual(source,expected)
        self.assertEqual(params,parameters('hollow-controls'))
        self.assertEqual(base_volume('enclosure',True),171.6875)
        self.assertEqual(base_volume('enclosure'),134.84375)

    def test_fixed_boss_footprints_stay_inside_same_original_floor_triangles(self):
        bosses=specs_for('enclosure')[2:]
        for changed in (False,True):
            wall=.625 if changed else .5
            draft=.25 if changed else .375
            outer,hole=rings(draft/6-wall,.5)
            # Frozen original cap triangles from authored supporting-line intersections.
            triangles=[[outer[5],outer[0],hole[0]],[outer[1],outer[2],outer[3]]]
            for boss,triangle in zip(bosses,triangles):
                self.assertTrue(all(contains_xy(triangle,p) for p in ring(boss,changed=changed)))

    def test_rectangle_frustum_integral_has_physical_units_and_expected_sign(self):
        spec=specs_for('triangle-pad')[0]
        spec.update(width=2.,length=3.,amount=1.,chamfer=.25)
        self.assertAlmostEqual(volume_delta(spec),6.-5.*.25**2+4*.25**3/3)
        spec['kind']='pocket'
        self.assertAlmostEqual(volume_delta(spec),-(6.+5.*.25**2+4*.25**3/3))
        spec['kind']='through'
        self.assertAlmostEqual(volume_delta(spec),-(6.+5.*.25**2+4*.25**3/3))

    def test_runtime_boss_targets_reject_reassigned_source_triangle_roles(self):
        specs=specs_for('enclosure')
        specs[2]['role']='floor.triangle_1'
        specs[3]['role']='floor.triangle_0'
        for changed in (False,True):
            outer,hole=rings((.25 if changed else .375)/6-(.625 if changed else .5),.5)
            points=[outer[5],outer[0],hole[0],outer[1],outer[2],outer[3]]
            preview=dict(mesh=dict(vertices={str(i):p for i,p in enumerate(points)},faces={
                'a':dict(vertices=[0,1,2]),'b':dict(vertices=[3,4,5])}),outputs={
                'solid.floor.triangle_1':dict(entities=[dict(kind='face',id='a')]),
                'solid.floor.triangle_0':dict(entities=[dict(kind='face',id='b')])})
            boss_target_domains(preview,specs,changed)
            bad=copy.deepcopy(preview)
            bad['outputs']['solid.floor.triangle_1']=bad['outputs']['solid.floor.triangle_0']
            with self.subTest(changed=changed),self.assertRaises(AssertionError):
                boss_target_domains(bad,specs,changed)

    def test_profile_edit_preserves_source_targets_and_returns_exact_authored_profile(self):
        specs=specs_for('enclosure')
        commands=edits('enclosure',specs,True)
        self.assertEqual(commands[0]['action']['params'],parameters('hollow-controls',True))
        for spec,command in zip(specs,commands[1:]):
            self.assertNotEqual(command['action']['profile']['points'],ring(spec))
            self.assertEqual(command['action']['profile']['points'],ring(spec,changed=True))
            self.assertNotIn('target',command['action'])
        returned=edits('enclosure',specs,False)
        for spec,command in zip(specs,returned[1:]):
            self.assertEqual(command['action']['profile']['points'],ring(spec))

    def test_batch_changes_only_the_envelope_and_retains_the_checkpoint_budget(self):
        specs=specs_for('enclosure')
        self.assertEqual(CHECKPOINT_BUDGET,64*1024*1024)
        for changed in (False,True):
            commands=edit_commands('enclosure',specs,changed)
            self.assertEqual(len(commands),1)
            self.assertEqual(commands[0],dict(command='precise_feature_stack',action=dict(
                action='edit_batch',edits=[c['action'] for c in edits('enclosure',specs,changed)])))
            self.assertEqual(len(commands[0]['action']['edits']),6)
        primitive=specs_for('triangle-pad')
        self.assertEqual(edit_commands('triangle-pad',primitive,True),edits('triangle-pad',primitive,True))

    def test_export_volume_is_diagnostic_but_position_gate_stays_frozen(self):
        mesh=authored_pad_mesh()
        for i in (16,17,18,19):
            mesh['vertices'][str(i)][2]+=1e-6
        report=geometry_gate(mesh,'triangle-pad',specs_for('triangle-pad'),export=True)
        self.assertTrue(report['position_gate_passed'])
        self.assertFalse(report['volume_gate_passed'])
        self.assertTrue(report['exported_volume_is_diagnostic'])
        mesh['vertices']['16'][2]+=1e-4
        with self.assertRaises(AssertionError):
            geometry_gate(mesh,'triangle-pad',specs_for('triangle-pad'),export=True)

    def test_each_parameter_command_has_a_complete_ordered_executor_provenance_chain(self):
        specs=specs_for('enclosure')
        chain=['$base','solid','rim']+[s['name'] for s in specs]
        count=len(edits('enclosure',specs,True))
        receipt=dict(backend='actual-gpu',provenance=[dict(program_step=name,backend='actual-gpu')
                     for name in chain*count])
        provenance_gate(receipt,'enclosure',specs,count,'actual-gpu')
        batched=copy.deepcopy(receipt)
        batched['provenance']=batched['provenance'][:len(chain)]
        provenance_gate(batched,'enclosure',specs,len(edit_commands('enclosure',specs,True)),'actual-gpu')
        for mutation in ('collapsed','missing_reset','wrong_executor','wrong_reset_executor','wrong_order'):
            bad=copy.deepcopy(receipt)
            if mutation=='collapsed':
                bad['provenance']=bad['provenance'][:len(chain)]
            elif mutation=='missing_reset':
                bad['provenance'].pop(len(chain))
            elif mutation=='wrong_executor':
                bad['provenance'][-1]['backend']='explicit-reference'
            elif mutation=='wrong_reset_executor':
                bad['provenance'][len(chain)]['backend']='explicit-reference'
            else:
                bad['provenance'][1],bad['provenance'][2]=bad['provenance'][2],bad['provenance'][1]
            with self.subTest(mutation=mutation),self.assertRaises(AssertionError):
                provenance_gate(bad,'enclosure',specs,count,'actual-gpu')


if __name__=='__main__':
    unittest.main()
