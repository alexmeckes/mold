"""Focused retained-source receipt and staged verification checks."""
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mold._legacy.mesh_author import build, revise
from mold._legacy.mesh_delivery import _hash
from mold._legacy.mesh_indexed import Parameter, Program, ring_solid
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_output import program_digest, verify_reopen, publish_pair


class PublicationTests(unittest.TestCase):
    def test_late_receipt_collision_rolls_back_only_ours(self):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            stage = root / 'stage'
            stage.mkdir()
            files = [stage / name for name in ('native', 'obj', 'receipt')]
            for path in files:
                path.write_text('staged')
            (root / 'receipt').write_text('existing')
            with self.assertRaises(FileExistsError):
                publish_pair(root, *files)
            self.assertEqual((root / 'receipt').read_text(), 'existing')
            self.assertFalse((root / 'native').exists())
            self.assertFalse((root / 'obj').exists())

    def test_concurrent_publish_has_one_complete_winner(self):
        from concurrent.futures import ThreadPoolExecutor
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            groups = []
            for index in range(2):
                stage = root / str(index)
                stage.mkdir()
                files = [stage / name for name in ('native', 'obj', 'receipt')]
                for path in files:
                    path.write_text(str(index))
                groups.append(files)
            def attempt(files):
                try:
                    publish_pair(root, *files)
                    return True
                except FileExistsError:
                    return False
            with ThreadPoolExecutor(2) as pool:
                self.assertEqual(sum(pool.map(attempt, groups)), 1)
            self.assertEqual(len({(root / name).read_text() for name in ('native', 'obj', 'receipt')}), 1)


class DigestTests(unittest.TestCase):
    def test_signed_zero_and_large_integers_are_distinct(self):
        self.assertNotEqual(program_digest({'v': -0.0}), program_digest({'v': 0.0}))
        self.assertNotEqual(program_digest({'id': 2**63}), program_digest({'id': 2**63+1}))
        self.assertEqual(program_digest({'a': 1, 'b': 2}), program_digest({'b': 2, 'a': 1}))


@unittest.skipUnless(os.environ.get('MESH_TEST_BINARY'), 'Set MESH_TEST_BINARY; uses explicit CPU reference')
class NativeReceiptTests(unittest.TestCase):
    def test_receipt_readonly_reopen_and_atomic_failure(self):
        binary = Path(os.environ['MESH_TEST_BINARY']).resolve()
        height = Parameter('height', 1, .5, 2)
        rows = [[(0,0,0), (2,0,0), (2,1,0), (0,1,0)],
                [(0,0,height), (2,0,height), (2,1,height), (0,1,height)]]
        program = Program().add('body', ring_solid(rows, side_triangles=True))
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            first = build(program, binary=binary, reference=True, receipt=True, out=root/'first')
            self.assertEqual(Path(first['paths']['receipt']).name, 'original-receipt.json')
            self.assertEqual(json.loads(Path(first['paths']['receipt']).read_text()), first)
            source = Path(first['paths']['native'])
            digest = _hash(source)
            with patch('mold._legacy.mesh_output.os.replace', wraps=os.replace) as promote:
                second = revise(source, {'height': 1.5}, binary=binary, reference=True,
                                verify=True, receipt=True, out=root/'second')
            promote.assert_called_once()
            self.assertEqual(promote.call_args.args[0].name, 'reopened.obj')
            self.assertEqual(promote.call_args.args[1].name, 'revised.obj')
            self.assertEqual(Path(second['paths']['receipt']).name, 'revised-receipt.json')
            self.assertEqual(json.loads(Path(second['paths']['receipt']).read_text()), second)
            for key in ('native', 'obj'):
                self.assertEqual(second['delivery_receipt']['sha256'][key], _hash(Path(second['paths'][key])))
                self.assertEqual(second['delivery_receipt']['expected_filenames'][key], Path(second['paths'][key]).name)
                self.assertTrue(Path(second['paths'][key]).stat().st_mode & 0o200)
            receipt = second['edit_receipt']
            self.assertEqual(receipt['source_sha256'], digest)
            self.assertEqual(receipt['parameters'], {'height': {'before': 1.0, 'after': 1.5}})
            self.assertTrue(receipt['unchanged_retained_program_fields'])
            self.assertTrue(second['verification']['submitted_export_from_second_fresh_process'])
            self.assertEqual(receipt['after_program_sha256'], second['verification']['retained_program_sha256'])
            native, obj = (Path(second['paths'][key]) for key in ('native', 'obj'))
            with Client(binary, reference=True) as client:
                client.call({'command': 'load', 'path': str(native), 'expected_revision': 0})
                before_stat = obj.stat()
                result = verify_reopen(client, native, obj)
                self.assertFalse(result['submitted_export_from_second_fresh_process'])
                self.assertEqual(before_stat, obj.stat())
            with patch('mold._legacy.mesh_author.verify_reopen', side_effect=ValueError('verification failed')):
                with self.assertRaisesRegex(ValueError, 'verification failed'):
                    revise(source, {'height': 1.5}, binary=binary, reference=True,
                           verify=True, out=root/'failed')
            self.assertFalse((root/'failed').exists())
            self.assertEqual(_hash(source), digest)
            native_digest, obj_digest = _hash(native), _hash(obj)
            with self.assertRaises(FileExistsError):
                revise(source, {'height': 1.5}, binary=binary, reference=True,
                       verify=True, receipt=True, out=root/'second')
            self.assertEqual((_hash(native), _hash(obj)), (native_digest, obj_digest))


if __name__ == '__main__':
    unittest.main()
