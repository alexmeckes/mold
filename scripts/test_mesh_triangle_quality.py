"""Transport checks only; native Rust owns triangle repair acceptance."""
import copy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
from mesh import repair_triangle_quality


class Client:
    def __init__(self):
        self.requests = []
        self.response = {'backend': 'cpu-asset-derivation', 'document_id': 'document',
                         'revision': 2**64-1, 'read_only': True, 'published': False,
                         'result': {'success': False, 'changed': False, 'mesh': {},
                                    'termination': 'no_improving_candidate'}}

    def call(self, request):
        self.requests.append(copy.deepcopy(request))
        request['options']['max_flips'] = 999
        return self.response


class TriangleQualityTransportTests(unittest.TestCase):
    def test_authoritative_failure_lossless_revision_and_copy(self):
        client = Client()
        options = {'limits': {'minimum_triangle_shape': .3}, 'max_flips': 32}
        response = repair_triangle_quality(client, options, expected_revision=2**64-1)
        self.assertIs(response, client.response)
        self.assertFalse(response['result']['success'])
        self.assertEqual(options['max_flips'], 32)
        self.assertEqual(client.requests, [{'command': 'repair_triangle_quality',
                          'expected_revision': 2**64-1, 'options': options}])

    def test_invalid_inputs_never_send(self):
        for revision in (-1, 2**64, True, 1.0):
            client = Client()
            with self.assertRaises(ValueError):
                repair_triangle_quality(client, {}, expected_revision=revision)
            self.assertEqual(client.requests, [])
        for options in ([], {'limits': float('nan')}, {'a': (1, 2)}):
            client = Client()
            with self.assertRaises(ValueError):
                repair_triangle_quality(client, options, expected_revision=0)
            self.assertEqual(client.requests, [])

    def test_invalid_envelopes(self):
        for field, value in (('published', True), ('read_only', False), ('revision', True),
                             ('document_id', ''), ('backend', 'gpu')):
            client = Client()
            client.response[field] = value
            with self.assertRaises(ValueError):
                repair_triangle_quality(client, {}, expected_revision=2**64-1)

    def test_transport_errors_propagate_without_retry(self):
        class Broken:
            calls = 0
            def call(self, request):
                self.calls += 1
                raise TimeoutError('native timeout')
        client = Broken()
        with self.assertRaises(TimeoutError):
            repair_triangle_quality(client, {}, expected_revision=0)
        self.assertEqual(client.calls, 1)


if __name__ == '__main__':
    unittest.main()
