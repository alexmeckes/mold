import copy
import unittest
from verify_precise_dimensional_control import RETAINED, effective_fixture, request, assert_restored_source
from verify_full_profile_junctions import read


class ControlRunnerTests(unittest.TestCase):
    def test_nominal_dimensions_stay_unchanged_except_explicit_mapping_policy(self):
        original = read(RETAINED / 'input-fixture.json.gz')
        before = copy.deepcopy(original)
        effective = effective_fixture(original, False)
        self.assertEqual(original, before)
        self.assertEqual([i['blend_length'] for i in effective['params']['incoming']], [2.] * 3)
        expected = copy.deepcopy(before)
        expected['params'].update(background_mapping='normal_offset', background_normal='area_weighted_geometric')
        self.assertEqual(effective, expected)

    def test_small_motion_requires_explicit_switch_and_is_only_blend_change(self):
        original = read(RETAINED / 'input-fixture.json.gz')
        nominal = effective_fixture(original, False)
        small = effective_fixture(original, True)
        self.assertEqual([i['blend_length'] for i in small['params']['incoming']], [1024.] * 3)
        for incoming in small['params']['incoming']:
            incoming['blend_length'] = 2.
        self.assertEqual(small, nominal)

    def test_changed_nominal_fixture_cannot_silently_be_relabelled(self):
        original = read(RETAINED / 'input-fixture.json.gz')
        original['params']['incoming'][0]['blend_length'] = 1024.
        with self.assertRaises(AssertionError):
            effective_fixture(original, False)

    def test_undo_may_preserve_highwater_but_cannot_change_source(self):
        source = dict(vertices={'1': [.1, 0., 0.]}, next_id=2)
        restored = copy.deepcopy(source)
        restored['next_id'] = 10
        assert_restored_source(restored, source)
        with self.assertRaisesRegex(AssertionError, 'highwater'):
            assert_restored_source(restored, source, min_next_id=11)
        restored['vertices']['1'][0] += 1e-12
        with self.assertRaises(AssertionError):
            assert_restored_source(restored, source)
        restored = copy.deepcopy(source)
        restored['next_id'] = 1
        with self.assertRaisesRegex(AssertionError, 'highwater'):
            assert_restored_source(restored, source)

    def test_request_uses_count_checked_target_and_current_revision(self):
        class Client:
            def call(self, value):
                self.command = value
                return {'revision': 7}
        client = Client()
        target = dict(source=dict(kind='named', name='patch'), entity_kind='face', min_count=5, max_count=5)
        value = request(client, target, {'max_motion': .25}, 'fresh-width')
        self.assertEqual(client.command, {'command': 'precise_inspect'})
        self.assertEqual(value['command'], 'precise_prepare')
        self.assertEqual(value['expected_revision'], 7)
        self.assertEqual(value['commands'][0]['target'], target)
        self.assertEqual(value['commands'][0]['operation']['params'], {'max_motion': .25})


if __name__ == '__main__':
    unittest.main()
