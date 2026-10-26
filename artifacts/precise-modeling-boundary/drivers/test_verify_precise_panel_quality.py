import unittest
from verify_precise_panel_quality import quality_inputs, subdivision_request, target_catalog, verify_authored_parameters, summarize_quality


class PrecisePanelQualityTests(unittest.TestCase):
    def test_first_pass_captures_every_face_with_exact_count_guard(self):
        candidate = dict(faces={str(i): dict(vertices=[1, 2, 3, 4]) for i in range(1, 301)})
        request = subdivision_request(candidate, 17, 1)
        self.assertEqual(request['expected_revision'], 17)
        selection, operation = request['commands']
        self.assertEqual(selection['command'], 'set_selection')
        self.assertEqual({e['id'] for e in selection['selection']['entities']}, set(range(1, 301)))
        self.assertEqual(operation['target']['min_count'], 300)
        self.assertEqual(operation['target']['max_count'], 300)
        self.assertEqual(operation['operation'], dict(kind='subdivide'))
        self.assertEqual(operation['target']['source'], dict(kind='named', name='whole_precise_component'))

    def test_second_pass_consumes_first_complete_quad_output(self):
        candidate = dict(faces={str(i): dict(vertices=[1, 2, 3, 4]) for i in range(1, 1201)})
        request = subdivision_request(candidate, 18, 2)
        self.assertEqual(len(request['commands']), 1)
        target = request['commands'][0]['target']
        self.assertEqual(target['source'], dict(kind='output', step='cc1', role='quads'))
        self.assertEqual((target['min_count'], target['max_count']), (1200, 1200))

    def test_nonquad_cannot_silently_use_quad_growth_assertion(self):
        with self.assertRaises(AssertionError):
            subdivision_request(dict(faces={'1': dict(vertices=[1, 2, 3])}), 0, 1)

    def test_target_catalog_uses_inclusive_physical_lattice(self):
        region = dict(x_min=1., x_max=3., y_min=2., y_max=4., nx=2, ny=2)
        catalog = target_catalog([(region, lambda x, y: x + 2 * y)])
        self.assertEqual(catalog[0]['samples'], [[1., 2., 5.], [3., 2., 7.], [1., 4., 9.], [3., 4., 11.]])

    def test_changed_authored_parameters_cannot_reuse_quality_input(self):
        fixture = dict(params=dict(depth=.5))
        native = dict(payload=dict(history=[dict(commands=[dict(operation=dict(kind='dimensional_profile_junction', params=dict(depth=.5)))])]))
        self.assertEqual(len(verify_authored_parameters(native, fixture)), 64)
        native['payload']['history'][0]['commands'][0]['operation']['params']['depth'] = .5000000000000001
        with self.assertRaisesRegex(AssertionError, 'parameter bits changed'):
            verify_authored_parameters(native, fixture)

    def test_background_short_decimals_compare_as_stored_f32_only(self):
        params = dict(depth=.35, background=dict(mesh=dict(vertices={'1': [.1, 0., 0.]})))
        fixture = dict(params=params)
        stored = dict(depth=.35, background=dict(mesh=dict(vertices={'1': [0.10000000149011612, 0., 0.]})))
        native = dict(payload=dict(history=[dict(commands=[dict(operation=dict(kind='dimensional_profile_junction', params=stored))])]))
        self.assertEqual(len(verify_authored_parameters(native, fixture)), 64)
        stored['background']['mesh']['vertices']['1'][0] = .100001
        with self.assertRaises(AssertionError):
            verify_authored_parameters(native, fixture)

    def test_second_pass_success_cannot_replace_original_gate_failure(self):
        result = summarize_quality(dict(status='failed', failed_gates=['original']), dict(status='passed'))
        self.assertEqual(result['status'], 'quality_failed')
        self.assertEqual(result['primary_gate_cc_passes'], 1)
        self.assertEqual(result['original_quality']['failed_gates'], ['original'])
        self.assertEqual(result['additional_cc2_quality']['status'], 'passed')

    def test_additional_second_pass_failure_stays_visible(self):
        result = summarize_quality(dict(status='passed'), dict(status='failed', failed_gates=['extra']))
        self.assertEqual(result['original_quality']['status'], 'passed')
        self.assertEqual(result['additional_cc2_quality']['failed_gates'], ['extra'])

    def test_quality_is_all_original_ten_domains_and_2890_samples(self):
        targets, domains = quality_inputs()
        self.assertEqual(len(targets), 10)
        self.assertEqual(sum(r['nx'] * r['ny'] for r in domains), 2890)
        self.assertTrue(all(r['nx'] == r['ny'] == 17 for r in domains))


if __name__ == '__main__':
    unittest.main()
