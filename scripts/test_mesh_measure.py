#!/usr/bin/env python3
"""Actual explicit-reference measurement gates; never builds Rust."""
import copy
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk' / 'python'))
sys.path.insert(0, str(ROOT / 'scripts' / 'oracles'))
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_measure import MeasurementError, measure
from python_export_checks.mesh_measure import MeasurementError as OracleMeasurementError, measure as oracle_measure
from mold._legacy.mesh_polygon import IndexedMesh, PolygonDocument
from mold._legacy.mesh_surface import profile_surface


class MeasurementDiagnosticTests(unittest.TestCase):
    def test_volume_rejection_preserves_actual_interval_and_guard(self):
        actual = 0.026495998224631404
        expected = {'min': 0.026495999000000003, 'max': 0.026496000999999998}
        snapshot = {'document_id': 'measurement-fixture', 'revision': 7,
                    'mesh': {'vertex_details': {}, 'components': 1,
                             'euler_characteristic': 2, 'triangles': 8,
                             'boundary_edges': 0, 'boundary_loops': [],
                             'signed_volume': actual, 'bounds': None}}
        class FixtureClient:
            def inspect(self):
                return snapshot
        client = FixtureClient()
        with self.assertRaises(OracleMeasurementError) as caught:
            oracle_measure(client, {'volume': expected})
        error = caught.exception
        self.assertIsInstance(error, ValueError)
        self.assertIn('Measurement: signed volume outside interval', str(error))
        self.assertIn(repr(actual), str(error))
        self.assertIn(repr(expected['min']), str(error))
        self.assertIn(repr(expected['max']), str(error))
        self.assertEqual(error.diagnostic, {'code': 'measurement_failed',
            'check': 'signed_volume_m3', 'actual': actual, 'expected': expected,
            'error': expected['min'] - actual})
        # Existing inclusive interval semantics still accept both exact bounds.
        for value in expected.values():
            snapshot['mesh']['signed_volume'] = value
            self.assertTrue(oracle_measure(client, {'volume': expected})['ok'])


class MeasureTests(unittest.TestCase):
    def setUp(self):
        binary = ROOT / 'target/release/mesh-cli'
        if not binary.is_file():
            self.skipTest('existing release CLI required; no Rust build')
        self.client = Client(binary, reference=True)
        self.addCleanup(self.client.close)
        self.assertEqual(self.client.call({'command': 'capabilities'})['backend'], 'explicit-reference')
        self.source = profile_surface([[(0, 0, -1)],
            [(1, 0, 0), (0, 1, 0), (-1, 0, 0), (0, -1, 0)], [(0, 0, 1)]], wrap_u=True)
        PolygonDocument(self.client).build(self.source)

    def spec(self):
        return {'components': 1, 'euler_characteristic': 2, 'boundary_loop_count': 0,
                'max_triangles': 8, 'volume': {'outward': True},
                'bounds': {'min': [-2, -2, -2], 'max': [2, 2, 2], 'tolerance': 0},
                'samples': {
                    'outside': {'kind': 'ray', 'origin': [0, 0, 6], 'direction': [0, 0, -2],
                                'hit': True, 'distance': {'min': 4, 'max': 4}},
                    'empty': {'kind': 'ray', 'origin': [6, 6, 6], 'direction': [0, 0, 1], 'hit': False},
                    'clearance': {'kind': 'nearest', 'point': [0, 0, 6], 'distance': {'min': 4, 'max': 4}}}}

    def test_native_gates_scale_and_cli(self):
        evidence = measure(self.client, self.spec(), snapshot=self.client.inspect(), metres_per_model_unit=2)
        self.assertAlmostEqual(evidence['measurements']['signed_volume_m3'], 32 / 3)
        hit = evidence['measurements']['samples']['outside']['hit']
        self.assertIs(type(hit['face']), int)
        self.assertTrue(hit['approximate'])
        local = ROOT / 'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='measure-test-', dir=local) as directory:
            native, checks = Path(directory) / 'source.mesh', Path(directory) / 'checks.json'
            self.client.save_current(native)
            checks.write_text(json.dumps(self.spec()))
            completed = subprocess.run([sys.executable, '-W', 'ignore::RuntimeWarning', '-m', 'mold._legacy.mesh_measure', '--binary', self.client.binary,
                '--reference', '--source', str(native), '--checks', str(checks), '--metres-per-model-unit', '2'],
                cwd=ROOT / 'sdk/python', capture_output=True, text=True)
            self.assertEqual(completed.returncode, 0, completed.stderr)
            self.assertTrue(json.loads(completed.stdout)['ok'])
            checks.write_text('{"components":1,"components":2}')
            failed = subprocess.run([sys.executable, '-W', 'ignore::RuntimeWarning', '-m', 'mold._legacy.mesh_measure', '--binary', self.client.binary,
                '--reference', '--source', str(native), '--checks', str(checks)],
                cwd=ROOT / 'sdk/python', capture_output=True, text=True)
            self.assertEqual(failed.returncode, 1)
            self.assertIn('duplicate JSON key', json.loads(failed.stderr)['error'])

    def test_each_authored_failure(self):
        failures = [('components', 2), ('euler_characteristic', 0), ('boundary_loop_count', 1),
                    ('max_triangles', 7), ('volume', {'min': -3, 'max': -1}),
                    ('bounds', {'min': [0, 0, 0], 'max': [1, 1, 1], 'tolerance': 0}),
                    ('samples', {'bad': {'kind': 'ray', 'origin': [0, 0, 3], 'direction': [0, 0, -1], 'hit': False}}),
                    ('samples', {'bad': {'kind': 'nearest', 'point': [0, 0, 3], 'distance': {'min': 0, 'max': 1}}})]
        for key, value in failures:
            with self.subTest(key=key), self.assertRaises(MeasurementError):
                measure(self.client, {key: value})

    def test_signed_and_open_geometry(self):
        flipped = IndexedMesh(self.source.points, [tuple(reversed(f)) for f in self.source.faces])
        PolygonDocument(self.client).build(flipped)
        measure(self.client, {'volume': {'min': -1.34, 'max': -1.33}})
        with self.assertRaises(ValueError):
            measure(self.client, {'volume': {'outward': True}})
        # Positive signed volume alone cannot establish a closed outward solid.
        PolygonDocument(self.client).build(IndexedMesh(self.source.points, self.source.faces[:-1]))
        measure(self.client, {'boundary_loop_count': 1, 'euler_characteristic': 1})
        with self.assertRaises(ValueError):
            measure(self.client, {'volume': {'outward': True}})

    def test_invalid_contract_and_identity(self):
        for spec in ({}, {'unknown': 1}, {'components': True}, {'max_triangles': -1},
                     {'volume': {'min': 2, 'max': 1}}, {'volume': {'outward': False}},
                     {'volume': {'min': float('nan'), 'max': 1}},
                     {'samples': {str(i): {} for i in range(33)}},
                     {'samples': {'x': {'kind': 'nearest', 'point': [0, 0, 0], 'distance': {'min': -1, 'max': 1}}}},
                     {'samples': {'x': {'kind': 'ray', 'origin': [0, 0, 0], 'direction': [0, 0, 0], 'hit': True}}}):
            with self.subTest(spec=spec), self.assertRaises(ValueError):
                measure(self.client, spec)
        for scale in (0, -1, True, float('inf'), 10**1000):
            with self.assertRaises(ValueError):
                measure(self.client, {'components': 1}, metres_per_model_unit=scale)
        snapshot = self.client.inspect()
        for key in ('document_id', 'revision'):
            bad = copy.deepcopy(snapshot)
            bad[key] = 'another' if key == 'document_id' else bad[key] + 1
            with self.assertRaises(ValueError):
                measure(self.client, {'components': 1}, snapshot=bad)
        original = self.client.call
        def changed(request):
            response = original(request)
            if request['command'] == 'nearest':
                response['document_id'] = 'another'
            return response
        self.client.call = changed
        with self.assertRaisesRegex(ValueError, 'query belongs'):
            oracle_measure(self.client, {'samples': {'x': {'kind': 'nearest', 'point': [0, 0, 3], 'distance': {'min': 2, 'max': 2}}}})


if __name__ == '__main__':
    unittest.main()
