#!/usr/bin/env python3
"""Runner guards must reject changes to the immutable original workflow."""
import copy
import unittest
import tempfile
import json
import math
from pathlib import Path
from verify_precise_dimensional_panel import (
    RETAINED, ROOT, compare_snapshots, frozen_inputs, quality_domains, validate_inputs, widened_legacy_source, assert_precise_import, original_coarse_proof, supports_precise_subdivision)
from verify_full_profile_junctions import read


class PrecisePanelRunnerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.fixture, cls.program, cls.hashes = frozen_inputs()
        cls.source = read(RETAINED / 'original/source.mesh.json.gz')
        cls.witnesses = read(ROOT / 'docs/examples/full-profile-junction-witnesses.json')['sections']

    def test_exact_retained_inputs_have_complete_coverage_and_hashes(self):
        self.assertEqual(len(self.fixture['faces']), 242)
        self.assertEqual(sum(len(w['positions']) for w in self.witnesses), 45)
        self.assertEqual(len(self.hashes), 8)
        self.assertTrue(all(len(value) == 64 for value in self.hashes.values()))

    def test_quality_domains_remain_all_ten_original_17_by_17_grids(self):
        quality = quality_domains()
        self.assertEqual(quality['required_samples'], 2890)
        self.assertTrue(quality['subdivision_required'])
        self.assertEqual(len(quality['domains']), 10)

    def test_legacy_short_decimal_is_widened_from_stored_f32_bits(self):
        source = dict(vertices={'1': [.1, -.1, 1.]}, faces={'2': {'material': 1}},
                      game_attributes={'weights': [.1]})
        before = copy.deepcopy(source)
        widened = widened_legacy_source(source)
        self.assertEqual(widened['vertices']['1'][0], 0.10000000149011612)
        self.assertNotEqual(widened['vertices']['1'][0], source['vertices']['1'][0])
        self.assertEqual(widened['faces'], source['faces'])
        self.assertEqual(widened['game_attributes'], source['game_attributes'])
        self.assertEqual(source, before)

    def test_import_comparison_checks_signed_zero_bits(self):
        expected = dict(vertices={'1': [-0., .1, 1.]})
        actual = copy.deepcopy(expected)
        actual['vertices']['1'][0] = 0.
        with self.assertRaisesRegex(AssertionError, 'position bits'):
            assert_precise_import(actual, expected)

    def test_import_comparison_checks_attribute_signed_zero_bits(self):
        expected = dict(vertices={}, faces={'2': dict(corner_uvs=[[-0., 1.]])})
        actual = copy.deepcopy(expected)
        actual['faces']['2']['corner_uvs'][0][0] = 0.
        with self.assertRaisesRegex(AssertionError, 'non-position payload'):
            assert_precise_import(actual, expected)

    def test_native_coarse_proof_requires_every_original_target_bit(self):
        catalog = read(RETAINED / 'coarse/catalog.json.gz')
        audit = dict(coarse_targets={str(row['vertex']): row['ideal'] for row in catalog['targets']},
                     coarse_scale=catalog['scale'])
        with tempfile.TemporaryDirectory(prefix='test-precise-native-', dir=ROOT / 'artifacts/local') as directory:
            native = Path(directory) / 'native.json'
            write = lambda: native.write_text(json.dumps(dict(payload=dict(history=[dict(commands=[dict(command='apply_to_target',operation=dict(kind='dimensional_profile_junction'))],plans=[dict(audit=audit)],receipt=dict(provenance=[dict(operation_index=0)]))]))))
            write()
            self.assertEqual(original_coarse_proof(native)['target_count'], 208)
            key = next(iter(audit['coarse_targets']))
            audit['coarse_targets'][key][0] = math.nextafter(audit['coarse_targets'][key][0], math.inf)
            write()
            with self.assertRaisesRegex(AssertionError, 'ideal bits changed'):
                original_coarse_proof(native)

    def test_coarse_proof_tracks_dimensional_command_plan_correspondence(self):
        catalog = read(RETAINED / 'coarse/catalog.json.gz')
        audit = dict(coarse_targets={str(row['vertex']): row['ideal'] for row in catalog['targets']}, coarse_scale=catalog['scale'])
        other = copy.deepcopy(audit)
        key = next(iter(other['coarse_targets']))
        other['coarse_targets'][key][0] = math.nextafter(other['coarse_targets'][key][0], math.inf)
        entry = dict(commands=[dict(command='select_target'),
            dict(command='apply_to_target', operation=dict(kind='dimensional_profile_junction')),
            dict(command='apply_to_target', operation=dict(kind='subdivision_constrained_fair'))],
            plans=[dict(audit=audit),dict(audit=other)],
            receipt=dict(provenance=[dict(operation_index=1),dict(operation_index=2)]))
        with tempfile.TemporaryDirectory(prefix='test-precise-native-', dir=ROOT / 'artifacts/local') as directory:
            native = Path(directory) / 'native.json'
            write = lambda: native.write_text(json.dumps(dict(payload=dict(history=[entry]))))
            write()
            self.assertEqual(original_coarse_proof(native)['target_count'],208)
            entry['receipt']['provenance'][0]['operation_index']=0
            write()
            with self.assertRaisesRegex(AssertionError,'provenance mismatch'): original_coarse_proof(native)
            entry['receipt']['provenance'][0]['operation_index']=1
            entry['commands'][2]['operation']['kind']='dimensional_profile_junction'
            write()
            with self.assertRaisesRegex(AssertionError,'exactly one dimensional'): original_coarse_proof(native)

    def test_subdivision_requires_explicit_precise_capability(self):
        self.assertFalse(supports_precise_subdivision(dict(operations=['subdivide'])))
        self.assertFalse(supports_precise_subdivision(dict(precise_geometry=dict(subdivision=False, operations=['subdivide']))))
        self.assertTrue(supports_precise_subdivision(dict(precise_geometry=dict(subdivision=True, operations=['subdivide']))))

    def test_native_metadata_compares_stored_f32_bits_across_decimal_forms(self):
        expected = dict(vertices={}, game_attributes=dict(colors={'1': [[0.11999999731779099, 0., 0., 1.]]}))
        actual = copy.deepcopy(expected)
        actual['game_attributes']['colors']['1'][0][0] = .12
        assert_precise_import(actual, expected)
        actual['game_attributes']['colors']['1'][0][0] = 0.12000000476837158
        with self.assertRaisesRegex(AssertionError, 'non-position payload'):
            assert_precise_import(actual, expected)

    def test_changed_source_coordinates_reject(self):
        source = copy.deepcopy(self.source)
        key = next(iter(source['vertices']))
        source['vertices'][key][0] += 1e-9
        with self.assertRaisesRegex(AssertionError, 'source mismatch'):
            validate_inputs(self.fixture, self.program, source, self.witnesses)

    def test_shortened_target_rejects(self):
        fixture = copy.deepcopy(self.fixture)
        fixture['faces'].pop()
        with self.assertRaises(AssertionError):
            validate_inputs(fixture, self.program, self.source, self.witnesses)

    def test_removed_physical_band_rejects_even_when_program_matches(self):
        fixture, program = copy.deepcopy(self.fixture), copy.deepcopy(self.program)
        fixture['params']['incoming'][0]['bands']['spans'].pop()
        program['steps'][-1]['action']['operation']['params'] = fixture['params']
        with self.assertRaisesRegex(AssertionError, 'physical bands'):
            validate_inputs(fixture, program, self.source, self.witnesses)

    def test_snapshot_comparison_is_exact_not_toleranced(self):
        modified = copy.deepcopy(self.source)
        key = next(iter(modified['vertices']))
        modified['vertices'][key][0] += 1e-12
        with self.assertRaisesRegex(AssertionError, 'snapshot differs'):
            compare_snapshots(self.source, modified)
        self.assertTrue(compare_snapshots(self.source, self.source)['exact'])
        with self.assertRaisesRegex(AssertionError, 'snapshot differs'):
            compare_snapshots(dict(vertices={'1': [-0., 1., 2.]}), dict(vertices={'1': [0., 1., 2.]}))


if __name__ == '__main__':
    unittest.main()
