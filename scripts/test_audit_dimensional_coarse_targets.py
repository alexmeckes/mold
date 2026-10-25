import unittest

from audit_dimensional_coarse_targets import audit, f32, geometry_metrics, stored_triangles


class CoarseTargetAudit(unittest.TestCase):
    def fixture(self, ideal):
        source = dict(vertices={'1': [2., 0., 0.], '2': [3., 0., 0.],
                                '3': [3., .01, 0.], '4': [2., .01, 0.]},
                      faces={'10': dict(vertices=[1, 2, 3, 4], quad_diagonal='zero_two')})
        fixture = dict(source=source, faces=[10])
        vertices = {int(v): list(map(f32, p)) for v, p in source['vertices'].items()}
        triangles, edges = stored_triangles(source, fixture['faces'])
        scale = geometry_metrics(vertices, triangles, edges)['feature']
        catalog = dict(scale=scale, targets=[dict(vertex=1, source=vertices[1], ideal=ideal)])
        return fixture, catalog

    def test_rounding_obstruction_does_not_imply_inversion(self):
        fixture, catalog = self.fixture([2.00000008, 0., 0.])
        report = audit(fixture, catalog)
        self.assertEqual(report['placement'][0]['placement_failure_count'], 1)
        self.assertEqual(report['orientation_failure_counts'], dict(ideal=0, represented_f32=0))
        self.assertEqual(report['anchored_storage']['placement_failures'], [])

    def test_exactly_representable_target_can_still_invert(self):
        fixture, catalog = self.fixture([2., 2., 0.])
        report = audit(fixture, catalog)
        self.assertEqual([r['placement_failure_count'] for r in report['placement']], [0, 0])
        self.assertGreater(report['orientation_failure_counts']['ideal'], 0)
        self.assertEqual(report['orientation_failure_counts']['ideal'],
                         report['orientation_failure_counts']['represented_f32'])


if __name__ == '__main__':
    unittest.main()
