"""Calibrate independent access-surface checks with deliberately wrong geometry."""
import copy
import json
import unittest
from environment_access import recipe, earthworks
from verify_environment_access import FIXTURE, target_overlay, exterior_targets, signed_area


class AccessChecks(unittest.TestCase):
    def test_overlay_accepts_different_triangulation_of_same_plane(self):
        a,b,c,d=[0,0,0],[2,0,.5],[2,2,1],[0,2,.5]
        result=target_overlay([[a,b,c],[a,c,d]],[[a,b,d],[b,c,d]])
        self.assertEqual(result['covered_area'],4)
        self.assertLess(result['max_height_error'],1e-12)

    def test_overlay_rejects_interior_ridge_even_with_matching_corners(self):
        a,b,c,d=[0,0,0],[2,0,0],[2,2,0],[0,2,0]
        peak=[1,1,.25]
        with self.assertRaisesRegex(AssertionError,'target height'):
            target_overlay([[a,b,peak],[b,c,peak],[c,d,peak],[d,a,peak]],[[a,b,c],[a,c,d]])

    def test_overlay_rejects_missing_coverage(self):
        with self.assertRaisesRegex(AssertionError,'target coverage'):
            target_overlay([[[0,0,0],[1,0,0],[0,1,0]]],[[[0,0,0],[2,0,0],[0,2,0]]])

    def test_overlay_rejects_overlapping_coverage(self):
        triangle=[[0,0,0],[1,0,0],[0,1,0]]
        with self.assertRaisesRegex(AssertionError,'surface overlap'):
            target_overlay([triangle,triangle],[triangle])

    def test_duplicate_half_cannot_hide_missing_half(self):
        half=[[0,0,0],[1,0,0],[0,1,0]]
        whole=[[0,0,0],[2,0,0],[0,1,0]]
        with self.assertRaisesRegex(AssertionError,'surface overlap'):
            target_overlay([half,half],[whole])

    def test_exterior_domain_area_accounts_for_overlapping_transitions(self):
        c=json.loads(FIXTURE.read_text())['baseline']
        road,drain=earthworks(c)
        exterior=exterior_targets(c,[c['grade']['transition'],road['transition'],drain['transition']])
        # 400 - (12*10 + 3.5*5.25 - 3.5*1 + 2*9.5).
        self.assertAlmostEqual(sum(signed_area(t) for t in exterior),246.125)

    def test_frozen_connections_regenerate_in_both_cases(self):
        for c in json.loads(FIXTURE.read_text()).values():
            result=recipe(c)
            self.assertEqual(result['checks']['parts'],30)
            self.assertLessEqual(result['checks']['approach_grade'],c['bounds']['max_approach_grade'])
            self.assertEqual(c['stairs']['end_elevation'],c['floor_elevation'])

    def test_disconnected_authored_stair_endpoint_is_not_silently_adjusted(self):
        controls=json.loads(FIXTURE.read_text())['baseline']
        wrong=copy.deepcopy(controls);wrong['stairs']['origin'][1]+=.125
        with self.assertRaisesRegex(ValueError,'connect exactly'):recipe(wrong)
        wrong=copy.deepcopy(controls);wrong['stairs']['end_elevation']+=.125
        with self.assertRaisesRegex(ValueError,'connect exactly'):recipe(wrong)


if __name__=='__main__':unittest.main()
