#!/usr/bin/env python3
"""Read-only revision comparison: exact JSON tests and existing CPU release integration."""
from copy import deepcopy
import hashlib
import json
import math
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
from mold._legacy.mesh_revision_compare import compare_revisions, _equal, compare_fields
from mold._legacy.mesh_dimension_edit import edit_dimension
from mold._legacy.mesh_drawing import build_drawing, compile_drawing
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import ProgramDocument

BINARY = Path(os.environ.get('MESH_TEST_BINARY', ROOT/'target/release/mesh-cli')).resolve()


def drawing():
    return dict(kind='simple_prism', dimensions={'w': 2},
                outline=[[0, 0], [{'parameter': 'w'}, 0],
                         [{'parameter': 'w'}, 1], [0, 1]],
                height=1, tolerance=1e-5, volume_tolerance=1e-4,
                max_triangles=32)


class ExactDiffTests(unittest.TestCase):
    def test_integer_identity_types_and_signed_zero(self):
        high = 2**63+1
        self.assertTrue(_equal(high, high))
        self.assertFalse(_equal(high, high+1))
        self.assertFalse(_equal(high, float(high)))
        self.assertFalse(_equal(True, 1))
        self.assertFalse(_equal(0, 0.0))
        self.assertFalse(_equal(-0.0, 0.0))
        before = {'id': high, 'position': -0.0}
        after = {'id': high+1, 'position': 0.0}
        result = compare_fields(before, after, max_changes=32)
        self.assertEqual(result['total_changes'], 2)
        self.assertEqual(result['changes'][0]['old'], high)
        self.assertEqual(result['changes'][0]['new'], high+1)
        self.assertEqual(math.copysign(1, result['changes'][1]['old']), -1)
        self.assertEqual(math.copysign(1, result['changes'][1]['new']), 1)

    def test_deterministic_truncation_still_counts_all_changes(self):
        before = {'z': [0, 1, 2], 'a': {'b': 1, 'a': 2}}
        after = {'a': {'a': 3, 'b': 4}, 'z': [5, 6, 7]}
        frozen = deepcopy((before, after))
        complete = compare_fields(before, after, max_changes=32)
        self.assertEqual(complete['total_changes'], 5)
        self.assertFalse(complete['truncated'])
        self.assertEqual([c['path'] for c in complete['changes']],
                         [['a', 'a'], ['a', 'b'], ['z', 0], ['z', 1], ['z', 2]])
        for limit in (0, 1, 2, 4):
            result = compare_fields(before, after, max_changes=limit)
            self.assertEqual(result['total_changes'], 5)
            self.assertTrue(result['changed'])
            self.assertTrue(result['truncated'])
            self.assertEqual(result['changes'], complete['changes'][:limit])
        self.assertEqual((before, after), frozen)
        self.assertEqual(compare_fields(dict(reversed(list(before.items()))), after, max_changes=2),
                         compare_fields(before, after, max_changes=2))

    def test_added_removed_empty_and_null_fields_are_not_omitted(self):
        result = compare_fields({'empty': {}, 'old': [None]}, {'empty': [], 'new': {'x': None}}, max_changes=32)
        self.assertEqual(result['total_changes'], 3)
        changes = {tuple(change['path']): change for change in result['changes']}
        self.assertEqual(changes[('empty',)]['kind'], 'replaced')
        added = changes[('new', 'x')]
        self.assertEqual((added['kind'], added['old_present'], added['new_present']),
                         ('added', False, True))
        self.assertNotIn('old', added)
        self.assertIsNone(added['new'])
        removed = changes[('old', 0)]
        self.assertEqual((removed['kind'], removed['old_present'], removed['new_present']),
                         ('removed', True, False))
        self.assertIsNone(removed['old'])
        self.assertNotIn('new', removed)

    def test_large_field_omissions_keep_presence_and_hash_evidence(self):
        old, new = 'a'*5000, 'é'*5000
        result = compare_fields({'payload': old}, {'payload': new})
        change = result['changes'][0]
        self.assertTrue(change['old_present'])
        self.assertTrue(change['new_present'])
        for field, value in [('old', old), ('new', new)]:
            raw = json.dumps(value, ensure_ascii=True, separators=(',', ':')).encode('utf-8')
            self.assertNotIn(field, change)
            self.assertTrue(change[field+'_omitted'])
            self.assertEqual(change[field+'_summary']['json_bytes'], len(raw))
            self.assertEqual(change[field+'_summary']['sha256'], hashlib.sha256(raw).hexdigest())
        self.assertLess(len(json.dumps(result)), 2000)

    def test_large_paths_are_explicitly_omitted(self):
        key = 'key'*2000
        result = compare_fields({key: 1}, {key: 2})
        change = result['changes'][0]
        raw = json.dumps([key], ensure_ascii=True, separators=(',', ':')).encode('utf-8')
        self.assertNotIn('path', change)
        self.assertTrue(change['path_omitted'])
        self.assertEqual(change['path_summary']['json_bytes'], len(raw))
        self.assertEqual(change['path_summary']['sha256'], hashlib.sha256(raw).hexdigest())
        self.assertEqual((change['old'], change['new']), (1, 2))

    def test_non_json_nonfinite_cycles_and_excess_depth_reject(self):
        cycle = []
        cycle.append(cycle)
        deep = None
        for _ in range(130):
            deep = [deep]
        for bad in (float('nan'), float('inf'), {1: 'bad-key'}, (1, 2), cycle, deep):
            with self.subTest(kind=type(bad).__name__), self.assertRaises((TypeError, ValueError)):
                compare_fields(bad, None)

    def test_invalid_limits_fail_before_opening_inputs(self):
        for limit in (-1, True, 1.5, 4097, None):
            with self.subTest(limit=limit), self.assertRaises((TypeError, ValueError)):
                compare_revisions('missing-before', 'missing-after', binary=BINARY,
                                  reference=True, max_changes=limit)


class NativeCompareTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not BINARY.is_file():
            raise unittest.SkipTest('existing release CLI required; no Rust build performed')
        local = ROOT/'artifacts/local'
        local.mkdir(exist_ok=True)
        cls.temp = tempfile.TemporaryDirectory(dir=local, prefix='revision-compare-')
        cls.addClassCleanup(cls.temp.cleanup)
        cls.directory = Path(cls.temp.name)
        cls.options = dict(binary=BINARY, reference=True)
        cls.original = build_drawing(drawing(), parameter_bounds={'w': {'min': 1.8, 'max': 2.2}},
                                     out=cls.directory/'original', **cls.options)
        cls.before = Path(cls.original['paths']['native'])
        cls.revised = edit_dimension(cls.before, name='w', expected=2, value=2.1,
                                     out=cls.directory/'revised', **cls.options)
        cls.after = Path(cls.revised['paths']['native'])

    def test_retained_edit_reports_native_identity_target_locality_and_no_writes(self):
        before_bytes, after_bytes = self.before.read_bytes(), self.after.read_bytes()
        siblings = sorted(str(p.relative_to(self.directory)) for p in self.directory.rglob('*'))
        report = compare_revisions(self.before, self.after, **self.options)
        self.assertIn('reference', report['before']['executor'].lower())
        self.assertFalse(report['program_base']['compared'])
        self.assertTrue(report['limitations'])
        self.assertEqual(report['before']['document_id'], self.original['document_id'])
        self.assertEqual(report['after']['document_id'], self.original['document_id'])
        self.assertEqual(report['before']['revision'], self.original['revision'])
        self.assertEqual(report['after']['revision'], self.revised['revision'])
        self.assertEqual(report['before']['sha256'], hashlib.sha256(before_bytes).hexdigest())
        self.assertEqual(report['after']['sha256'], hashlib.sha256(after_bytes).hexdigest())
        changes = report['program']['changes']
        self.assertEqual(len(changes), 1)
        self.assertEqual(changes[0]['path'], ['parameters', 'w', 'value'])
        self.assertEqual((changes[0]['old'], changes[0]['new']), (2.0, 2.1))
        self.assertEqual(report['program']['total_changes'], 1)
        target_changes = report['dimension_target']['changes']
        self.assertEqual(len(target_changes), 1)
        self.assertEqual(target_changes[0]['path'], ['dimensions', 'w'])
        self.assertEqual((target_changes[0]['old'], target_changes[0]['new']), (2, 2.1))
        self.assertEqual(self.before.read_bytes(), before_bytes)
        self.assertEqual(self.after.read_bytes(), after_bytes)
        self.assertEqual(sorted(str(p.relative_to(self.directory)) for p in self.directory.rglob('*')),
                         siblings)
        json.dumps(report, allow_nan=False)

    def test_distinct_documents_equal_revisions_and_reversed_order_reject(self):
        for before, after in ((self.after, self.before), (self.before, self.before)):
            with self.subTest(before=before, after=after), self.assertRaises(ValueError):
                compare_revisions(before, after, **self.options)
        other = build_drawing(drawing(), parameter_bounds={'w': {'min': 1.8, 'max': 2.2}},
                              out=self.directory/'other', **self.options)
        with self.assertRaises(ValueError):
            compare_revisions(other['paths']['native'], self.after, **self.options)

    def test_quality_policy_change_and_stale_target_are_reported_separately(self):
        changed = self.directory/'changed-policy.json'
        stale = self.directory/'stale-target.json'
        with Client(BINARY, reference=True) as client:
            document = ProgramDocument(client)
            document.load(self.before)
            document.set_parameters(w=2.1)
            document.save(stale)
            target = drawing()
            target['dimensions']['w'] = 2.1
            target['tolerance'] = 2e-5
            client.call(dict(command='save_with_dimension_target', path=str(changed),
                             expected_revision=document.inspect()['revision'], target=target))
        report = compare_revisions(self.before, changed, **self.options)
        self.assertEqual([c['path'] for c in report['dimension_target']['changes']],
                         [['dimensions', 'w'], ['tolerance']])
        stale_report = compare_revisions(self.before, stale, **self.options)
        self.assertFalse(stale_report['dimension_target']['changed'])
        self.assertFalse(stale_report['after']['dimension_target_stamp']['current'])
        self.assertTrue(stale_report['before']['dimension_target_stamp']['current'])

    def test_absent_optional_target_is_explicit(self):
        before, after = self.directory/'no-target-before.json', self.directory/'no-target-after.json'
        with Client(BINARY, reference=True) as client:
            document = ProgramDocument(client)
            document.build(compile_drawing(drawing(), parameter_bounds={'w': {'min': 1.8, 'max': 2.2}}))
            document.save(before)
            document.set_parameters(w=2.1)
            document.save(after)
        report = compare_revisions(before, after, **self.options)
        self.assertFalse(report['dimension_target']['changed'])
        self.assertEqual(report['dimension_target']['total_changes'], 0)
        for name in ('before', 'after'):
            self.assertEqual(report[name]['dimension_target_stamp'],
                             dict(target_revision=None, present=False, current=False))

    def test_source_change_during_load_rejects(self):
        from mold._legacy import mesh_revision_compare as comparator
        source = self.directory/'racing-source.json'
        source.write_bytes(self.before.read_bytes())
        original_read = comparator._read
        def racing_read(path, binary, reference):
            result = original_read(path, binary, reference)
            if path == source.resolve():
                source.write_bytes(source.read_bytes()+b'\n')
            return result
        with patch.object(comparator, '_read', side_effect=racing_read):
            with self.assertRaisesRegex(ValueError, 'changed during'):
                compare_revisions(source, self.after, **self.options)

    def test_directories_special_files_and_oversized_inputs_reject(self):
        oversized = self.directory/'oversized.json'
        with oversized.open('wb') as stream:
            stream.truncate(64*1024*1024+1)
        paths = [self.directory, oversized]
        if hasattr(os, 'mkfifo'):
            fifo = self.directory/'fifo'
            os.mkfifo(fifo)
            paths.append(fifo)
        for path in paths:
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, 'regular file|byte limit'):
                compare_revisions(path, self.after, **self.options)

    def test_public_export_and_zero_limit(self):
        import mesh
        self.assertIs(mesh.compare_revisions, compare_revisions)
        report = compare_revisions(self.before, self.after, max_changes=0, **self.options)
        for domain in ('program', 'dimension_target'):
            self.assertEqual(report[domain]['changes'], [])
            self.assertEqual(report[domain]['total_changes'], 1)
            self.assertTrue(report[domain]['truncated'])


if __name__ == '__main__':
    unittest.main()
