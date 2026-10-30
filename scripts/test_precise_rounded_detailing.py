"""Independent sampled-section oracle calibration; no kernel planner imports."""
import copy
import math
import unittest
import struct
import json
from pathlib import Path
import tempfile
import threading
from unittest.mock import patch

import verify_precise_rounded_detailing as workflow

from verify_planar_offset_modeling import audit, signed_area
from verify_precise_rounded_detailing import (
    CHECKPOINT_BUDGET, TOLERANCE, commands, detail_volume, dimensions, features,
    local_loop, params, profile, rim_sections, rim_volume, sampled_area, sections,
    specs, world_loop, rejected_actions, rejection_gate,
)
from verify_precise_profile_solids import frozen_fixtures, parameters, profile_source


def represented_volume(rows):
    """Close independently authored ring strips with triangle-fan caps."""
    vertices={};polygons=[];size=len(rows[0])
    for row in rows:
        assert len(row)==size
        for point in row: vertices[str(len(vertices))]=point
    for j in range(len(rows)-1):
        for i in range(size):
            a=j*size+i;b=j*size+(i+1)%size
            polygons.append([a,b,b+size,a+size])
    # Rows ascend in these fixtures; outward lower/upper cap winding.
    for i in range(1,size-1):
        polygons += [[0,i+1,i],[(len(rows)-1)*size,(len(rows)-1)*size+i,(len(rows)-1)*size+i+1]]
    faces={str(i):dict(vertices=p,corner_uvs=[[0.,0.]]*len(p)) for i,p in enumerate(polygons)}
    pairs={tuple(sorted((a,b))) for p in polygons for a,b in zip(p,p[1:]+p[:1])}
    return audit(dict(vertices=vertices,faces=faces,edges={str(i):dict(vertices=list(p)) for i,p in enumerate(sorted(pairs))}))


class RoundedDetailOracleTests(unittest.TestCase):
    def test_parallel_modes_preserve_other_backend_result_and_actual_error(self):
        barrier=threading.Barrier(2)
        def run_case(binary,folder,reference,case):
            barrier.wait(timeout=5)
            if reference: raise ValueError('reference fixture failure')
            return dict(status='passed'),dict(mesh='fixture')
        with tempfile.TemporaryDirectory() as temp:
            out=Path(temp)/'evidence'
            argv=['verify_precise_rounded_detailing.py','--out',str(out),'--mode','both','--case','rounded-pocket']
            with patch('sys.argv',argv),patch.object(workflow,'run_case',run_case),\
                 patch('builtins.print'),\
                 patch.object(workflow,'source_hashes',return_value={}),\
                 patch.object(workflow,'frozen_fixtures',return_value={}),\
                 patch.object(workflow,'sha256',return_value='mock-hash'),\
                 patch.object(workflow,'source_overlay'):
                with self.assertRaisesRegex(ValueError,'reference fixture failure'):
                    workflow.main()
            summary=json.loads((out/'summary.json').read_text())
            self.assertEqual(summary['mode_errors'],dict(reference='reference fixture failure'))
            self.assertEqual(summary['completed']['gpu']['rounded-pocket']['status'],'passed')
            self.assertFalse(summary['acceptance_complete'])

    def test_terminal_height_uses_direct_authored_f64_extent(self):
        for case in ('rounded-pocket','rounded-pad'):
            s=specs(case)[0]
            s.update(amount=.9876543210987,base_radius=.2)
            expected=s['amount'] if s['kind']=='pad' else -s['amount']
            self.assertEqual(struct.pack('>d',sections(s)[-1][1]),struct.pack('>d',expected))

    def test_rejected_controls_reach_distinct_geometry_guards(self):
        for case in ('rounded-pocket','rounded-through','rounded-pad','enclosure'):
            actions=rejected_actions(case,specs(case,True))
            for name,action,code,condition in actions:
                if action['action']=='edit_batch':
                    names=[e['name'] for e in action['edits']]
                    self.assertEqual(len(names),len(set(names)))
                rejection_gate(dict(diagnostic=dict(code=code,condition=condition)),code,condition)
                with self.assertRaises(AssertionError):
                    rejection_gate(dict(diagnostic=dict(code='document_error',condition='duplicate feature name')),code,condition)
            self.assertTrue(any(name=='corner_radius' for name,*_ in actions))
            self.assertEqual(sum(name.startswith('batch-') for name,*_ in actions),2 if case=='enclosure' else 0)

    def test_all_authored_rounds_leave_positive_corner_radius_and_straight_height(self):
        for case in ('rounded-pocket','rounded-through','rounded-pad','enclosure'):
            for changed in (False,True):
                for s in specs(case,changed):
                    self.assertLess(s['rim_radius']+s['base_radius'],s['amount'])
                    inset=s['rim_radius'] if s['kind']=='pad' else s['base_radius']
                    self.assertLess(inset,s['corner_radius'])
                    for d,z in sections(s):
                        self.assertGreater(s['corner_radius']+d,0.)

    def test_original_source_controls_and_bounds_are_unchanged(self):
        frozen_fixtures()
        for changed in (False,True):
            source=features('enclosure',specs('enclosure',changed),changed)[0]
            expected=profile_source();expected['detail_roles']=True
            self.assertEqual(source['operation']['profile'],expected)
            self.assertEqual(source['operation']['params'],parameters('hollow-controls',changed))
        self.assertEqual(TOLERANCE,2e-6)
        self.assertEqual(CHECKPOINT_BUDGET,64*1024*1024)

    def test_capsule_tangencies_collapse_semantically_in_both_parameter_sets(self):
        for changed in (False,True):
            s=specs('enclosure',changed)[0]
            self.assertEqual(s['corner_radius'],min(dimensions(s))/2)
            self.assertEqual(len(local_loop(s)),4*s['corner_segments']+2)
            self.assertEqual(profile(s)['corner_radius'],(3.25-3.1)/2)
            self.assertEqual(params(s)['segments'],3 if changed else 2)
        s=specs('rounded-pocket')[0]
        s.update(width=.6,length=.6,corner_radius=.3,origin=[0.,0.,0.])
        self.assertEqual(len(local_loop(s)),4*s['corner_segments'])
        s['width']+=1e-13
        self.assertEqual(len(local_loop(s)),4*s['corner_segments']+2)
        s['length']+=1e-13
        self.assertEqual(len(local_loop(s)),4*(s['corner_segments']+1))

    def test_area_matches_independent_polygon_shoelace_at_all_offsets(self):
        for case in ('rounded-pocket','enclosure'):
            for changed in (False,True):
                for s in specs(case,changed):
                    for d,z in sections(s):
                        self.assertGreater(s['corner_radius']+d,0.)
                        self.assertAlmostEqual(signed_area(local_loop(s,d)),sampled_area(s,d),places=13)

    def test_circular_sections_radius_and_tangency_are_independent_of_tessellation(self):
        for kind in ('rounded-pocket','rounded-through','rounded-pad'):
            s=specs(kind)[0];r=s['rim_radius'];b=s['base_radius'];rows=sections(s);n=s['segments']
            # Every sampled normal section lies on its declared physical circle.
            for d,z in rows[:n+1]:
                radius=b if s['kind']=='pad' else r
                self.assertAlmostEqual((d-radius)**2+(abs(z)-radius)**2,radius**2,places=14)
            if s['kind']!='through':
                radius=r if s['kind']=='pad' else b
                for d,z in rows[n+1:]:
                    self.assertAlmostEqual((d+radius)**2+(abs(z)-(s['amount']-radius))**2,radius**2,places=14)
            self.assertAlmostEqual(rows[n][0],0.)
            self.assertEqual(rows[0][1],0.)
            self.assertAlmostEqual(abs(rows[-1][1]),s['amount'])

    def test_volume_integral_matches_independently_closed_oriented_strip_meshes(self):
        for case in ('rounded-pocket','rounded-through','rounded-pad'):
            for changed in (False,True):
                s=specs(case,changed)[0]
                rows=[world_loop(s,d,z) for d,z in sections(s)]
                if s['kind']!='pad': rows.reverse()
                measured=represented_volume(rows)
                self.assertEqual(measured['boundary_edges'],0)
                self.assertEqual(measured['euler_characteristic'],2)
                self.assertAlmostEqual(measured['signed_volume'],abs(detail_volume(s)),places=12)
                damaged=copy.deepcopy(rows);damaged[-1][0][2]+=.001
                self.assertGreater(abs(represented_volume(damaged)['signed_volume']-abs(detail_volume(s))),1e-6)

    def test_rim_sections_have_exact_radius_and_sampled_volume_is_not_chamfer(self):
        for changed in (False,True):
            r=.075 if changed else .0625
            for d,h in rim_sections(changed):
                self.assertAlmostEqual((d-r)**2+(h-r)**2,r*r,places=15)
            self.assertGreater(rim_volume(changed),0.)
            self.assertLess(rim_volume(changed),49*r*r/2-4*r**3/3)

    def test_batch_edits_all_new_controls_and_retains_targets(self):
        baseline=specs('enclosure');changed=specs('enclosure',True)
        request=commands('enclosure',changed,True)[0]['action']
        self.assertEqual(request['action'],'edit_batch')
        self.assertEqual(len(request['edits']),6)
        self.assertEqual(request['edits'][0]['params'],parameters('hollow-controls',True))
        for before,after,edit in zip(baseline,changed,request['edits'][1:]):
            self.assertNotEqual(before['corner_segments'],after['corner_segments'])
            self.assertNotEqual(before['segments'],after['segments'])
            self.assertEqual(edit['profile'],profile(after))
            self.assertEqual(edit['params'],params(after))
            self.assertNotIn('target',edit)


if __name__=='__main__': unittest.main()
