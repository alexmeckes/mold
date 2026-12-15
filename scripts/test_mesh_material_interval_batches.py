"""Frozen Python oracle tests for shared-budget material probe batches."""
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
sys.path.insert(0, str(Path(__file__).resolve().parent / 'oracles'))
from python_export_checks import mesh_material_intervals as material
from test_mesh_material_intervals import cuboid, probe


class MaterialIntervalBatchTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.path = Path(self.directory.name) / 'cube.obj'
        vertices, triangles = cuboid()
        self.path.write_text(
            ''.join('v ' + ' '.join(map(str, point)) + '\n' for point in vertices)
            + ''.join('f ' + ' '.join(str(i + 1) for i in face) + '\n'
                      for face in triangles))

    def probes(self, count, *, center=False):
        return {f'probe_{i}': probe(at=(.5, .5) if center else (.271, .613),
                                    expected=[[0, 1]]) for i in range(count)}

    def check(self, probes):
        return material.check_material_intervals_batched(self.path, probes, tolerance=0)

    def test_41_and_81_match_legacy_manual_batches_and_read_once(self):
        for count in (41, 81):
            with self.subTest(count=count):
                probes = self.probes(count)
                items = list(probes.items())
                expected = {}
                for start in range(0, count, 32):
                    expected.update(material.check_material_intervals(
                        self.path, dict(items[start:start + 32]), tolerance=0)['probes'])
                with patch.object(material, 'read_obj', wraps=material.read_obj) as reader:
                    report = self.check(probes)
                reader.assert_called_once_with(self.path)
                self.assertTrue(report['ok'])
                self.assertEqual(report['probes'], expected)
                self.assertEqual(report['probe_count'], count)
                self.assertEqual(report['batch_size'], 32)
                self.assertEqual(report['batch_count'], (count + 31) // 32)
                self.assertEqual([name for batch in report['batches']
                                  for name in batch['probe_names']], list(probes))
                self.assertTrue(all(batch['probe_count'] <= 32 and batch['ok']
                                    for batch in report['batches']))
                self.assertEqual(report['self_intersections'], 'not_checked')
                self.assertEqual(report['orientation'], 'checked_along_probes_only')
                json.dumps(report, allow_nan=False)

    def test_later_mismatch_preserves_all_evidence(self):
        probes = self.probes(81)
        probes['probe_40']['expected'] = [[0, .9]]
        report = self.check(probes)
        self.assertFalse(report['ok'])
        self.assertEqual(len(report['probes']), 81)
        self.assertEqual([batch['ok'] for batch in report['batches']], [True, False, True])
        self.assertEqual(report['probes']['probe_40']['actual'], [[0, 1]])
        self.assertFalse(report['probes']['probe_40']['ok'])

    def test_invalid_late_input_rejects_before_reading_obj(self):
        for invalid in ({'axis': 'Q', 'at': [0, 0]},
                        {'axis': 'Z', 'at': [0, 0], 'expected': [[1, 0]]}):
            probes = self.probes(81)
            probes['probe_80'] = invalid
            with patch.object(material, 'read_obj') as reader:
                with self.assertRaises(ValueError):
                    self.check(probes)
                reader.assert_not_called()

    def test_global_expected_interval_budget(self):
        # Each 32-probe batch fits, but their combined expected list does not.
        with patch.object(material, 'MAX_INTERVALS', 32):
            with patch.object(material, 'read_obj') as reader:
                with self.assertRaisesRegex(ValueError, 'expected interval budget'):
                    self.check(self.probes(33))
                reader.assert_not_called()

    def test_global_probe_triangle_budget(self):
        with patch.object(material, 'MAX_PROBE_TRIANGLE_TESTS', 32 * 12):
            self.assertTrue(self.check(self.probes(32))['ok'])
            with self.assertRaisesRegex(ValueError, 'probe/triangle test budget'):
                self.check(self.probes(33))

    def test_global_exact_candidate_budget(self):
        budget = {'exact': 0, 'sectors': 0}
        vertices, triangles = material.read_obj(self.path)
        material._line_intervals(vertices, triangles, 2, [.271, .613], budget)
        with patch.object(material, 'MAX_EXACT_TRIANGLE_TESTS', budget['exact'] * 32):
            self.assertTrue(self.check(self.probes(32))['ok'])
            with self.assertRaisesRegex(ValueError, 'exact candidate triangle budget'):
                self.check(self.probes(33))

    def test_global_sector_budget(self):
        # Measure the unchanged fan algorithm's work, then cap at 32 probes.
        budget = {'exact': 0, 'sectors': 0}
        vertices, triangles = material.read_obj(self.path)
        material._line_intervals(vertices, triangles, 2, [.5, .5], budget)
        self.assertGreater(budget['sectors'], 0)
        with patch.object(material, 'MAX_SECTOR_TESTS', budget['sectors'] * 32):
            self.assertTrue(self.check(self.probes(32, center=True))['ok'])
            with self.assertRaisesRegex(ValueError, 'boundary fan sector budget'):
                self.check(self.probes(33, center=True))

    def test_query_only_and_batched_count_bounds(self):
        probes = self.probes(41)
        probes['probe_40'].pop('expected')
        self.assertTrue(self.check(probes)['ok'])
        for probes in ({}, self.probes(1025), [], None):
            with self.assertRaises(ValueError):
                self.check(probes)

    def test_legacy_33_probes_still_reject(self):
        with self.assertRaisesRegex(ValueError, '1 to 32'):
            material.check_material_intervals(self.path, self.probes(33), tolerance=0)


if __name__ == '__main__':
    unittest.main()
