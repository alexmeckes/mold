import copy
import unittest
from compare_dimensional_normal_chart import compare


class ChartComparison(unittest.TestCase):

    def fixture(self):
        """Create three full mouths whose exact source addresses are independent of IDs."""
        independent = dict(sections=[])
        kernel = dict(all_inverse_samples=[], band_validation=dict(status='passed'))
        fixture = dict(source=dict(vertices={}))
        spans = [[0, 1], [1, 2], [2, 4], [4, 5], [5, 9], [9, 10], [10, 12], [12, 13], [13, 14]]
        for section in range(3):
            reference = []
            actual = []
            for station in range(15):
                vertex = str(15 * section + station)
                point = [float(station), float(section), 0.5]
                base = point[:2] + [0.0]
                fixture['source']['vertices'][vertex] = point
                reference.append(dict(
                    source=point,
                    distinct_solution_count=1,
                    solutions=[dict(
                        base=base, normal=[0.0, 0.0, 1.0],
                        signed_relief=0.5, residual=0.0,
                    )],
                ))
                actual.append(dict(
                    vertex=int(vertex), baseline=base, normal=[0.0, 0.0, 1.0],
                    signed_depth=0.5, reconstruction_residual=0.0,
                ))
            independent['sections'].append(dict(name=str(section), samples=reference))
            kernel['all_inverse_samples'].append(dict(
                incoming=section, bands=dict(spans=copy.deepcopy(spans)), samples=actual,
            ))
        return (kernel, independent, fixture)

    def test_all_raw_deltas_and_reconstruction_are_measured(self):
        (kernel, independent, fixture) = self.fixture()
        kernel['all_inverse_samples'][1]['samples'][3]['signed_depth'] += 0.001
        report = compare(kernel, independent, fixture)
        self.assertEqual(report['matched_samples'], 45)
        self.assertAlmostEqual(report['max_absolute_depth_delta'], 0.001)
        self.assertAlmostEqual(report['max_kernel_reconstruction'], 0.001)
        self.assertEqual(len(report['all_physical_bands']), 3)

    def test_missing_samples_or_band_changes_cannot_hide(self):
        for change in ('drop', 'duplicate', 'band'):
            (kernel, independent, fixture) = self.fixture()
            if change == 'drop':
                kernel['all_inverse_samples'][0]['samples'].pop()
            if change == 'duplicate':
                kernel['all_inverse_samples'][0]['samples'][0]['vertex'] = 1
            if change == 'band':
                kernel['all_inverse_samples'][0]['bands']['spans'][2] = [2, 3]
            with self.assertRaises(AssertionError):
                compare(kernel, independent, fixture)

if __name__ == '__main__':
    unittest.main()
