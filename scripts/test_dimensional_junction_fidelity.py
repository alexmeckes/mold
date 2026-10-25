import copy
import math
import unittest

from dimensional_junction_fidelity import y_fidelity
from dimensional_junction_oracles import oblique_y_regions, variant_parameters


class YFidelity(unittest.TestCase):
    def measurement(self, variant='baseline'):
        return dict(variant=variant, coverage=dict(required=1156, covered=1156, removed_samples=0),
                    regions=[dict(region=r, metrics=dict(samples=289, height_error_rms=0.,
                        height_error_max=0., normal_error_rms_degrees=0.,
                        normal_error_max_degrees=0.)) for r in oblique_y_regions(variant)])

    def test_authored_depth_sets_limits_without_candidate_fitting(self):
        for name in ('baseline','depth_minus_10_percent','depth_plus_10_percent'):
            result = y_fidelity(self.measurement(name))
            self.assertEqual(result['status'], 'passed')
            self.assertEqual(result['limits']['height_error_rms'], .05*variant_parameters(name)['depth'])

    def test_each_domain_and_each_metric_is_required(self):
        baseline = self.measurement()
        limits = y_fidelity(baseline)['limits']
        for index in range(4):
            for metric, limit in limits.items():
                for value in (math.nextafter(limit, math.inf), math.nan, math.inf, -1., None, False, True):
                    measurement = copy.deepcopy(baseline)
                    measurement['regions'][index]['metrics'][metric] = value
                    self.assertEqual(y_fidelity(measurement)['status'], 'failed')

    def test_missing_relocated_or_reduced_domains_reject(self):
        for change in ('drop','move','coverage','samples'):
            measurement = self.measurement()
            if change == 'drop': measurement['regions'].pop()
            if change == 'move': measurement['regions'][0]['region']['x_min'] += .01
            if change == 'coverage': measurement['coverage']['covered'] -= 1
            if change == 'samples': measurement['regions'][0]['metrics']['samples'] -= 1
            self.assertEqual(y_fidelity(measurement)['status'], 'failed')


if __name__ == '__main__':
    unittest.main()
