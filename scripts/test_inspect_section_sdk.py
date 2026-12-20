"""In-memory SDK section-query routing tests; no Rust process or geometry execution."""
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
from mold._legacy.mesh_kernel import Client, Preview, KernelError

TARGET = dict(source=dict(kind='output', step='housing', role='faces'),
              entity_kind='face', min_count=37, max_count=37)
PLANE = dict(origin=[0., 0., 1.0000000000000002], normal=[-.125, -.0625, 1.])


def client():
    c = Client.__new__(Client)
    c.timeout = 0
    c.revision = 7
    c._ordinary_identity = dict(document_id='source', revision=7)
    c._session_mode = 'ordinary'
    c._lock = threading.Lock()
    c._send_generation = 0
    c._responses = queue.Queue()
    c._pending = None
    c._closed = False
    c._descriptions = {'retained': 'discovery cache'}
    c._process = SimpleNamespace(stdin=io.BytesIO())
    return c


def answer(c, token=None):
    c._responses.put(dict(ok=True, result=dict(document_id='source', revision=7,
        entity_scope='published' if token is None else 'unpublished_candidate', token=token,
        read_only=True, document_changed=False, report=dict(frame={}, regions=[]))))


def requests(c):
    return [json.loads(line) for line in c._process.stdin.getvalue().splitlines()]


class SectionSdkTests(unittest.TestCase):
    def test_published_wire_keeps_f64_and_identity_without_extra_read(self):
        c = client()
        answer(c)
        result = c.inspect_section(TARGET, PLANE)
        self.assertEqual(requests(c), [dict(command='inspect_section', expected_revision=7,
                                          target=TARGET, plane=PLANE)])
        self.assertEqual(result['entity_scope'], 'published')
        self.assertEqual(c.identity(), dict(document_id='source', revision=7))
        self.assertEqual(c._descriptions, {'retained': 'discovery cache'})
        self.assertEqual(requests(c)[0]['plane']['origin'][2], PLANE['origin'][2])

    def test_preview_uses_pinned_base_and_exact_token_without_consuming(self):
        c = client()
        p = Preview(c, dict(token='opaque-session-token', base_revision=7))
        for _ in range(2):
            answer(c, p.token)
            self.assertEqual(p.inspect_section(TARGET, PLANE)['token'], p.token)
            self.assertFalse(p._consumed)
        self.assertEqual(requests(c), [dict(command='inspect_section', expected_revision=7,
                                           target=TARGET, plane=PLANE, token=p.token)]*2)
        # No optimistic current-revision substitution on a stale preview.
        c.revision = 8
        c._responses.put(dict(ok=False, revision=8, error='revision mismatch'))
        with self.assertRaises(KernelError):
            p.inspect_section(TARGET, PLANE)
        self.assertEqual(requests(c)[-1]['expected_revision'], 7)
        self.assertFalse(p._consumed)
        c._responses.put(dict(ok=True, result=dict(discarded=True)))
        p.discard()
        self.assertTrue(p._consumed)
        count = len(requests(c))
        with self.assertRaises(RuntimeError):
            p.inspect_section(TARGET, PLANE)
        self.assertEqual(len(requests(c)), count)

    def test_explicit_revision_does_not_bootstrap_or_rewrite_controls(self):
        c = client()
        c.revision = None
        answer(c)
        c.inspect_section(TARGET, PLANE, expected_revision=7, token='exact')
        self.assertEqual(requests(c), [dict(command='inspect_section', expected_revision=7,
                                           target=TARGET, plane=PLANE, token='exact')])


if __name__ == '__main__':
    unittest.main()
