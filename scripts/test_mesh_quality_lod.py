"""Focused transport tests; Rust owns pipeline policy and acceptance."""
import copy
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
from mesh import derive_quality_lod


class Client:
    def __init__(self):
        self.requests = []
        self.response = {'backend': 'cpu-asset-derivation', 'document_id': 'document',
                         'revision': 2**64-1, 'read_only': True, 'published': False,
                         'result': {'accepted': False, 'status': 'repair_failed'}}

    def call(self, request):
        self.requests.append(copy.deepcopy(request))
        request['options']['target_triangles'] = 999
        return self.response


class QualityLodTransportTests(unittest.TestCase):
    def test_lossless_revision_and_authoritative_failure(self):
        client = Client()
        options = {'target_triangles': 12, 'triangle_repair': {'max_flips': 32, 'max_attempts': 256}}
        response = derive_quality_lod(client, options, expected_revision=2**64-1)
        self.assertIs(response, client.response)
        self.assertEqual(options, {'target_triangles': 12,
                                  'triangle_repair': {'max_flips': 32, 'max_attempts': 256}})
        self.assertEqual(client.requests, [{'command': 'derive_quality_lod',
                         'expected_revision': 2**64-1, 'options': options}])
        self.assertFalse(response['result']['accepted'])

    def test_bad_revisions_do_not_send(self):
        for revision in (-1, 2**64, True, 1.0):
            client = Client()
            with self.assertRaises(ValueError):
                derive_quality_lod(client, {}, expected_revision=revision)
            self.assertEqual(client.requests, [])

    def test_publishing_envelope_rejected(self):
        client = Client()
        client.response['published'] = True
        with self.assertRaises(ValueError):
            derive_quality_lod(client, {}, expected_revision=2**64-1)


if __name__ == '__main__':
    unittest.main()
