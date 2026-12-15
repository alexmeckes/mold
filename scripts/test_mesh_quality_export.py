"""Transport checks only; Rust owns acceptance and writes files."""
import copy
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
from mesh import export_quality_lod


class Client:
    def __init__(self):
        self.requests = []
        self.response = {'backend': 'cpu-asset-derivation', 'document_id': 'document',
                         'revision': 2**64-1, 'document_changed': False, 'exported': False,
                         'path': None, 'bytes_written': 0,
                         'result': {'pipeline': {'accepted': False}, 'ready': False,
                                    'export_check': None, 'export_fidelity': None}}

    def call(self, request):
        self.requests.append(copy.deepcopy(request))
        request['options']['pipeline']['target_triangles'] = 999
        return self.response


class QualityExportTransportTests(unittest.TestCase):
    def test_lossless_revision_options_and_rust_rejection(self):
        client = Client()
        options = {'pipeline': {'target_triangles': 12,
                                'triangle_repair': {'max_flips': 32, 'max_attempts': 256}},
                   'export': {}}
        with patch('builtins.open', side_effect=AssertionError('Python file IO')):
            response = export_quality_lod(client, 'missing/accepted.glb', options,
                                          expected_revision=2**64-1)
        self.assertIs(response, client.response)
        self.assertEqual(options['pipeline']['target_triangles'], 12)
        self.assertEqual(client.requests, [{'command': 'export_quality_lod',
                         'expected_revision': 2**64-1, 'path': 'missing/accepted.glb',
                         'options': options}])

    def test_explicit_textures_are_thin_transport(self):
        client = Client()
        textures = {"authored/albedo.png": "local/albedo.png"}
        with patch("builtins.open", side_effect=AssertionError("Python file IO")):
            export_quality_lod(client, "accepted.glb", {"pipeline": {}},
                               expected_revision=2**64-1, texture_files=textures)
        self.assertEqual(client.requests[0]["texture_files"], textures)
        for invalid in ([], {"uri": 1}, {"": "file.png"}):
            with self.assertRaises(ValueError):
                export_quality_lod(client, "accepted.glb", {},
                                   expected_revision=0, texture_files=invalid)

    def test_bad_revisions_do_not_send(self):
        for revision in (-1, 2**64, True, 1.0):
            client = Client()
            with self.assertRaises(ValueError):
                export_quality_lod(client, 'accepted.glb', {}, expected_revision=revision)
            self.assertEqual(client.requests, [])

    def test_changed_source_envelope_rejected(self):
        client = Client()
        client.response['document_changed'] = True
        with self.assertRaises(ValueError):
            export_quality_lod(client, 'accepted.glb', {'pipeline': {}}, expected_revision=2**64-1)

    def test_written_file_envelope(self):
        client = Client()
        client.response.update(exported=True, path='accepted.glb', bytes_written=100)
        client.response['result'].update(ready=True, export_check={'ok': True},
                                         export_fidelity={'passed': True})
        client.response['result']['pipeline']['accepted'] = True
        response = export_quality_lod(client, 'accepted.glb', {'pipeline': {}}, expected_revision=2**64-1)
        self.assertTrue(response['exported'])
        for field in ('pipeline', 'export_check'):
            client.response['result'][field] = {'accepted': False, 'ok': False}
            with self.assertRaises(ValueError):
                export_quality_lod(client, 'accepted.glb', {'pipeline': {}}, expected_revision=2**64-1)
            client.response['result'][field] = {'accepted': True, 'ok': True}
        client.response['result']['ready'] = False
        with self.assertRaises(ValueError):
            export_quality_lod(client, 'accepted.glb', {'pipeline': {}}, expected_revision=2**64-1)

    def test_written_file_requires_passing_fidelity_report(self):
        for report in (None, False, [], 'passed', {}, {'passed': False}, {'passed': 1}):
            with self.subTest(report=report):
                client = Client()
                client.response.update(exported=True, path='accepted.glb', bytes_written=100)
                client.response['result'].update(ready=True, export_check={'ok': True},
                                                 export_fidelity=report)
                client.response['result']['pipeline']['accepted'] = True
                with self.assertRaises(ValueError):
                    export_quality_lod(client, 'accepted.glb', {'pipeline': {}},
                                       expected_revision=2**64-1)
        client.response['result'].pop('export_fidelity')
        with self.assertRaises(ValueError):
            export_quality_lod(client, 'accepted.glb', {'pipeline': {}}, expected_revision=2**64-1)

    def test_rejected_pipeline_has_no_fidelity_report(self):
        client = Client()
        response = export_quality_lod(client, 'accepted.glb', {'pipeline': {}},
                                      expected_revision=2**64-1)
        self.assertIsNone(response['result']['export_fidelity'])
        self.assertFalse(response['exported'])


if __name__ == '__main__':
    unittest.main()
