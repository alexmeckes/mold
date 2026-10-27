"""Independent frozen field, budget, conformance and regeneration authoring checks."""
import json
import math
from pathlib import Path
import unittest
from environment_hillside import ground, rectangle_range, recipe

CASES=json.loads((Path(__file__).resolve().parents[1]/'docs/examples/environment-hillside/controls.json').read_text())


class HillsideTests(unittest.TestCase):
    def test_sampler_uses_frozen_diagonal(self):
        c=dict(size=[2,2],divisions=[1,1],heights=[0,1,3,8])
        self.assertAlmostEqual(ground(c,.5,0),4.25)
        self.assertAlmostEqual(ground(c,0,.5),4.75)
        for p in [(1.00000001,0),(0,-1.00000001)]:
            with self.assertRaises(ValueError):ground(c,*p)

    def test_rectangle_extrema_include_interior_grid_nodes(self):
        c=dict(size=[2,2],divisions=[2,2],heights=[0,0,0,0,2,0,0,0,0])
        lo,hi=rectangle_range(c,-.8,.8,-.8,.8)
        self.assertEqual(hi,2)
        self.assertEqual(lo,0)
        self.assertGreater(hi,max(ground(c,x,y) for x in [-.8,.8] for y in [-.8,.8]))

    def test_composition_staging_connections_and_budget(self):
        for name,c in CASES.items():
            r=recipe(c)
            self.assertLessEqual(len(r['program']['steps']),128)
            self.assertEqual(len(r['assembly']['parts']),r['checks']['parts'])
            names=[s['name'] for s in r['program']['steps']]
            self.assertEqual(len(set(names)),len(names))
            self.assertLess(names.index('c_crown_2_stage'),names.index('terrain'))
            self.assertLess(names.index('path_stage'),names.index('terrain_stage'))
            self.assertLess(names.index('terrain_stage'),names.index('cottage_foundation'))
            steps={s['name']:s['action'] for s in r['program']['steps']}
            f=steps['cottage_foundation']['surface']
            self.assertEqual(f['diagonal'],'southeast_northwest')
            self.assertEqual(f['base'],-r['checks']['floor'])
            for j in range(5):
                for i in range(6):
                    self.assertEqual(f['heights'][j*6+i],-ground(c,.625-3.125+1.25*i,2.5-1.25*j))
            for stair in r['checks']['stairs']:
                self.assertEqual(stair['bottom'],stair['terrain_min']-.03)
                self.assertGreater(stair['top'],stair['terrain_max'])
            self.assertLessEqual(r['checks']['rise'],.18)

    def test_regeneration_changes_coupled_geometry(self):
        a,b=[recipe(c) for c in CASES.values()]
        self.assertNotEqual(a['checks']['floor'],b['checks']['floor'])
        self.assertNotEqual(a['checks']['stairs'],b['checks']['stairs'])
        self.assertNotEqual(a['checks']['path'],b['checks']['path'])
        self.assertEqual(a['program']['steps'][:72],b['program']['steps'][:72])


if __name__=='__main__':unittest.main()
