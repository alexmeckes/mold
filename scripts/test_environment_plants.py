"""Frozen composable-plant recipe structure, scaling and attachment calibrations."""
import copy
import json
import math
from pathlib import Path
import unittest
from environment_plants import recipe,poses,scaled_graph,scaled_flare,PLANT_PARTS

FIXTURE=Path(__file__).resolve().parents[1]/'docs/examples/composable-plants/controls.json'

class PlantRecipeTests(unittest.TestCase):
    def setUp(self):self.controls=json.loads(FIXTURE.read_text())
    def test_deterministic_without_mutation(self):
        before=copy.deepcopy(self.controls)
        for c in self.controls.values():self.assertEqual(recipe(c),recipe(c))
        self.assertEqual(self.controls,before)
    def test_house_and_ground_placements_are_frozen(self):
        a,b=[recipe(self.controls[k]) for k in ['baseline','changed']]
        self.assertEqual(a['checks']['house'],b['checks']['house'])
        for label,entry in a['checks']['placements'].items():
            if label not in a['checks']['attachments']:self.assertEqual(entry,b['checks']['placements'][label])
        self.assertEqual(len(a['assembly']['parts']),18);self.assertEqual(len(a['assembly']['instances']),41);self.assertEqual(len(a['program']['steps']),42)
    def test_whole_joined_components_are_staged_and_selected(self):
        a=recipe(self.controls['baseline']);steps={s['name']:s['action'] for s in a['program']['steps']}
        for name in ['tree','shrub']:
            part=next(p for p in a['assembly']['parts'] if p['name']==name)
            self.assertEqual(part['selection'],name+'_component')
            self.assertEqual(steps[name+'_stage']['target']['source']['target']['source'],dict(kind='component',name=name+'_component'))
            self.assertEqual(steps[name+'_component']['selection']['seed']['source'],dict(kind='output',step=name+'_graph',role='faces'))
            bridge=steps[name+'_bridge'];self.assertEqual(bridge['target']['min_count'],8);self.assertEqual(bridge['operation']['second']['max_count'],8)
            self.assertEqual(bridge['target']['source']['role'],'edges.collar');self.assertEqual(bridge['operation']['second']['source']['role'],'edges.node.root.collar')
        for i,p in enumerate(a['assembly']['parts']):self.assertEqual(p['pivot'][0],-64*(i+1))
    def test_exact_quarter_scale_and_unchanged_planes(self):
        for c in self.controls.values():
            a=recipe(c)['checks']['joined'];self.assertEqual(a['shrub']['graph'],scaled_graph(a['tree']['graph'],.25));self.assertEqual(a['shrub']['flare'],scaled_flare(a['tree']['flare'],.25))
            for x,y in zip(a['tree']['graph']['nodes'],a['shrub']['graph']['nodes']):
                self.assertEqual(y['radius'],x['radius']*.25)
                if x['kind']=='fork':self.assertEqual(x['normal'],y['normal'])
            self.assertEqual(a['shrub']['bridge_bounds'],[.0625,.125]);self.assertEqual(a['shrub']['bridge']['controls'],[[0,0,.078125],[0,0,.109375]])
    def test_terminal_anchors_are_actual_nodes_and_drive_changed_foliage(self):
        a,b=[recipe(self.controls[k]) for k in ['baseline','changed']]
        for spec in [a,b]:
            self.assertEqual(len(spec['checks']['attachments']),21)
            for label,entry in spec['checks']['attachments'].items():
                graph=spec['checks']['joined'][entry['plant']]['graph'];node=next(n for n in graph['nodes'] if n['name']==entry['terminal'])
                self.assertEqual(entry['local_anchor'],node['position']);self.assertEqual(entry['world_anchor'],spec['checks']['placements'][label]['frame']['translation']);self.assertEqual(entry['kind'],'assembly_contact')
        moved=[label for label in a['checks']['attachments'] if a['checks']['placements'][label]!=b['checks']['placements'][label]]
        self.assertEqual(len(moved),7);self.assertTrue(all('tip_a' in label for label in moved))
    def test_frames_are_proper_and_poses_only_filter(self):
        spec=recipe(self.controls['baseline']);before=copy.deepcopy(spec['assembly']);views=poses(spec['assembly']);self.assertEqual(spec['assembly'],before)
        self.assertEqual([v[0] for v in views],['full','plants'])
        for _,manifest in views:self.assertEqual({p['name'] for p in manifest['parts']},{i['part'] for i in manifest['instances']})
        self.assertEqual({p['name'] for p in views[1][1]['parts']},PLANT_PARTS)
        for entry in spec['checks']['placements'].values():
            r=entry['frame']['rotation'];cols=[[r[i][j] for i in range(3)] for j in range(3)]
            for i in range(3):
                for j in range(3):self.assertAlmostEqual(sum(a*b for a,b in zip(cols[i],cols[j])),float(i==j))
            det=sum(r[0][i]*(r[1][(i+1)%3]*r[2][(i+2)%3]-r[1][(i+2)%3]*r[2][(i+1)%3]) for i in range(3));self.assertAlmostEqual(det,1.)
    def test_controls_change_geometry_without_changing_topology_sampling(self):
        a,b=[self.controls[k] for k in ['baseline','changed']]
        for key in ['tree_graph','tree_flare','tree_leaf','shrub_leaf','grass']:self.assertNotEqual(a[key],b[key])
        self.assertEqual(a['grass']['segments'],b['grass']['segments'])
        for old,new in zip(a['grass']['blades'],b['grass']['blades']):self.assertEqual(new['height'],old['height']+.15);self.assertEqual(new['width'],old['width']+.03)

if __name__=='__main__':unittest.main()
