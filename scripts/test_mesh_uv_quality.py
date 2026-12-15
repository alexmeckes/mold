"""Transport tests; Rust owns UV geometry and policy evaluation."""
import copy
from pathlib import Path
import sys
import unittest
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
from mesh import assess_uv_quality, require_uv_quality

OPTIONS = {'channel': 0, 'texture_size': [1024, 512],
           'limits': {'maximum_anisotropy': 2}, 'hotspot_limit': 16}

class Client:
    def __init__(self):
        self.requests = []
        self.response = {'backend': 'cpu-uv-quality', 'document_id': 'doc',
                         'revision': 2**64-1, 'read_only': True, 'document_changed': False,
                         'selection': 'surface', 'report': {'options': copy.deepcopy(OPTIONS),
                         'passed': True, 'checks': [{'metric': 'maximum_anisotropy',
                         'actual': 1.5, 'limit': 2, 'passed': True}],
                         'triangle_count': 2, 'chart_count': 1, 'overlap_pair_count': 0,
                         'degenerate_triangles': 0, 'mirrored_triangles': 0,
                         'out_of_tile_charts': 0, 'anisotropy_max': 1.5,
                         'density_min': 10, 'density_max': 10, 'density_ratio': 1,
                         'witnesses': [], 'witnesses_truncated': False}}
    def call(self, request):
        self.requests.append(copy.deepcopy(request))
        return self.response

class TransportTests(unittest.TestCase):
    def assess(self, client):
        return assess_uv_quality(client, 'surface', OPTIONS, expected_revision=2**64-1)
    def test_success_snapshot_and_lossless_integer(self):
        c = Client(); result = self.assess(c)
        self.assertTrue(result['report']['passed'])
        self.assertEqual(c.requests, [{'command': 'assess_uv_quality', 'selection': 'surface',
                          'expected_revision': 2**64-1, 'options': OPTIONS}])
        c.response['report']['passed'] = False
        self.assertTrue(result['report']['passed'])
    def test_authoritative_failure_and_unavailable_actual(self):
        c = Client(); c.response['report']['passed'] = False
        c.response['report']['checks'][0].update(actual=None, passed=False)
        self.assertFalse(self.assess(c)['report']['passed'])
    def test_invalid_requests_never_send(self):
        c = Client()
        for revision in (True, -1, 2**64, 1.0):
            with self.assertRaises(ValueError):
                assess_uv_quality(c, 'surface', OPTIONS, expected_revision=revision)
        for change in ({'channel': True}, {'texture_size': [0, 1]}, {'limits': {}},
                       {'limits': {'unknown': 0}}, {'hotspot_limit': 65},
                       {'limits': {'maximum_anisotropy': float('nan')}}, {'unknown': 0}):
            with self.assertRaises(ValueError):
                assess_uv_quality(c, 'surface', {**OPTIONS, **change}, expected_revision=0)
        for selection in ('', {}, True):
            with self.assertRaises(ValueError):
                assess_uv_quality(c, selection, OPTIONS, expected_revision=0)
        self.assertEqual(c.requests, [])
    def test_malformed_responses_fail_without_resubmit(self):
        mutations = [lambda r: r.update(backend='unknown'), lambda r: r.update(revision=True),
                     lambda r: r.update(revision=2**64), lambda r: r.update(read_only=1),
                     lambda r: r.update(document_changed=0), lambda r: r.update(selection='other'),
                     lambda r: r['report'].update(passed=1), lambda r: r['report'].update(checks=[]),
                     lambda r: r['report']['checks'][0].update(passed=1),
                     lambda r: r['report']['checks'][0].update(metric='unknown'),
                     lambda r: r['report']['checks'][0].update(actual=float('inf')),
                     lambda r: r['report']['checks'][0].update(actual=None),
                     lambda r: r['report']['checks'][0].update(passed=False),
                     lambda r: r['report']['options'].update(channel=True),
                     lambda r: r['report'].update(witnesses_truncated=0),
                     lambda r: r['report'].update(witnesses=[{'metric': []}]),
                     lambda r: r['report'].update(witnesses=[{'metric': 'maximum_anisotropy',
                       'face': 2**64, 'other_face': None, 'triangle': 0,
                       'other_triangle': None, 'actual': 2}])]
        for mutation in mutations:
            c = Client(); mutation(c.response)
            with self.subTest(mutation=mutation), self.assertRaises(ValueError): self.assess(c)
            self.assertEqual(len(c.requests), 1)
    def test_prepared_token_and_echo_guards(self):
        c = Client()
        c.response.update(candidate_scope='prepared', token='preview')
        result = assess_uv_quality(c, 'surface', OPTIONS, expected_revision=2**64-1,
                                   token='preview')
        self.assertEqual(result['token'], 'preview')
        self.assertEqual(c.requests[0]['token'], 'preview')
        for change in ({'token': 'other'}, {'token': None},
                       {'candidate_scope': 'current_document'}):
            c = Client(); c.response.update(candidate_scope='prepared', token='preview')
            c.response.update(change)
            with self.subTest(change=change), self.assertRaises(ValueError):
                assess_uv_quality(c, 'surface', OPTIONS, expected_revision=2**64-1,
                                  token='preview')
            self.assertEqual(len(c.requests), 1)
        for token in ('', True, 1, {}):
            c = Client()
            with self.assertRaises(ValueError):
                assess_uv_quality(c, 'surface', OPTIONS, expected_revision=0, token=token)
            self.assertEqual(c.requests, [])

    def test_current_scope_and_legacy_response(self):
        c = Client(); self.assess(c)
        c.response.update(candidate_scope='current_document', token=None)
        self.assess(c)
        for change in ({'candidate_scope': 'prepared'}, {'candidate_scope': None},
                       {'token': 'unexpected'}):
            c = Client(); c.response.update(change)
            with self.subTest(change=change), self.assertRaises(ValueError): self.assess(c)

    def test_require_only_assesses_and_attaches_failure(self):
        c = Client()
        self.assertTrue(require_uv_quality(c, 'surface', OPTIONS,
                                          expected_revision=2**64-1)['report']['passed'])
        c.response.update(candidate_scope='prepared', token='preview')
        c.response['report'].update(passed=False)
        c.response['report']['checks'][0].update(actual=None, passed=False)
        with self.assertRaisesRegex(ValueError, 'UV quality assessment failed') as caught:
            require_uv_quality(c, 'surface', OPTIONS, expected_revision=2**64-1,
                               token='preview')
        self.assertFalse(caught.exception.assessment['report']['passed'])
        self.assertEqual([r['command'] for r in c.requests], ['assess_uv_quality'] * 2)
        c.response['report']['checks'][0]['actual'] = 5
        self.assertIsNone(caught.exception.assessment['report']['checks'][0]['actual'])

    def test_kernel_error_propagates_without_retry(self):
        c = Client()
        def reject(request):
            c.requests.append(request)
            raise RuntimeError('stale revision')
        c.call = reject
        with self.assertRaisesRegex(RuntimeError, 'stale revision'): self.assess(c)
        self.assertEqual(len(c.requests), 1)

if __name__ == '__main__': unittest.main()
