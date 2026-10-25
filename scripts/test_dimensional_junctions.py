import copy
import math
import unittest
import gzip
import json
import struct
import tempfile
from pathlib import Path
from summarize_dimensional_junction_runs import compare

from dimensional_junction_oracles import (acceptance_manifest, joint_quality,
                                         oblique_y_target, variant_parameters,
                                         blending_row_targets, y_incoming_witnesses,
                                         frozen_y_target_catalog, normal_shell_witness)
from check import ROOT
from original_dimensional_junction_selection import full_section_disk
from verify_full_profile_junctions import read


class DimensionalJunctionOracles(unittest.TestCase):
    def test_split_run_summary_rejects_empty_missing_and_mismatched_exports(self):
        with tempfile.TemporaryDirectory() as directory:
            paths = {name:Path(directory)/name for name in ('reference','gpu')}
            for path in paths.values(): path.mkdir()
            reports = {name:dict(status='passed',baseline={}) for name in paths}
            comparison,indexed,glb = compare(paths,reports)
            self.assertFalse(indexed)
            self.assertEqual(comparison['missing_reported_exports']['reference'],['baseline'])
            for path in paths.values():
                (path/'baseline.mesh.json').write_text('{"vertices":{}}')
                (path/'baseline.glb').write_bytes(b'same')
            self.assertEqual(compare(paths,reports)[1:],(True,True))
            (paths['gpu']/'baseline.glb').write_bytes(b'different')
            self.assertEqual(compare(paths,reports)[1:],(True,False))
            (paths['gpu']/'baseline.mesh.json').write_text('{"vertices":{"1":[0,0,0]}}')
            self.assertFalse(compare(paths,reports)[1])
            (paths['gpu']/'baseline.mesh.json').unlink()
            self.assertEqual(compare(paths,reports)[0]['missing_gpu_labels'],['baseline'])

    def test_normal_shell_uses_tilted_surface_not_world_z(self):
        points = [[0.,0.,0.],[1.,0.,0.],[1.,1.,1.],[0.,1.,1.]]
        source = dict(vertices={str(i):p for i,p in enumerate(points)},
                      faces={'10':dict(vertices=[0,1,2,3])})
        f32 = lambda x:struct.unpack('f',struct.pack('f',x))[0]
        normal = [0.,-math.sqrt(.5),math.sqrt(.5)]
        shell = dict(vertices={str(i+side*4):[f32(p[k]+sign*normal[k]/32) for k in range(3)]
                               for side,sign in enumerate((-1,1)) for i,p in enumerate(points)},
                     faces={str(i):dict(vertices=face) for i,face in enumerate(
                         ([3,2,1,0],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]))})
        self.assertTrue(normal_shell_witness(source,shell)['complete_represented_offset_multiset_equal'])
        bad = copy.deepcopy(shell)
        bad['vertices']['4'][1] = 0.
        with self.assertRaises(AssertionError):
            normal_shell_witness(source,bad)

    def test_original_disk_contains_all_three_true_complete_mouths(self):
        retained = ROOT/'artifacts/surface-topology-transitions/workflow'
        source = read(retained/'reference/transitioned/model.mesh.json.gz')
        with gzip.open(retained/'compact-reference-checkpoint/baseline.native.json.gz','rt') as stream:
            outputs = json.load(stream)['payload']['content']['outputs']
        witnesses = read(ROOT/'docs/examples/full-profile-junction-witnesses.json')['sections']
        selection = full_section_disk(source,outputs,witnesses,[-3.47269868850708,0.,.5969103574752808])
        self.assertEqual(selection['coverage']['source_faces'],242)
        self.assertEqual(selection['coverage']['boundary_edges'],70)
        self.assertEqual(selection['mouth_boundary_coverage'],[15,15,15])
        self.assertEqual([span['boundary_count'] for span in selection['incoming']],[15,15,15])
        self.assertEqual(selection['target']['min_count'],selection['target']['max_count'])

    def test_all_variant_target_points_freeze_before_candidate(self):
        catalog = frozen_y_target_catalog()
        self.assertEqual(len(catalog['variants']),11)
        for variant in catalog['variants']:
            self.assertEqual(len(variant['regions']),4)
            self.assertTrue(all(len(region['points']) == 289 for region in variant['regions']))
        self.assertEqual(catalog,frozen_y_target_catalog())

    def test_y_sections_require_actual_walls_and_floor_not_just_labels(self):
        mesh = dict(vertices={}, edges={})
        sections = []
        profile = [(-.8,0),(-.55,-.25),(-.55,-.35),(0,-.35),
                   (.55,-.35),(.55,-.25),(.8,0)]
        for arm in range(3):
            ids = []
            for j,(x,z) in enumerate(profile):
                key = str(arm*7+j)
                ids.append(key)
                y = arm*10
                mesh['vertices'][key] = [x,y,z+.01*(x*x+.6*y*y)]
                if j:
                    mesh['edges'][str(arm*6+j-1)] = dict(vertices=[ids[-2],key], seam=False)
            sections.append(dict(name=str(arm), vertices=ids, cross_section_axis=[1,0,0],
                bands=dict(left_shoulder=[0],left_wall=[1],floor=[2,3],right_wall=[4],right_shoulder=[5])))
        result = y_incoming_witnesses(mesh,mesh,sections)
        self.assertAlmostEqual(result[0]['floor_depth'], .35)
        self.assertAlmostEqual(result[0]['projected_full_width'],1.6)
        bad = copy.deepcopy(sections)
        bad[0]['bands']['left_wall'],bad[0]['bands']['left_shoulder'] = [0],[1]
        with self.assertRaises(AssertionError):
            y_incoming_witnesses(mesh,mesh,bad)

    def test_multirow_physical_increment_and_slope_falloff(self):
        columns = [[[x,0,0],[x,1,0],[x,2,0]] for x in (0,1)]
        directions = [[0,1,1]]*2
        spacing = [[1.,2.],[.5,.75]]
        result = blending_row_targets(columns, directions, spacing, 0.)
        self.assertAlmostEqual(result[0][0][1], math.sqrt(.5))
        self.assertAlmostEqual(result[1][0][1], math.sqrt(.5)+.5)
        self.assertAlmostEqual(result[1][0][2], math.sqrt(.5))
        continued = blending_row_targets(columns, directions, spacing, 1.)
        self.assertGreater(continued[1][0][2], result[1][0][2])
        with self.assertRaises(AssertionError):
            blending_row_targets(columns, directions, [[1.]], .5)

    def quality(self):
        metrics = dict(samples=289, normal_error_rms_degrees=5., height_error_rms=1.,
                       height_error_max=2., finite_normal_variation_rms_radians_per_unit=1.,
                       finite_normal_variation_max_radians_per_unit=3.)
        return dict(coverage=dict(required=2890, covered=2890, removed_samples=0),
                    target_families=['legacy']*5+['analytic']*5,
                    regions=[dict(region=dict(name='shared_branch_junction' if i in (3,7) else str(i), nx=17, ny=17),
                                  metrics=copy.deepcopy(metrics)) for i in range(10)])

    def test_normal_win_cannot_hide_variation_or_height_regressions(self):
        before = self.quality()
        after = copy.deepcopy(before)
        for i in (3,7):
            after['regions'][i]['metrics']['normal_error_rms_degrees'] = 4.9
        self.assertEqual(joint_quality(before, after)['status'], 'passed')
        after['regions'][3]['metrics']['finite_normal_variation_rms_radians_per_unit'] = 1.01
        after['regions'][0]['metrics']['height_error_rms'] = 1.2
        report = joint_quality(before, after)
        self.assertEqual(report['status'], 'failed')
        self.assertEqual(len(report['failed_gates']), 1)
        self.assertIn('height_error_rms', report['all_domain_comparisons'][0]['increased_metrics'])

    def test_changed_domains_or_coverage_reject(self):
        before = self.quality()
        for mutate in (lambda q:q['coverage'].update(covered=2889),
                       lambda q:q['regions'][0]['region'].update(nx=16)):
            after = copy.deepcopy(before)
            mutate(after)
            with self.assertRaises(AssertionError):
                joint_quality(before, after)

    def test_all_predeclared_controls_have_meaningful_target_effect(self):
        manifest = acceptance_manifest()
        baseline = variant_parameters('baseline')
        self.assertEqual(baseline['incoming_vertex_counts'], [7,9,11])
        base_target = oblique_y_target(baseline)
        points = [(i/8, j/8) for i in range(-40,41) for j in range(-40,41)]
        for variant in manifest['variants'][1:]:
            params = variant_parameters(variant['name'])
            target = oblique_y_target(params)
            delta = max(abs(target(x,y)-base_target(x,y)) for x,y in points)
            self.assertGreater(delta, .001, variant['name'])
            self.assertTrue(all(math.isfinite(target(x,y)) for x,y in points))
        self.assertEqual(manifest, acceptance_manifest(), 'target construction mutated manifest')


if __name__ == '__main__':
    unittest.main()
