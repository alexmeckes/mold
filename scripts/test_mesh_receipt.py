"""Receipt byte matching, recorded evidence validation and hostile sibling paths."""
from copy import deepcopy
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
from mesh import check_delivery_receipt
from mold._legacy.mesh_obj_check import check_obj
from mold._legacy.mesh_receipt import MAX_RECEIPT_BYTES


class ReceiptTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.addCleanup(self.scratch.cleanup)
        self.directory = Path(self.scratch.name)

    def make(self, *, revised=False, source_edit=False, checks=True):
        names = {'native': 'revised-native.mesh.json' if revised else 'native.mesh.json',
                 'obj': 'revised.obj' if revised else 'model.obj',
                 'receipt': 'revised-receipt.json' if revised else 'original-receipt.json'}
        # The checker deliberately does not interpret these native bytes.
        (self.directory/names['native']).write_text('{"fixture":"native bytes"}')
        obj = self.directory/names['obj']
        obj.write_text('v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\n'
                       'f 1 3 2\nf 1 2 4\nf 2 3 4\nf 3 1 4\n')
        topology = check_obj(obj)
        self.assertTrue(topology['ok'])
        digest = lambda name: hashlib.sha256((self.directory/name).read_bytes()).hexdigest()
        identity = {'document_id': 'fixture-document', 'revision': 2 if revised else 1}
        report = {**identity, 'paths': {key: '/historical/unavailable/'+name for key,name in names.items()},
                  'delivery_receipt': {'schema': 'mesh_source_edit_delivery_v1' if source_edit else 'mesh_author_delivery_v1',
                      'expected_filenames': names, 'sha256': {key: digest(names[key]) for key in ('native', 'obj')}},
                  'verification': {**identity, 'backend': 'explicit-reference', 'adapter': None,
                      'reproducible_export_bytes': True, 'submitted_export_from_second_fresh_process': True,
                      'export_sha256': digest(names['obj']), 'retained_program_sha256': 'a'*64,
                      'obj_topology': topology}}
        if not source_edit:
            report.update(ok=True, mesh={'vertices': 4, 'triangles': 4, 'components': 1,
                'boundary_edges': 0, 'boundary_loop_count': 0, 'euler_characteristic': 2})
        if checks:
            report['checks'] = {**identity, 'ok': True, 'measurements': {
                'components': 1, 'triangles': 4, 'boundary_edges': 0, 'boundary_loop_count': 0,
                'euler_characteristic': 2, 'signed_volume_m3': 1/6, 'samples': {}}}
            report['export_checks'] = {'panels': {'ok': True, 'source': 'caller_face_loops',
                                                  'tolerance': 1e-6, 'issues': [], 'obj': topology}}
        if revised:
            report['edit_receipt'] = {**identity, 'input_revision': 1, 'output_revision': 2,
                'source_sha256': 'b'*64, 'before_program_sha256': 'c'*64, 'after_program_sha256': 'a'*64,
                'unchanged_retained_program_fields': True, 'program_digest_scope': 'inspected_program_definition'}
            if source_edit:
                report.update(changed_step_count=1, changed_field_count=1, selected_vertex_count=1)
                report['edit_receipt']['changes'] = [{'step': 'cage', 'field': 'vertices', 'count': 1}]
            else:
                report['edit_receipt']['parameters'] = {'height': {'before': 1, 'after': 2}}
        path = self.directory/names['receipt']
        path.write_text(json.dumps(report))
        return path, report

    def test_original_parameter_revision_and_source_edit(self):
        for revised, source_edit, checks in ((False, False, True), (True, False, True),
                                              (True, True, False), (True, True, True)):
            path, _ = self.make(revised=revised, source_edit=source_edit, checks=checks)
            before = {p.name: (p.read_bytes(), p.stat().st_mtime_ns) for p in self.directory.iterdir()}
            with patch('mold._legacy.mesh_kernel.Client', side_effect=AssertionError('engine forbidden')):
                result = check_delivery_receipt(path)
            self.assertTrue(result['ok'])
            self.assertFalse(result['receipt_authenticated'])
            self.assertFalse(result['recorded_reopen']['executed_now'])
            self.assertEqual(result['scope'], 'digest_match_against_supplied_record')
            self.assertEqual(result['recorded_topology']['euler_characteristic'], 2)
            self.assertEqual(result['recorded_checks']['native'] is not None, checks)
            self.assertEqual(result['recorded_edit_locality'] is not None, revised)
            self.assertEqual(before, {p.name: (p.read_bytes(), p.stat().st_mtime_ns) for p in self.directory.iterdir()})

    def test_changed_bytes_return_both_hashes_and_failed_cli_status(self):
        path, report = self.make()
        native = self.directory/report['delivery_receipt']['expected_filenames']['native']
        native.write_text('changed')
        result = check_delivery_receipt(path)
        self.assertFalse(result['ok'])
        self.assertEqual(result['matches'], {'native': False, 'obj': True})
        self.assertEqual(result['issues'], ['native_sha256_mismatch'])
        env = dict(os.environ, PYTHONPATH=str(ROOT/'sdk/python'))
        command = [sys.executable, '-m', 'mesh', 'check-receipt', '--receipt', str(path)]
        completed = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, text=True)
        self.assertEqual(completed.returncode, 1)
        self.assertEqual(json.loads(completed.stdout)['matches'], result['matches'])

    def test_missing_symlink_and_special_files_reject(self):
        for kind in ('missing', 'symlink', 'fifo', 'directory'):
            with self.subTest(kind=kind):
                path, report = self.make()
                native = self.directory/report['delivery_receipt']['expected_filenames']['native']
                native.unlink()
                if kind == 'symlink':
                    try:
                        native.symlink_to(path)
                    except OSError as error:
                        if getattr(error, 'winerror', None) == 1314:
                            self.skipTest('symlink creation unavailable without privilege on Windows')
                        raise
                elif kind == 'fifo':
                    if not hasattr(os, 'mkfifo'):
                        self.skipTest('mkfifo unavailable on this platform')
                    os.mkfifo(native)
                elif kind == 'directory':
                    native.mkdir()
                try:
                    with self.assertRaises(ValueError):
                        check_delivery_receipt(path)
                finally:
                    if native.is_dir():
                        native.rmdir()
                    elif native.is_symlink() or native.exists():
                        native.unlink()

    def test_bad_or_stale_evidence_rejects(self):
        path, original = self.make(revised=True, source_edit=True)
        mutations = [lambda r: r.pop('verification'),
            lambda r: r['verification'].update(export_sha256='0'*64),
            lambda r: r['verification'].update(revision=1),
            lambda r: r['verification'].update(submitted_export_from_second_fresh_process=False),
            lambda r: r['verification']['obj_topology'].update(ok=False),
            lambda r: r['verification']['obj_topology'].update(issues=[{'code': 'bad'}]),
            lambda r: r['checks'].update(revision=1),
            lambda r: r['checks']['measurements'].update(triangles=99),
            lambda r: r['export_checks']['panels'].update(ok=False),
            lambda r: r['delivery_receipt'].update(schema='unknown'),
            lambda r: r['delivery_receipt']['expected_filenames'].update(native='../outside'),
            lambda r: r['paths'].update(native='/tmp/wrong.mesh.json'),
            lambda r: r['delivery_receipt']['sha256'].update(native=True),
            lambda r: r['edit_receipt'].update(after_program_sha256='d'*64),
            lambda r: r.pop('edit_receipt')]
        for mutate in mutations:
            report = deepcopy(original)
            mutate(report)
            path.write_text(json.dumps(report))
            with self.subTest(mutation=mutate), self.assertRaises(ValueError):
                check_delivery_receipt(path)

    def test_relocated_relative_and_windows_recorded_paths(self):
        path, report = self.make()
        names = report['delivery_receipt']['expected_filenames']
        for prefix in ('../old-location/', 'C:\\old-location\\'):
            report['paths'] = {key: prefix+name for key,name in names.items()}
            path.write_text(json.dumps(report))
            with patch('mold._legacy.mesh_receipt.os.O_NOFOLLOW', 0, create=True):
                self.assertTrue(check_delivery_receipt(path)['ok'])

    def test_json_limits_duplicate_nonfinite_and_receipt_symlink(self):
        path, _ = self.make()
        for data in ('{"x":1,"x":2}', '{"x":NaN}', '{"x":1e999}', '['*1000+'0'+']'*1000):
            path.write_text(data)
            with self.subTest(data=data[:30]), self.assertRaises(ValueError):
                check_delivery_receipt(path)
        with path.open('wb') as stream:
            stream.truncate(MAX_RECEIPT_BYTES+1)
        with self.assertRaisesRegex(ValueError, 'byte limit'):
            check_delivery_receipt(path)
        path.unlink()
        try:
            path.symlink_to(self.directory/'native.mesh.json')
        except OSError as error:
            if getattr(error, 'winerror', None) == 1314:
                self.skipTest('symlink creation unavailable without privilege on Windows')
            raise
        with self.assertRaises(ValueError):
            check_delivery_receipt(path)

    def test_existing_real_deliveries_when_available(self):
        # Optional local evidence exercises real varied publisher receipts without
        # running an engine, altering artifacts, or requiring them in a checkout.
        cases = [ROOT/'artifacts/local/confirm4-_vb7zc6k/c01/kernel/initial/original-receipt.json',
                 ROOT/'artifacts/local/confirm4-_vb7zc6k/c02/kernel/edit/revised-receipt.json',
                 ROOT/'artifacts/local/batch-moves-5n4zmcsq/c03/kernel/edit/revised-receipt.json']
        if not all(path.is_file() for path in cases):
            self.skipTest('local prior-delivery evidence unavailable')
        for path in cases:
            with self.subTest(path=path):
                self.assertTrue(check_delivery_receipt(path)['ok'])


if __name__ == '__main__':
    unittest.main()
