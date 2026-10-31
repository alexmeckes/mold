"""Engine-free negative calibrations for the frozen f64 constructor oracle."""
import copy
import math
import unittest
import json
from pathlib import Path
import tempfile
from unittest.mock import patch
import verify_precise_constructors as workflow
from verify_precise_constructors import (CASES,CHECKPOINT_BUDGET,CLIENT_RESPONSE_TIMEOUT,GAP,TOLERANCE,add,
    commands,continuity_gate,expected,features,geometry_gate,loft_volume,
    parameters,profile_rows,rail_shell_oracle,rejected_actions,row_volume,signed_area,sources,sweep_rows,
    snapshot,content_unchanged)
from verify_planar_offset_modeling import audit


def strip_mesh(rows,closed=True,caps=True):
    """Independent equal-count annulus cap strips and oriented side quads."""
    size=len(rows[0]);n=size//2 if closed else size
    polygons=[]
    for j in range(len(rows)-1):
        for begin,end in ([(0,n),(n,size)] if closed else [(0,size)]):
            for i in range(begin,end if closed else end-1):
                k=begin+(i-begin+1)%(end-begin)
                polygons.append([j*size+i,j*size+k,(j+1)*size+k,(j+1)*size+i])
    if closed and caps:
        for j,reverse in ((0,True),(len(rows)-1,False)):
            for i in range(n):
                k=(i+1)%n
                q=[j*size+i,j*size+k,j*size+size-1-k,j*size+size-1-i]
                polygons.append(q[::-1] if reverse else q)
    return make_mesh([p for row in rows for p in row],polygons)


def make_mesh(points,polygons):
    pairs={tuple(sorted((a,b))) for face in polygons for a,b in zip(face,face[1:]+face[:1])}
    return dict(vertices={str(i):p for i,p in enumerate(points)},
        faces={str(i):dict(vertices=p,corner_uvs=[[0.,0.]]*len(p),quad_diagonal='zero_two' if len(p)==4 else None) for i,p in enumerate(polygons)},
        edges={str(i):dict(vertices=list(e)) for i,e in enumerate(sorted(pairs))})


class PreciseConstructorOracleTests(unittest.TestCase):
    def test_transport_timeout_is_preserved_when_client_shutdown_also_fails(self):
        class FailedClient:
            def __init__(self,*args,**kwargs):pass
            def call(self,*args,**kwargs):raise TimeoutError('response wait exhausted at precise_save')
            def close(self):raise TimeoutError('shutdown wait exhausted')
        with tempfile.TemporaryDirectory() as temporary:
            folder=Path(temporary)/'intake'
            with patch.object(workflow,'CompactClient',FailedClient):
                with self.assertRaisesRegex(TimeoutError,'response wait exhausted at precise_save'):
                    workflow.run_case(Path('unused'),folder,True,'intake')
            report=json.loads((folder/'report.json').read_text())
            self.assertEqual(report['error'],'response wait exhausted at precise_save')
            self.assertEqual(report['shutdown_error'],'shutdown wait exhausted')

    def test_read_only_snapshot_detects_mesh_revision_outputs_selections_and_controls(self):
        class FakeClient:
            def __init__(self):self.calls=[]
            def call(self,request):
                self.calls.append(request)
                if request['command']=='precise_get_mesh':
                    return dict(revision=3,mesh=dict(vertices={'1':[0.,0.,0.]},faces={},edges={},next_id=2))
                if request['command']=='precise_inspect':
                    return dict(revision=3,outputs={},selections={},can_undo=True,can_redo=False)
                assert request==dict(command='precise_inspect_features',expected_revision=3)
                return dict(revision=3,published=False,report=dict(active=True,source={},
                    features=[dict(name='collar',operation=dict(params=dict(segments=16)))]))
        client=FakeClient();before=snapshot(client)
        self.assertEqual([q['command'] for q in client.calls],
            ['precise_get_mesh','precise_inspect','precise_inspect_features'])
        content_unchanged(before,snapshot(FakeClient()))
        variants=[]
        changed=copy.deepcopy(before);changed['revision']=4;variants.append(changed)
        changed=copy.deepcopy(before);changed['mesh']['vertices']['1'][0]='3ff0000000000000';variants.append(changed)
        changed=copy.deepcopy(before);changed['inspection']['outputs']['new']={'entities':[]};variants.append(changed)
        changed=copy.deepcopy(before);changed['inspection']['selections']['new']={'entities':[]};variants.append(changed)
        changed=copy.deepcopy(before);changed['features']['features'][0]['operation']['params']['segments']=24;variants.append(changed)
        for changed in variants:
            with self.assertRaisesRegex(AssertionError,'published content changed'):
                content_unchanged(before,changed)

    def test_fixed_sources_are_immutable_across_all_parameter_edits(self):
        for case in CASES:
            baseline,changed=features(case),features(case,True)
            self.assertEqual([f['name'] for f in baseline],[f['name'] for f in changed])
            for a,b in zip(baseline,changed):
                for field in ('source','profile','target'):
                    self.assertEqual(a['operation'].get(field,a.get(field)),b['operation'].get(field,b.get(field)))
            edits=commands(case,True)[0]['action']['edits']
            self.assertTrue(all('source' not in e and 'target' not in e for e in edits))
            self.assertEqual(len({e['name'] for e in edits}),len(edits))
        self.assertEqual(TOLERANCE,2e-6)
        self.assertEqual(CHECKPOINT_BUDGET,64*1024*1024)
        self.assertEqual(CLIENT_RESPONSE_TIMEOUT,600)

    def test_every_constructor_has_an_actual_parameter_change(self):
        before,after=parameters(),parameters(True)
        for name in ('collar','elbow','transition','rail'):
            self.assertNotEqual(before[name],after[name])

    def test_planar_bend_endpoint_frames_and_declared_interface_gaps(self):
        for changed in (False,True):
            p=parameters(changed);s=sources()
            rows=sweep_rows(s['elbow'],p['elbow']['path'])
            self.assertEqual(rows[0][0],[1.,0.,0.])
            self.assertEqual(rows[-1][0],[3.,0.,2.])
            result=continuity_gate(changed)
            self.assertFalse(result['joined'])
            self.assertEqual(result['components'],5)
            self.assertEqual(result['interface_gap'],GAP)

    def test_revolve_oracle_is_sampled_annular_cylinder_not_ideal_circle(self):
        for changed in (False,True):
            points,volume,_=expected('revolve',changed)['collar']
            count=parameters(changed)['collar']['segments']
            ideal=math.pi*(1.2**2-.75**2)*.625
            self.assertLess(volume,ideal)
            factor=count*math.sin(2*math.pi/count)/2
            self.assertAlmostEqual(volume,factor*(1.2**2-.75**2)*.625,places=14)
            outer=[[1.2*math.cos(i*2*math.pi/count),1.2*math.sin(i*2*math.pi/count)] for i in range(count)]
            inner=[[.75*math.cos(i*2*math.pi/count),.75*math.sin(i*2*math.pi/count)] for i in range(count)][::-1]
            rows=[[[x,y,z] for x,y in outer+inner] for z in (-.75,-.125)]
            report=geometry_gate(strip_mesh(rows),'revolve',changed,export=True)
            self.assertAlmostEqual(report['signed_volume'],volume,places=13)

    def test_sweep_volume_matches_independently_closed_annular_mesh(self):
        for changed in (False,True):
            rows=sweep_rows(sources()['elbow'],parameters(changed)['elbow']['path'])
            report=geometry_gate(strip_mesh(rows),'hollow-sweep',changed,export=True)
            self.assertAlmostEqual(report['signed_volume'],row_volume(rows,[8,8]),places=12)
            self.assertEqual(report['euler_characteristic'],0)
            self.assertEqual(report['boundary_edges'],0)

    def test_matched_loft_uses_represented_strips_instead_of_smooth_volume(self):
        for changed in (False,True):
            sections=sources()['transition']['sections'];heights=parameters(changed)['transition']['heights']
            rows=profile_rows(sections,heights)
            report=geometry_gate(strip_mesh(rows),'matched-loft',changed,export=True)
            self.assertAlmostEqual(report['signed_volume'],row_volume(rows,[8,8]),places=12)
            self.assertGreater(abs(report['signed_volume']-loft_volume(sections,heights)),.001)

    def test_open_section_has_one_boundary_and_no_fabricated_volume_gate(self):
        for changed in (False,True):
            rows=sweep_rows(sources()['rail'],parameters(changed)['rail']['path'])
            report=geometry_gate(strip_mesh(rows,closed=False,caps=False),'open-sweep',changed,export=True)
            self.assertEqual(report['boundary_loops'],1)
            self.assertEqual(report['euler_characteristic'],1)
            self.assertNotIn('volume_gate_passed',report)

    def test_rail_shell_is_centered_closed_and_has_positive_represented_volume(self):
        for changed in (False,True):
            p=parameters(changed);rows=sweep_rows(sources()['rail'],p['rail']['path'])
            points,volume=rail_shell_oracle(rows,p['rail_shell']['thickness'])
            original=rows[0]+rows[1];n=len(rows[0]);size=len(original)
            for q,front,back in zip(original,points[:size],points[size:]):
                self.assertLess(max(abs((a+b)/2-c) for a,b,c in zip(front,back,q)),1e-14)
                self.assertAlmostEqual(math.dist(front,back),p['rail_shell']['thickness'],places=14)
            polygons=[]
            for i in range(n-1):
                a,b,c,d=i,i+1,n+i+1,n+i
                for tri in ((a,b,c),(a,c,d)):
                    polygons.extend((list(tri),[j+size for j in tri[::-1]]))
            boundaries=[(i,i+1) for i in range(n-1)]+[(n+i+1,n+i) for i in range(n-1)]+[(n,0),(n-1,2*n-1)]
            for a,b in boundaries:polygons.extend(([b,a,a+size],[b,a+size,b+size]))
            report=audit(make_mesh(points,polygons))
            self.assertEqual(report['boundary_edges'],0)
            self.assertEqual(report['euler_characteristic'],2)
            self.assertGreater(volume,0.)
            self.assertAlmostEqual(report['signed_volume'],volume,places=13)

    def test_warped_quad_cyclic_rotation_requires_physical_diagonal_remap(self):
        # A 2x1 footprint, unit baseline roof and one roof corner raised to 2.
        # Integrating the two planar triangle height functions independently:
        # diagonal 0--2 gives 4/3 + 4/3; diagonal 1--3 gives 1 + 4/3.
        points=[[0.,0.,0.],[2.,0.,0.],[2.,1.,0.],[0.,1.,0.],
                [0.,0.,1.],[2.,0.,1.],[2.,1.,2.],[0.,1.,1.]]
        fixed=[[3,2,1,0],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]
        def represented(top,diagonal):
            faces=fixed+[top];triangles=[]
            for face in faces:
                split=diagonal if face is top else 'zero_two'
                indices=((0,1,3),(1,2,3)) if split=='one_three' else ((0,1,2),(0,2,3))
                triangles.extend([[face[i] for i in tri] for tri in indices])
            report=audit(make_mesh(points,triangles))
            self.assertEqual(report['boundary_edges'],0)
            return report['signed_volume']
        original=represented([4,5,6,7],'zero_two')
        wrong_rotation=represented([5,6,7,4],'zero_two')
        corrected_rotation=represented([5,6,7,4],'one_three')
        self.assertAlmostEqual(original,8/3,places=14)
        self.assertAlmostEqual(wrong_rotation,7/3,places=14)
        self.assertGreater(abs(original-wrong_rotation),.3)
        self.assertAlmostEqual(corrected_rotation,original,places=14)

    def test_coordinate_and_winding_corruption_are_detected(self):
        rows=profile_rows(sources()['transition']['sections'],parameters()['transition']['heights'])
        good=strip_mesh(rows)
        shifted=copy.deepcopy(good);shifted['vertices']['0'][0]+=.001
        with self.assertRaises(AssertionError):geometry_gate(shifted,'matched-loft',export=True)
        reversed_face=copy.deepcopy(good);reversed_face['faces']['0']['vertices'].reverse()
        with self.assertRaises(AssertionError):audit(reversed_face)
        missing=copy.deepcopy(good);del missing['faces']['0']
        with self.assertRaises(AssertionError):geometry_gate(missing,'matched-loft',export=True)

    def test_rejected_controls_do_not_change_structure_or_duplicate_batch_names(self):
        for case in CASES:
            invalid=rejected_actions(case)
            self.assertTrue(invalid)
            for _,action in invalid:
                edits=action['edits'] if action['action']=='edit_batch' else [action]
                self.assertEqual(len(edits),len({e['name'] for e in edits}))
                self.assertTrue(all(e['action'].startswith('edit_') for e in edits))


if __name__=='__main__':unittest.main()
