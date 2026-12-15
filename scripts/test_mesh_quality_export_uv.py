"""UV policy transport checks for both quality LOD file routes."""
import copy
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
from mesh import export_quality_lod, verify_quality_lod_export


class QualityExportUvTransportTests(unittest.TestCase):
    policy = {'channel': 1, 'texture_size': [1024, 512],
              'limits': {'maximum_overlap_pairs': 0}}

    def run_request(self, verify=False, report='valid', accepted=True, success=True,
                    requested=True, failures=None):
        policy = copy.deepcopy(self.policy)
        options = {'pipeline': {'target_triangles': 12}, 'export': {}}
        if requested:
            options['uv_quality'] = policy
        result = dict(pipeline={'accepted': accepted}, export_check={'ok': True},
                      export_fidelity={'passed': True}, export_failures=failures or [])
        if not accepted or type(report) is dict and report.get("passed") is False:
            result.update(export_check=None, export_fidelity=None)
        if report == 'valid':
            result['uv_quality'] = {'passed': True, 'options': {**copy.deepcopy(policy),
                                    'hotspot_limit': 16}}
        elif report != 'absent':
            result['uv_quality'] = report
        response = dict(backend='cpu-asset-derivation', document_id='doc',
                        revision=2**64-1, document_changed=False, result=result)
        if verify:
            result['verified'] = success
            response.update(read_only=True, verified=success, path='saved.glb', bytes_read=100)
        else:
            result['ready'] = success
            response.update(exported=success, path='saved.glb' if success else None,
                            bytes_written=100 if success else 0)
        class Client:
            def call(self, request):
                self.request = copy.deepcopy(request)
                request['options']['uv_quality'] = None
                return response
        client = Client()
        route = verify_quality_lod_export if verify else export_quality_lod
        with patch('builtins.open', side_effect=AssertionError('Python IO')):
            actual = route(client, 'saved.glb', options, expected_revision=2**64-1)
        self.assertIs(actual, response)
        self.assertEqual(client.request['options'], options)
        self.assertEqual(client.request['expected_revision'], 2**64-1)
        return actual

    def test_policy_passes_without_mutation_or_io(self):
        for verify in (False, True):
            with self.subTest(verify=verify):
                self.run_request(verify)

    def test_success_cannot_drop_or_fail_requested_policy(self):
        for verify in (False, True):
            for report in ('absent', None, {}, {'passed': False, 'options': {
                    **self.policy, 'hotspot_limit': 16}}, {'passed': True, 'options': {
                    **self.policy, 'channel': 0, 'hotspot_limit': 16}}):
                with self.subTest(verify=verify, report=report), self.assertRaises(ValueError):
                    self.run_request(verify, report=report)
            with self.assertRaises(ValueError):
                self.run_request(verify, failures=['uv_quality'])

    def test_failed_uv_report_remains_structured_rejection(self):
        for verify in (False, True):
            self.run_request(verify, success=False, failures=['uv_quality'], report={
                'passed': False, 'options': {**self.policy, 'hotspot_limit': 16}})

    def test_native_null_limits_roundtrip(self):
        self.policy = {**self.policy, 'limits': {
            **self.policy['limits'], 'maximum_anisotropy': None}}
        for verify in (False, True):
            self.run_request(verify)

    def test_failed_report_requires_failure_tag(self):
        for verify in (False, True):
            with self.assertRaises(ValueError):
                self.run_request(verify, success=False, report={
                    'passed': False, 'options': {**self.policy, 'hotspot_limit': 16}})

    def test_omitted_or_rejected_pipeline_has_no_report(self):
        for verify in (False, True):
            for report in ('absent', None):
                self.run_request(verify, requested=False, report=report)
                self.run_request(verify, accepted=False, success=False, report=report)
            with self.assertRaises(ValueError):
                self.run_request(verify, requested=False)
            with self.assertRaises(ValueError):
                self.run_request(verify, accepted=False, success=False)


if __name__ == '__main__':
    unittest.main()
