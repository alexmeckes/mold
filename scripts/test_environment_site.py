"""Independent geometric authoring checks for planar sites and adaptive stairs."""
import copy
import unittest

from environment_set import recipe as yard_recipe
from environment_tree import recipe as tree_recipe
from environment_site import door_pairs, move_tree, recipe, tree_pairs

CASES = [{}, dict(width=7.5, depth=5.5, wall_height=3.26, roof_pitch=.65,
                  window_width=1.4, window_spacing=4.6, ground_dx=.08, ground_dy=.04)]


class SiteTests(unittest.TestCase):
    def test_terrain_shear_before_stage(self):
        for changes in CASES:
            spec = recipe(changes)
            steps = spec['program']['steps']
            for name in ['setting_earth_base', 'setting_turf_cap']:
                indices = {suffix: next(i for i,s in enumerate(steps) if s['name'] == name+suffix)
                           for suffix in ['', '_tri', '_slope', '_stage']}
                self.assertEqual(sorted(indices.values()), [indices[s] for s in ['', '_tri', '_slope', '_stage']])
                sections = steps[indices['']]['action']['sections']
                slope = steps[indices['_slope']]['action']
                stage = steps[indices['_stage']]['action']
                self.assertEqual(stage['target'], slope['target'])
                self.assertEqual(slope['target']['min_count'], len(sections)*len(sections[0]['outer']['points']))
                self.assertEqual(slope['target']['min_count'], slope['target']['max_count'])
                for section in sections:
                    for q in section['outer']['points']:
                        p = [section['origin'][i]+q[0]*section['axis_u'][i]+q[1]*section['axis_v'][i] for i in range(3)]
                        matrix = slope['operation']['matrix']
                        placed = [sum(a*b for a,b in zip(row,p))+offset for row,offset in zip(matrix,slope['operation']['offset'])]
                        self.assertEqual(placed[:2], p[:2])
                        self.assertAlmostEqual(placed[2]-p[2], changes.get('ground_dx',0)*p[0]+changes.get('ground_dy',0)*p[1])
                part = next(p for p in spec['assembly']['parts'] if p['name'] == name)
                self.assertEqual(part['selection'], name+'_tri.faces')
                self.assertEqual(stage['operation']['offset'], part['pivot'])

    def test_ground_anchors(self):
        original = {i['name']:i for i in yard_recipe()['instances']}
        for changes in CASES:
            spec = recipe(changes)
            for instance in spec['assembly']['instances']:
                name = instance['name']
                if name not in original or instance['part'] in ['setting_earth_base','setting_turf_cap']: continue
                before = original[name]['placement']['frame']
                after = instance['placement']['frame']
                x,y,z = before['translation']
                self.assertEqual(after['translation'][:2], [x,y])
                self.assertAlmostEqual(after['translation'][2], z+changes.get('ground_dx',0)*x+changes.get('ground_dy',0)*y)
                self.assertEqual(after['rotation'], before['rotation'])

    def test_stair_geometry(self):
        for changes in CASES:
            spec = recipe(changes)
            steps = {s['name']:s for s in spec['program']['steps']}
            stairs = [i for i in spec['assembly']['instances'] if i['part'].startswith('setting_entry_')]
            dx,dy = changes.get('ground_dx',0),changes.get('ground_dy',0)
            tops=[]
            for inst in stairs:
                action = steps[inst['part']]['action']
                size = action['surface']['size']
                frame = inst['placement']['frame']
                x,y,bottom = frame['translation']
                self.assertEqual(frame['rotation'], [[1,0,0],[0,1,0],[0,0,1]])
                self.assertEqual(action['origin'][2], size[2]/2)
                tops.append(bottom+size[2])
                ground_corners=[dx*(x+sx*size[0]/2)+dy*(y+sy*size[1]/2) for sx in [-1,1] for sy in [-1,1]]
                self.assertAlmostEqual(bottom, min(ground_corners)-.03)
                self.assertGreater(bottom+size[2], max(ground_corners))
                self.assertGreaterEqual(y-size[1]/2, -5.7)
            self.assertGreater(len(tops),0)
            self.assertLessEqual(len(tops),12)
            self.assertAlmostEqual(spec['checks']['floor_elevation']-tops[0], .07)
            for a,b in zip(tops,tops[1:]): self.assertTrue(0 < a-b <= .18+1e-12)
            last = stairs[-1]['placement']['frame']['translation']
            landing = dy*(last[1]-.17)
            self.assertTrue(0 < tops[-1]-landing <= .18+1e-12)

    def test_move_tree_is_rigid_and_nonmutating(self):
        original_tree = {i['name']:i for i in tree_recipe()['instances']}
        for changes in CASES:
            spec=recipe(changes)
            saved=copy.deepcopy(spec)
            moved=move_tree(spec,-4.2,2.1)
            self.assertEqual(spec,saved)
            dx,dy=changes.get('ground_dx',0),changes.get('ground_dy',0)
            shift=[-9.0,-1.7,dx*(-9)+dy*(-1.7)]
            before={i['name']:i for i in spec['assembly']['instances']}
            for instance in moved['instances']:
                old=before[instance['name']]
                if instance['name'] not in original_tree:
                    self.assertEqual(instance,old)
                    continue
                a,b=old['placement']['frame'],instance['placement']['frame']
                self.assertEqual(a['rotation'],b['rotation'])
                for p,q,s in zip(a['translation'],b['translation'],shift): self.assertAlmostEqual(q-p,s)
                # All original branch-to-crown connections receive one base elevation.
                authored=original_tree[instance['name']]['placement']['frame']['translation']
                self.assertAlmostEqual(a['translation'][2]-authored[2], dx*4.8+dy*3.8)

    def test_fixed_clearance_pair_budget(self):
        spec=recipe(CASES[1])
        for assembly in [spec['assembly'],move_tree(spec,-4.2,2.1)]:
            names={i['name'] for i in assembly['instances']}
            for pairs in [tree_pairs(assembly),door_pairs(assembly)]:
                self.assertTrue(0<len(pairs)<=128)
                self.assertEqual(len({(p['first'],p['second']) for p in pairs}),len(pairs))
                self.assertTrue(all(p['first'] in names and p['second'] in names for p in pairs))

    def test_reject_stairs_outside_yard(self):
        with self.assertRaisesRegex(ValueError,'no room for an approach stone'):
            recipe(dict(depth=6,ground_dx=.2,ground_dy=.04))
        with self.assertRaisesRegex(ValueError,'exceeds this bounded yard'):
            recipe(dict(depth=8,ground_dx=.2,ground_dy=.1))
        with self.assertRaisesRegex(ValueError,'more than 12'):
            recipe(dict(floor_elevation=3))

    def test_reject_partly_buried_tread(self):
        for slope in [-.2, .2]:
            with self.assertRaisesRegex(ValueError, 'intersects the sloped ground'):
                recipe(dict(ground_dx=slope))


if __name__ == '__main__': unittest.main()
