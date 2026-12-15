"""Real CLI delivery gates for literal material-interval probes (CPU reference)."""
import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))


class MaterialProbeDeliveryTests(unittest.TestCase):
    def setUp(self):
        self.binary = Path(os.environ.get('MESH_TEST_BINARY', ROOT / 'target/release/mesh-cli')).resolve()
        if not self.binary.is_file():
            self.skipTest('existing mesh-cli required; no Rust build performed')
        (ROOT / 'artifacts/local').mkdir(exist_ok=True)
        temporary = tempfile.TemporaryDirectory(prefix='material-probe-delivery-', dir=ROOT / 'artifacts/local')
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.environment = dict(os.environ, PYTHONPATH=str(ROOT / 'sdk/python'))

    def cli(self, *arguments, success=True):
        result = subprocess.run([sys.executable, '-m', 'mesh', *map(str, arguments)],
                                cwd=ROOT, env=self.environment, text=True, capture_output=True,
                                timeout=120)
        if success:
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            return json.loads(result.stdout)
        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        return result

    def write(self, name, value):
        path = self.directory / name
        path.write_text(json.dumps(value), encoding='utf-8')
        return path

    def spec(self):
        return {'drawing': {
            'kind': 'box_union', 'dimensions': {'width': 2.0},
            'boxes': [{'min': [0, 0, 0], 'max': [{'parameter': 'width'}, 1, 1]}],
            'tolerance': 1e-6, 'volume_tolerance': 1e-5, 'max_triangles': 100,
            'material_probes': {'tolerance': 1e-6, 'probes': {
                'retained_wall': {'axis': 'Z', 'at': [1.95, .4], 'expected': [[0, 1]]},
                'outside': {'axis': 'Z', 'at': [3, .4], 'expected': []}}}},
            'parameter_bounds': {'width': {'min': 1.5, 'max': 2.5}}}

    def test_real_draw_guarded_edit_persistence_and_no_failed_publication(self):
        from mesh import check_material_intervals
        specification = self.spec()
        path = self.write('drawing.json', specification)
        initial = self.cli('draw', '--spec', path, '--out', self.directory / 'original',
                           '--binary', self.binary, '--reference')
        source = Path(initial['paths']['native'])
        original_bytes = source.read_bytes()
        probes = specification['drawing']['material_probes']
        self.assertTrue(initial['export_checks']['material_probes']['ok'])
        self.assertTrue(check_material_intervals(initial['paths']['obj'], **probes)['ok'])
        self.assertTrue(self.cli('check-receipt', '--receipt', initial['paths']['receipt'])['ok'])
        revised = self.cli('edit-dimension', '--source', source, '--name', 'width',
                           '--expect', 2, '--to', 2.1, '--out', self.directory / 'revised',
                           '--binary', self.binary, '--reference')
        self.assertEqual(source.read_bytes(), original_bytes)
        self.assertEqual(revised['verification']['dimension_target']['target']['material_probes'], probes)
        self.assertTrue(revised['export_checks']['material_probes']['ok'])
        receipt = self.cli('check-receipt', '--receipt', revised['paths']['receipt'])
        self.assertTrue(receipt['ok'])
        self.assertIn('material_probes', [item['name'] for item in receipt['recorded_checks']['exports']])
        # A valid geometric revision fails because its literal retained wall probe becomes void.
        rejected = self.directory / 'rejected'
        result = self.cli('edit-dimension', '--source', source, '--name', 'width',
                          '--expect', 2, '--to', 1.9, '--out', rejected,
                          '--binary', self.binary, '--reference', success=False)
        self.assertIn('material_probes', result.stdout + result.stderr)
        self.assertFalse(rejected.exists())
        self.assertEqual(source.read_bytes(), original_bytes)
        wrong_guard = self.directory / 'wrong-guard'
        self.cli('edit-dimension', '--source', source, '--name', 'width', '--expect', 2.1,
                 '--to', 2.2, '--out', wrong_guard, '--binary', self.binary,
                 '--reference', success=False)
        self.assertFalse(wrong_guard.exists())
        bad = copy.deepcopy(specification)
        bad['drawing']['material_probes']['probes']['outside']['expected'] = [[0, 1]]
        self.cli('draw', '--spec', self.write('wrong.json', bad), '--out', self.directory / 'wrong',
                 '--binary', self.binary, '--reference', success=False)
        self.assertFalse((self.directory / 'wrong').exists())
        # Standalone measurement shares the API and permits omitted expectations.
        measurement = copy.deepcopy(probes)
        del measurement['probes']['retained_wall']['expected']
        measured = self.cli('check-intervals', '--obj', initial['paths']['obj'],
                            '--spec', self.write('measure.json', measurement))
        self.assertTrue(measured['ok'])
        self.assertEqual(measured, check_material_intervals(initial['paths']['obj'], **measurement))
        self.assertEqual(measured['probes']['retained_wall']['actual'], [[0, 1]])
        self.assertNotIn('expected', measured['probes']['retained_wall'])
        self.assertEqual(measured['probes']['outside']['actual'], [])
        measurement['probes']['retained_wall']['expected'] = []
        mismatch = self.cli('check-intervals', '--obj', initial['paths']['obj'],
                            '--spec', self.write('mismatch.json', measurement), success=False)
        self.assertFalse(json.loads(mismatch.stdout)['ok'])


if __name__ == '__main__':
    unittest.main()
