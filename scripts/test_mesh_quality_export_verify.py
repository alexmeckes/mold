"""Saved quality-export transport checks; Rust owns file and geometry checks."""
import copy
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
from mesh import verify_quality_lod_export


class Client:
    def __init__(self):
        self.requests = []
        self.response = dict(backend='cpu-asset-derivation', document_id='document',
                             revision=2**64-1, document_changed=False, read_only=True,
                             verified=True, path='saved.glb', bytes_read=100,
                             result=dict(pipeline={'accepted': True}, verified=True,
                                         export_check={'ok': True},
                                         export_fidelity={'passed': True}, export_failures=[]))

    def call(self, request):
        self.requests.append(copy.deepcopy(request))
        request['options']['pipeline']['target_triangles'] = 999
        return self.response


class SavedQualityExportTransportTests(unittest.TestCase):
    def verify(self, client, **kwargs):
        return verify_quality_lod_export(client, 'saved.glb',
                                        {'pipeline': {'target_triangles': 12}, 'export': {}},
                                        expected_revision=2**64-1, **kwargs)

    def test_lossless_transport_no_io_and_no_mutation(self):
        client = Client()
        options = {'pipeline': {'target_triangles': 12}, 'export': {}}
        textures = {'authored.png': 'local.png'}
        with patch('builtins.open', side_effect=AssertionError('Python file IO')):
            response = verify_quality_lod_export(client, 'saved.glb', options,
                                                expected_revision=2**64-1, texture_files=textures)
        self.assertIs(response, client.response)
        self.assertEqual(options['pipeline']['target_triangles'], 12)
        self.assertEqual(client.requests, [dict(command='verify_quality_lod_export',
                         path='saved.glb', options=options, expected_revision=2**64-1,
                         texture_files=textures)])

    def test_rejected_pipeline_and_corrupt_file_are_results(self):
        client = Client()
        result = client.response['result']
        result.update(verified=False, export_fidelity={'passed': False},
                      export_failures=['attribute mismatch'])
        client.response['verified'] = False
        self.assertIs(self.verify(client), client.response)
        result.update(pipeline={'accepted': False}, export_check=None, export_fidelity=None,
                      export_failures=[])
        client.response['bytes_read'] = 0
        self.assertIs(self.verify(client), client.response)

    def test_invalid_inputs_do_not_send(self):
        for revision in (True, -1, 2**64, 1.0):
            client = Client()
            with self.assertRaises(ValueError):
                verify_quality_lod_export(client, 'saved.glb', {}, expected_revision=revision)
            self.assertEqual(client.requests, [])
        for textures in ([], {'': 'local'}, {'uri': 1}):
            client = Client()
            with self.assertRaises(ValueError):
                self.verify(client, texture_files=textures)
            self.assertEqual(client.requests, [])

    def test_strict_response_invariants(self):
        mutations = [lambda r: r.update(revision=True),
                     lambda r: r.update(revision=0),
                     lambda r: r.update(document_changed=True),
                     lambda r: r.update(read_only=1),
                     lambda r: r.update(verified=1),
                     lambda r: r.update(bytes_read=True),
                     lambda r: r.update(bytes_read=-1),
                     lambda r: r.update(bytes_read=2**64),
                     lambda r: r.update(bytes_read=0),
                     lambda r: r.update(path='other.glb'),
                     lambda r: r['result'].update(verified=False),
                     lambda r: r['result'].update(export_failures=['mismatch']),
                     lambda r: r['result'].update(export_check={'ok': 1}),
                     lambda r: r['result'].update(export_fidelity={'passed': 1}),
                     lambda r: r['result'].update(pipeline={'accepted': False}),
                     lambda r: r['result'].pop('export_fidelity')]
        for mutate in mutations:
            client = Client()
            mutate(client.response)
            with self.subTest(response=client.response), self.assertRaises(ValueError):
                self.verify(client)
            self.assertEqual(len(client.requests), 1)

    def test_errors_propagate_once_without_resubmission(self):
        client = Client()
        with patch.object(client, 'call', side_effect=TimeoutError('interrupted')) as call:
            with self.assertRaises(TimeoutError):
                self.verify(client)
        self.assertEqual(call.call_count, 1)


if __name__ == '__main__':
    unittest.main()
