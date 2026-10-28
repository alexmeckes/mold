"""Frozen building workflow contracts and independent checker calibrations."""
import copy
import json
import unittest
from environment_building_shell import recipe,cutaway
from verify_building_shell import FIXTURE,roof_height,stair_rectangles,rectangles_surface
from verify_environment_access import target_overlay

class BuildingShellTests(unittest.TestCase):
    def setUp(self):self.controls=json.loads(FIXTURE.read_text())
    def test_recipe_is_deterministic_and_preserves_authored_controls(self):
        before=copy.deepcopy(self.controls)
        for c in self.controls.values():self.assertEqual(recipe(c),recipe(c))
        self.assertEqual(self.controls,before)
    def test_changed_layout_drives_all_four_capabilities(self):
        a,b=[recipe(self.controls[k]) for k in ['baseline','changed']]
        for key in ['walls','roof','stairs','second_floor']:self.assertNotEqual(a['checks'][key],b['checks'][key])
        self.assertEqual(a['checks']['walls']['lower_walls']['openings'][0]['position'],b['checks']['walls']['lower_walls']['openings'][0]['position'])
    def test_cutaway_has_no_orphan_parts_or_mutation(self):
        a=recipe(self.controls['baseline'])['assembly'];before=copy.deepcopy(a)
        closed,opened=cutaway(a)
        self.assertEqual(a,before);self.assertEqual(closed[1],a)
        self.assertEqual({p['name'] for p in opened[1]['parts']},{p['part'] for p in opened[1]['instances']})
        self.assertNotIn('roof',{p['name'] for p in opened[1]['parts']})
    def test_roof_independent_ridge_valley_heights(self):
        c=self.controls['baseline'];walltop=.75+3+2.75
        self.assertAlmostEqual(roof_height(c,[12,3]),walltop+.25+.5*3)
        self.assertAlmostEqual(roof_height(c,[6.375,6.375]),walltop+.25-.5*.375)
    def test_stair_top_coverage_rejects_missing_landing(self):
        s=recipe(self.controls['baseline'])['checks']['stairs'];rows=stair_rectangles(s)
        all_triangles=rectangles_surface(rows)
        target_overlay(all_triangles,all_triangles)
        with self.assertRaises(AssertionError):target_overlay(rectangles_surface(rows[:-1]),all_triangles)
    def test_stair_top_coverage_rejects_wrong_elevation(self):
        rows=stair_rectangles(recipe(self.controls['baseline'])['checks']['stairs'])
        expected=rectangles_surface(rows);bad=copy.deepcopy(expected)
        for p in bad[-1]:p[2]+=.05
        with self.assertRaises(AssertionError):target_overlay(bad,expected)

if __name__=='__main__':unittest.main()
