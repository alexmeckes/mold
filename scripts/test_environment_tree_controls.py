"""Authored geometric and recipe contract tests; native execution is integration work."""
import hashlib
import json
import math
import unittest
from environment_tree_controls import Controls, controls_schema, recipe

VARIANTS = [{}, dict(height=7, branch_spread=1, crown_width=.75, crown_height=1.2, seed=17),
            dict(height=4.2, branch_spread=2.2, crown_width=1.4, crown_height=.65, seed=42)]


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True).encode()).hexdigest()


class TreeControlsTests(unittest.TestCase):
    def test_budgets_names_staging_and_determinism(self):
        hashes = []
        for variant in VARIANTS:
            r = recipe(variant, namespace='orchard', source_slot=9)
            self.assertEqual(digest(r), digest(recipe(variant, namespace='orchard', source_slot=9)))
            hashes.append(digest(r))
            self.assertEqual(len(r['parts']), 8)
            self.assertEqual(len(r['steps']), 24)
            self.assertEqual(len(r['instances']), 15)
            for group in ['parts','steps','instances']:
                names = [p['name'] for p in r[group]]
                self.assertEqual(len(names),len(set(names)))
                self.assertTrue(all(n.startswith('orchard_') for n in names))
            for i,p in enumerate(r['parts']):
                self.assertEqual(p['pivot'],[16*(9+i),0,0])
                self.assertEqual(r['steps'][3*i+2]['action']['operation']['offset'],p['pivot'])
                self.assertEqual(p['selection'],p['name']+'_tri.faces')
                # Local construction never inherits staging translation.
                points = r['steps'][3*i]['action']['params']['spans'][0]['control_points']
                self.assertLess(max(abs(v) for pt in points for v in pt),8)
        self.assertEqual(len(set(hashes)),3)

    def test_seed_changes_geometry_and_namespace_does_not(self):
        def curves(r): return [s['action']['params'] for s in r['steps'] if s['action']['kind']=='multi_sweep']
        self.assertNotEqual(curves(recipe(seed=0)),curves(recipe(seed=1)))
        self.assertEqual(curves(recipe(namespace='first')),curves(recipe(namespace='second',source_slot=99,base=[3,4,5])))

    def test_geometry_and_connection_controls(self):
        for changes in VARIANTS:
            c = Controls(**changes)
            r = recipe(c)
            params = r['steps'][0]['action']['params']['spans'][0]
            self.assertAlmostEqual(params['scale'][-1][0]/params['scale'][0][0],c.trunk_taper)
            self.assertEqual(params['control_points'][0],[0,0,0])
            self.assertAlmostEqual(r['checks']['crown_sites'][0][2]+c.crown_height,c.height)
            for j in r['checks']['junctions']:
                self.assertEqual(j['trunk_attachment'],j['branch_start'])
                self.assertAlmostEqual(j['crown_center'][2]-j['branch_tip'][2],c.crown_height*.35)
                self.assertLess(math.dist(j['crown_center'],j['branch_tip']),c.crown_height)
                self.assertTrue(.88*c.branch_spread <= math.dist(j['branch_tip'][:2],params['control_points'][-1][:2]) <= 1.08*c.branch_spread)
            for p in r['checks']['support_points']:
                self.assertAlmostEqual(math.hypot(*p[:2]),.8)
                self.assertEqual(p[2],0)
        low, high = recipe(height=4),recipe(height=8)
        self.assertGreater(high['checks']['trunk_points'][-1][2],low['checks']['trunk_points'][-1][2])

    def test_base_is_rigid_translation(self):
        a,b = recipe(), recipe(base=[7,-2,3])
        for x,y in zip(a['instances'],b['instances']):
            for i,d in enumerate([7,-2,3]):
                self.assertAlmostEqual(y['placement']['frame']['translation'][i]-x['placement']['frame']['translation'][i],d)
        self.assertEqual(a['steps'],b['steps'])
        self.assertEqual(b['checks']['ground_anchor'],[7,-2,3])

    def test_rejection_and_schema(self):
        for bad in [[], '', 1, dict(unknown=0),dict(height=float('nan')),dict(crown_width=float('inf')),
                    dict(height=True),dict(height=3),dict(trunk_taper=0),dict(branch_spread=3),
                    dict(crown_height=.1),dict(seed=1.5),dict(seed=-1),dict(seed=True)]:
            with self.subTest(bad=bad),self.assertRaises(ValueError): recipe(bad)
        for kw in [dict(namespace='bad.name'),dict(source_slot=-1),dict(source_slot=True),
                   dict(base=[0,0]),dict(base=[0,0,float('inf')])]:
            with self.subTest(kw=kw),self.assertRaises(ValueError): recipe(**kw)
        self.assertFalse(controls_schema()['additionalProperties'])


if __name__ == '__main__': unittest.main()
