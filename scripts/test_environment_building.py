"""Independent authored-coordinate oracles for the coupled building recipe."""
import math
import unittest

from environment_building import Controls, recipe

CASES = [{}, dict(width=7.5, depth=5.5, wall_height=3.26, roof_pitch=.65,
                  window_width=1.4, window_spacing=4.6, ground_dx=.08, ground_dy=.04)]


class BuildingTests(unittest.TestCase):
    def test_foundation_plane_and_level_floor(self):
        for changes in CASES:
            c = Controls(**changes)
            r = recipe(c)
            floor = abs(c.ground_dx)*(c.width+.25)/2 + abs(c.ground_dy)*(c.depth+.25)/2 + .24
            sections = r['steps'][0]['action']['sections']
            for index, section in enumerate(sections):
                reconstructed = [[section['origin'][i] + sum(q[j]*section[a][i] for j,a in enumerate(['axis_u','axis_v']))
                                  for i in range(3)] for q in section['outer']['points']]
                for p in reconstructed:
                    self.assertAlmostEqual(abs(p[0]), (c.width+.25)/2)
                    self.assertAlmostEqual(abs(p[1]), (c.depth+.25)/2)
                    self.assertAlmostEqual(p[2], floor if index else c.ground_dx*p[0]+c.ground_dy*p[1])
            self.assertAlmostEqual(r['checks']['floor_elevation'], floor)

    def test_roof_and_apertures(self):
        for changes in CASES:
            c = Controls(**changes)
            r = recipe(c)
            by_name = {s['name']: s for s in r['steps']}
            floor = r['checks']['floor_elevation']
            for inst in r['instances']:
                if inst['part'] != 'cottage_roof_slope': continue
                frame = inst['placement']['frame']
                size = by_name[inst['part']]['action']['surface']['size']
                ends = [[frame['translation'][i] + frame['rotation'][i][0]*x for i in range(3)]
                        for x in [-size[0]/2, size[0]/2]]
                for p in ends:
                    self.assertAlmostEqual(p[2], floor+c.wall_height+c.width/2*c.roof_pitch-abs(p[0])*c.roof_pitch)
            for aperture, center in zip(r['checks']['window_apertures'], [-c.window_spacing/2,c.window_spacing/2]):
                lo, hi = aperture
                self.assertAlmostEqual((lo[0]+hi[0])/2, center)
                self.assertAlmostEqual(hi[0]-lo[0], c.window_width)
                # No wall-box interior contains the center of the authored opening.
                p = [center, -c.depth/2+.12, (lo[2]+hi[2])/2]
                for inst in r['instances']:
                    if not any(t in inst['part'] for t in ['pier','front_lower','front_lintel']): continue
                    s = by_name[inst['part']]['action']['surface']['size']
                    t = inst['placement']['frame']['translation']
                    self.assertFalse(all(abs(p[i]-t[i]) < s[i]/2-1e-12 for i in range(3)))

    def test_chimney_penetrates_roof(self):
        for changes in CASES:
            c = Controls(**changes)
            r = recipe(c)
            chimney = next(i for i in r['instances'] if i['part'] == 'cottage_chimney')
            center = chimney['placement']['frame']['translation']
            step = next(s for s in r['steps'] if s['name'] == 'cottage_chimney')
            height = step['action']['surface']['size'][2]
            roof = r['checks']['floor_elevation']+c.wall_height+(c.width/2-center[0])*c.roof_pitch
            self.assertLess(center[2]-height/2, roof-.1)
            self.assertGreater(center[2]+height/2, roof+.1)

    def test_door_jamb_clearance_closed_and_open(self):
        for changes in CASES:
            r = recipe(changes)
            door = next(i for i in r['instances'] if i['name'] == 'cottage_door')
            hinge = door['placement']['frame']['translation']
            size = r['checks']['door_size']
            # Compare physical X bounds of the slab against both jamb inner faces.
            # At 90 degrees its thickness projects onto X around the hinge.
            for angle in [0, math.pi/2]:
                xs = [hinge[0]+math.cos(angle)*x-math.sin(angle)*y
                      for x in [0, size[0]] for y in [-size[1]/2, size[1]/2]]
                self.assertGreaterEqual(min(xs)-(-.65), .019)
                self.assertGreaterEqual(.65-max(xs), .019)

    def test_source_slots_and_bounds(self):
        for changes in CASES:
            r = recipe(changes)
            self.assertLessEqual(len(r['parts']), 40)
            for part in r['parts'][1:]:
                step = next(s for s in r['steps'] if s['name'] == part['name'])
                size = step['action']['surface']['size']
                origin = step['action']['origin']
                self.assertTrue(all(v > 0 for v in size))
                self.assertLess(size[0], 16)
                for i in range(3):
                    lo, hi = r['checks']['source_local_bounds'][part['name']]
                    self.assertAlmostEqual(origin[i]-part['pivot'][i]-size[i]/2, lo[i])
                    self.assertAlmostEqual(origin[i]-part['pivot'][i]+size[i]/2, hi[i])

    def test_controls_require_object(self):
        for value in [[], (), '', 0]:
            with self.assertRaises(ValueError): recipe(value)
        self.assertEqual(recipe(dict(floor_elevation=20))['checks']['floor_elevation'], 20)

    def test_invalid_controls(self):
        for bad in [dict(width=float('nan')), dict(depth=float('inf')), dict(width=True),
                    dict(roof_pitch=0), dict(window_width=2, window_spacing=2),
                    dict(width=4), dict(floor_elevation=-1), dict(unknown=2),
                    dict(ground_dx=.21), dict(wall_height=1), dict(floor_elevation=20.01)]:
            with self.subTest(bad=bad), self.assertRaises(ValueError): recipe(bad)


if __name__ == '__main__': unittest.main()
