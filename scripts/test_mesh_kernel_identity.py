"""Lean SDK identity/recovery tests with an in-memory transport; no Rust build."""
import io
import json
from pathlib import Path
import queue
import sys
import threading
from types import SimpleNamespace
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
from mold._legacy.mesh_kernel import Client, KernelError, RequestTimeout


def client():
    c = Client.__new__(Client)
    c.timeout = 0
    c.revision = None
    c._ordinary_identity = None
    c._session_mode = 'ordinary'
    c._lock = threading.Lock()
    c._send_generation = 0
    c._responses = queue.Queue()
    c._pending = None
    c._closed = False
    c._descriptions = {}
    c._process = SimpleNamespace(stdin=io.BytesIO())
    return c


def answer(c, identity='A', revision=0, **fields):
    c._responses.put({'ok': True, 'result': dict(document_id=identity, revision=revision, **fields)})


def sent(c):
    return [json.loads(line) for line in c._process.stdin.getvalue().splitlines()]


class IdentityTests(unittest.TestCase):
    def test_legacy_inspect_and_revision_request_are_unchanged_and_cache_is_detached(self):
        c = client()
        answer(c)
        self.assertEqual(c._revision(), 0)
        self.assertEqual(sent(c), [{'command': 'inspect'}])
        snapshot = c.identity()
        self.assertEqual(snapshot, {'document_id': 'A', 'revision': 0})
        snapshot['document_id'] = 'mutated'
        self.assertEqual(c.document_id, 'A')
        self.assertEqual(len(sent(c)), 1)
        answer(c)
        c.inspect(detail='full')
        self.assertEqual(sent(c)[-1], {'command': 'inspect', 'detail': 'full'})
        answer(c, revision=1)
        self.assertEqual(c.identity(refresh=True), {'document_id': 'A', 'revision': 1})
        self.assertEqual(sent(c)[-1], {'command': 'inspect', 'detail': 'compact'})

    def test_explicit_identity_bootstrap_is_the_only_new_protocol_dependency(self):
        c = client()
        answer(c)
        self.assertEqual(c.identity(), {'document_id': 'A', 'revision': 0})
        self.assertEqual(sent(c), [{'command': 'inspect', 'detail': 'compact'}])
        with self.assertRaises(ValueError):
            c.inspect(detail='invalid')
        self.assertEqual(len(sent(c)), 1)

    def test_same_revision_replacement_and_rejected_load_reacquire_real_identity(self):
        c = client()
        answer(c)
        c.inspect()
        answer(c, identity='B')
        c.call({'command': 'load', 'path': 'b.json', 'expected_revision': 0, 'detail': 'compact'})
        self.assertEqual(c.identity(), {'document_id': 'B', 'revision': 0})
        c._responses.put({'ok': False, 'revision': 0, 'error': 'rejected load'})
        with self.assertRaises(KernelError):
            c.call({'command': 'load', 'path': 'bad.json', 'expected_revision': 8})
        self.assertIsNone(c.document_id)
        answer(c, identity='B')
        self.assertEqual(c.identity(), {'document_id': 'B', 'revision': 0})
        c._responses.put({'ok': False, 'revision': 0, 'document_id': 'foreign', 'error': 'wrong document'})
        with self.assertRaises(KernelError):
            c.call({'command': 'inspect_program', 'expected_document_id': 'wrong', 'expected_revision': 0})
        self.assertEqual(c.identity(), {'document_id': 'B', 'revision': 0})

    def test_session_switches_and_part_identity_are_not_ordinary_identity(self):
        for command in ('precise_begin', 'precise_load', 'asset_begin', 'asset_load'):
            with self.subTest(command=command):
                c = client()
                answer(c)
                c.inspect()
                answer(c, identity='foreign')
                c.call({'command': command, 'expected_revision': 0})
                self.assertIsNone(c.document_id)
                with self.assertRaises(ValueError):
                    c.identity()
                if command.startswith('asset_'):
                    answer(c, identity='source-part', revision=7, part_revision=2)
                    c.call({'command': 'asset_get_mesh', 'part': 'body'})
                    self.assertIsNone(c.document_id)
        c = client()
        answer(c)
        c.inspect()
        c._responses.put({'ok': False, 'revision': 0, 'error': 'entry rejected'})
        with self.assertRaises(KernelError):
            c.call({'command': 'precise_begin', 'expected_revision': 9})
        answer(c)
        self.assertEqual(c.identity(), {'document_id': 'A', 'revision': 0})

    def test_timeout_recovery_and_old_receipts_keep_actual_snapshot(self):
        c = client()
        answer(c)
        c.inspect()
        with self.assertRaises(RequestTimeout):
            c.call({'command': 'load', 'path': 'b.json', 'expected_revision': 0})
        self.assertIsNone(c.document_id)
        count = len(sent(c))
        with self.assertRaises(RuntimeError):
            c.identity()
        self.assertEqual(len(sent(c)), count)
        answer(c, identity='B', revision=5)
        c.recover()
        self.assertEqual(c.identity(), {'document_id': 'B', 'revision': 5})
        c._responses.put({'ok': True, 'result': {'current_revision': 8, 'receipt': {'revision': 2, 'replayed': True}}})
        c.call({'command': 'apply', 'request_id': 'old', 'expected_revision': 1, 'commands': []})
        self.assertEqual(c.identity(), {'document_id': 'B', 'revision': 8})
        self.assertEqual(len(sent(c)), count+1)


if __name__ == '__main__':
    unittest.main()
