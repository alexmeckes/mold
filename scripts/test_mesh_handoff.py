#!/usr/bin/env python3
"""Read-only handoff and checked sealing regressions; uses the existing Rust checker without a GPU."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT / 'sdk/python'), str(ROOT / 'scripts')]
from mold._legacy import install_legacy_aliases; install_legacy_aliases()
from mold._legacy.mesh_handoff import check_handoff
from mold._legacy.mesh_export_checks import check_export
from mold._legacy import mesh_handoff
import check_handoff as runner
import seal_delivery

TETRA = 'v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nf 1 3 2\nf 1 2 4\nf 2 3 4\nf 1 4 3\n'


class HandoffTests(unittest.TestCase):
    def setUp(self):
        local = ROOT / 'artifacts/local'
        local.mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(prefix='handoff-tests-', dir=local)
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)
        (self.directory / 'model.obj').write_text(TETRA)
        (self.directory / 'source.blend').write_bytes(b'caller source identity only\0')
        self.spec = {'obj': 'model.obj', 'files': ['model.obj', 'source.blend'],
                     'expected_topology': {'counts': {'components': 1, 'boundary_edges': 0}},
                     'material_probes': {'tolerance': 1e-12,
                         'probes': {'inside': {'axis': 'Z', 'at': [.1, .1], 'expected': [[0, .8]]}}}}

    def save_spec(self):
        (self.directory / 'checks.json').write_text(json.dumps(self.spec))

    def test_readonly_full_evidence_and_sdk_export(self):
        import mesh
        self.assertIs(mesh.check_handoff, check_handoff)
        self.assertIn('check_material_intervals_batched', mesh.__all__)
        before = {path.name: (path.read_bytes(), path.stat().st_mode) for path in self.directory.iterdir()}
        report = check_handoff(self.directory, self.spec)
        self.assertTrue(report['ok'], report)
        self.assertTrue(report['checks']['self_intersections']['ok'])
        self.assertEqual(report['checks']['material_probes']['probes']['inside']['expected'], [[0, .8]])
        self.assertEqual(report['files']['source.blend']['sha256'], report['files']['source.blend']['sha256_after'])
        self.assertEqual(before, {path.name: (path.read_bytes(), path.stat().st_mode) for path in self.directory.iterdir()})

    def test_cli_success_seals_and_verifies_exact_explicit_inputs(self):
        self.save_spec()
        originals = {p.name: p.read_bytes() for p in self.directory.iterdir()}
        result = runner.run(self.directory, 'checks.json')
        self.assertTrue(result['sealed'])
        seal_delivery.seal(self.directory, result['files'], result['manifest'], verify=True)
        report = json.loads((self.directory / result['report']).read_text())
        self.assertTrue(report['ok'])
        for name, contents in originals.items():
            self.assertEqual((self.directory / name).read_bytes(), contents)
            self.assertFalse((self.directory / name).stat().st_mode & 0o222)

    def test_later_batch_failure_retains_all_evidence_and_never_seals(self):
        self.spec['material_probes']['probes'] = {
            'probe' + str(i): {'axis': 'Z', 'at': [.1,.1], 'expected': [[0,.8]] if i < 32 else []}
            for i in range(33)}
        self.spec['export_checks'] = {'landmarks': {'points': [[5,5,5]], 'tolerance': 0}}
        self.save_spec()
        before = {p.name: (p.read_bytes(), p.stat().st_mode) for p in self.directory.iterdir()}
        with patch.object(runner.seal_delivery, 'seal') as seal:
            result = runner.run(self.directory, 'checks.json')
            seal.assert_not_called()
        self.assertFalse(result['ok'])
        report = json.loads((self.directory / 'handoff-report.json').read_text())
        probes = report['checks']['material_probes']
        self.assertEqual(probes['probe_count'], 33)
        self.assertTrue(probes['batches'][0]['ok'])
        self.assertFalse(probes['batches'][1]['ok'])
        self.assertIn('actual', probes['probes']['probe32'])
        self.assertIn('landmark_to_vertex_max', report['checks']['export_landmarks'])
        self.assertFalse((self.directory / 'SHA256SUMS').exists())
        for name, original in before.items():
            self.assertEqual(((self.directory / name).read_bytes(), (self.directory / name).stat().st_mode), original)

    def test_export_failure_mode_is_additive_and_strict(self):
        options = {'landmarks': {'points': [[5,5,5]], 'tolerance': 0}}
        with self.assertRaises(ValueError):
            check_export(self.directory / 'model.obj', options, mesh=None, scale=1)
        evidence = check_export(self.directory / 'model.obj', options, mesh=None, scale=1, raise_on_failure=False)
        self.assertFalse(evidence['landmarks']['ok'])
        with self.assertRaises(ValueError):
            check_export(self.directory / 'model.obj', options, mesh=None, scale=1, raise_on_failure=0)

    def test_invalid_spec_filenames_and_implicit_expectations(self):
        invalid = [dict(self.spec, typo=True), dict(self.spec, files=['model.obj','../source.blend']),
                   dict(self.spec, files=['model.obj','model.obj']), dict(self.spec, files=['source.blend']),
                   dict(self.spec, export_checks={'panels': {'tolerance': 1e-6}}),
                   dict(self.spec, expected_topology={'counts': {'vertices': 9007199254740993}}),
                   dict(self.spec, material_probes={'tolerance': 0, 'probes': {'p': {'axis':'Z','at':[0,0]}}})]
        for spec in invalid:
            with self.subTest(spec=spec), self.assertRaises(ValueError):
                check_handoff(self.directory, spec)

    def test_unsafe_input_files_fail_before_geometry(self):
        source = self.directory / 'source.blend'
        for kind in ('symlink', 'hardlink', 'directory'):
            source.unlink()
            if kind == 'symlink':
                source.symlink_to(self.directory / 'model.obj')
            elif kind == 'hardlink':
                os.link(self.directory / 'model.obj', source)
            else:
                source.mkdir()
            with patch.object(mesh_handoff, 'check_obj') as topology:
                self.assertFalse(check_handoff(self.directory, self.spec)['ok'])
                topology.assert_not_called()
            if kind == 'directory':
                source.rmdir()
            else:
                source.unlink()
            source.write_bytes(b'restored')

    def test_source_change_during_checks_and_replace_are_detected(self):
        real = mesh_handoff.check_obj
        for replace in (False, True):
            def change(*args, **kwargs):
                path = self.directory / 'source.blend'
                if replace:
                    path.unlink()
                path.write_bytes(b'changed source')
                return real(*args, **kwargs)
            with patch.object(mesh_handoff, 'check_obj', side_effect=change):
                report = check_handoff(self.directory, self.spec)
            self.assertFalse(report['ok'])
            self.assertFalse(report['checks']['input_integrity']['ok'])

    def test_cli_source_change_after_api_checks_prevents_seal(self):
        self.save_spec()
        real = runner.check_handoff
        def change(*args, **kwargs):
            report = real(*args, **kwargs)
            (self.directory / 'source.blend').write_bytes(b'changed after checks')
            return report
        with patch.object(runner, 'check_handoff', side_effect=change), patch.object(runner.seal_delivery, 'seal') as seal:
            self.assertFalse(runner.run(self.directory, 'checks.json')['ok'])
            seal.assert_not_called()
        self.assertFalse(json.loads((self.directory / 'handoff-report.json').read_text())['checks']['cli_input_integrity']['ok'])

    def test_collision_preserves_outputs_and_skips_checks(self):
        self.save_spec()
        for name in ('handoff-report.json', 'SHA256SUMS'):
            path = self.directory / name
            path.write_text('existing output')
            with patch.object(runner, 'check_handoff') as check, self.assertRaises(FileExistsError):
                runner.run(self.directory, 'checks.json')
            check.assert_not_called()
            self.assertEqual(path.read_text(), 'existing output')
            path.unlink()

    def test_cli_strict_json_and_entrypoint(self):
        self.save_spec()
        spec_path = self.directory / 'checks.json'
        for text in ('{"obj":"model.obj","obj":"model.obj","files":["model.obj"]}',
                     json.dumps(dict(self.spec, expected_topology={'counts':{'vertices':9007199254740993}})),
                     json.dumps(self.spec).replace('1e-12', '1e-999'), ' ' * 65537):
            spec_path.write_text(text)
            with self.assertRaises(ValueError):
                runner.run(self.directory, 'checks.json')
            self.assertFalse((self.directory / 'handoff-report.json').exists())
        self.save_spec()
        result = subprocess.run([sys.executable, str(ROOT/'scripts/check_handoff.py'),
                                 '--directory', str(self.directory), '--spec', 'checks.json'],
                                capture_output=True, text=True, timeout=15, cwd=ROOT)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(json.loads(result.stdout)['sealed'])

    def test_spec_change_and_exclusive_report_creation_race(self):
        self.save_spec()
        real_read = runner.read_check_spec
        def changed_spec(*args, **kwargs):
            spec = real_read(*args, **kwargs)
            (self.directory / 'checks.json').write_text(json.dumps(spec) + '\n')
            return spec
        with patch.object(runner, 'read_check_spec', side_effect=changed_spec), self.assertRaises(ValueError):
            runner.run(self.directory, 'checks.json')
        self.assertFalse((self.directory / 'handoff-report.json').exists())
        self.save_spec()
        real_check = runner.check_handoff
        def concurrent_report(*args, **kwargs):
            report = real_check(*args, **kwargs)
            (self.directory / 'handoff-report.json').write_text('concurrent report')
            return report
        with patch.object(runner, 'check_handoff', side_effect=concurrent_report), \
                patch.object(runner.seal_delivery, 'seal') as seal, self.assertRaises(FileExistsError):
            runner.run(self.directory, 'checks.json')
        seal.assert_not_called()
        self.assertEqual((self.directory / 'handoff-report.json').read_text(), 'concurrent report')
        self.assertTrue((self.directory / 'source.blend').stat().st_mode & 0o222)

    def test_seal_boundary_rejects_changed_input_and_changed_report(self):
        self.save_spec()
        original_seal = seal_delivery.seal
        for name in ('source.blend', 'handoff-report.json'):
            original = (self.directory / 'source.blend').read_bytes()
            original_hash = hashlib.sha256(original).hexdigest()
            def changed_before_seal(*args, **kwargs):
                (self.directory / name).write_bytes(b'changed at seal boundary')
                return original_seal(*args, **kwargs)
            with patch.object(runner.seal_delivery, 'seal', side_effect=changed_before_seal), \
                    self.assertRaisesRegex(ValueError, 'File differs from checked evidence: ' + name):
                runner.run(self.directory, 'checks.json')
            self.assertFalse((self.directory / 'SHA256SUMS').exists())
            for input_name in ('model.obj', 'source.blend', 'checks.json', 'handoff-report.json'):
                self.assertTrue((self.directory / input_name).stat().st_mode & 0o222)
            if name == 'source.blend':
                evidence = json.loads((self.directory / 'handoff-report.json').read_text())
                self.assertEqual(evidence['files'][name]['sha256'], original_hash)
                self.assertNotEqual(hashlib.sha256((self.directory / name).read_bytes()).hexdigest(), original_hash)
            (self.directory / 'source.blend').write_bytes(original)
            (self.directory / 'handoff-report.json').unlink()

    def test_sealer_expected_hash_mapping_is_strict_and_verify_uses_it(self):
        obj = self.directory / 'model.obj'
        expected = {'model.obj': hashlib.sha256(obj.read_bytes()).hexdigest()}
        for hashes in ({}, {'model.obj': '0'*63}, {'model.obj': 'Z'*64},
                       {'model.obj': '0'*64, 'extra': '0'*64}, []):
            with self.assertRaises(ValueError):
                seal_delivery.seal(self.directory, ['model.obj'], 'SHA256SUMS', expected_hashes=hashes)
            self.assertTrue(obj.stat().st_mode & 0o222)
            self.assertFalse((self.directory / 'SHA256SUMS').exists())
        seal_delivery.seal(self.directory, ['model.obj'], 'SHA256SUMS', expected_hashes=expected)
        seal_delivery.seal(self.directory, ['model.obj'], 'SHA256SUMS', verify=True, expected_hashes=expected)
        with self.assertRaisesRegex(ValueError, 'differs from checked evidence'):
            seal_delivery.seal(self.directory, ['model.obj'], 'SHA256SUMS', verify=True,
                               expected_hashes={'model.obj':'0'*64})

    def test_direct_spec_resource_budgets_precede_file_hashing(self):
        deep = None
        for _ in range(34):
            deep = [deep]
        cases = [dict(self.spec, extra='x' * 65537), dict(self.spec, extra=[None] * 65537),
                 dict(self.spec, extra=deep), {('k'*65537): None}]
        for spec in cases:
            with patch.object(mesh_handoff, '_hash') as hash_file, self.assertRaises(ValueError):
                check_handoff(self.directory, spec)
            hash_file.assert_not_called()

    def test_exact_orientation_overrides_cancellation_in_float_volume_without_probes(self):
        points = [(0,0,0), (-32966631905,-123472634,-11853372848),
                  (-15389351,-57639,-5533344), (-2104655207,-7882738,-756742847)]
        faces = [(1,2,0), (3,1,0), (2,3,0), (3,2,1)]
        self.spec.pop('material_probes')
        def write(reverse):
            text = ''.join('v ' + ' '.join(map(str, point)) + '\n' for point in points)
            for face in faces:
                indices = tuple(reversed(face)) if reverse else face
                text += 'f ' + ' '.join(str(index + 1) for index in indices) + '\n'
            (self.directory / 'model.obj').write_text(text)
        write(False)
        report = check_handoff(self.directory, self.spec)
        self.assertGreater(report['checks']['topology']['signed_volume'], 0)
        self.assertTrue(report['checks']['self_intersections']['ok'])
        self.assertFalse(report['checks']['exact_orientation']['ok'])
        self.assertIn('positive exact net signed volume', report['checks']['exact_orientation']['error'])
        self.assertFalse(report['ok'])
        self.save_spec()
        with patch.object(runner.seal_delivery, 'seal') as seal:
            self.assertFalse(runner.run(self.directory, 'checks.json')['ok'])
            seal.assert_not_called()
        self.assertFalse((self.directory / 'SHA256SUMS').exists())
        write(True)
        report = check_handoff(self.directory, self.spec)
        self.assertLess(report['checks']['topology']['signed_volume'], 0)
        self.assertTrue(report['checks']['exact_orientation']['ok'])
        self.assertTrue(report['checks']['closed_solid']['ok'])
        self.assertTrue(report['ok'], report)

    def test_portable_sdk_uses_configured_rust_binary_without_repository_scripts(self):
        sdk = self.directory / 'sdk'
        shutil.copytree(ROOT/'sdk/python', sdk, ignore=shutil.ignore_patterns('__pycache__'))
        code = 'import mesh; from mesh_handoff import check_handoff; assert mesh.check_handoff is check_handoff'
        result = subprocess.run([sys.executable, '-c', code], cwd=self.directory,
                                env=dict(os.environ, PYTHONPATH=str(sdk)), capture_output=True, text=True, timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.save_spec()
        portable = self.directory / 'runner'
        portable.mkdir()
        for name in ('check_handoff.py', 'seal_delivery.py'):
            shutil.copy2(ROOT/'scripts'/name, portable/name)
        rust_bin = (
            os.environ.get('MESH_GEOMETRY_BINARY')
            or os.environ.get('MOLD_BINARY')
            or str(ROOT / 'target/release/mesh-cli' if (ROOT / 'target/release/mesh-cli').is_file() else ROOT / 'target/release/mold')
        )
        result = subprocess.run([sys.executable, str(portable/'check_handoff.py'),
                                 '--directory', str(self.directory.resolve()), '--spec', 'checks.json'],
                                cwd=portable, env=dict(os.environ, PYTHONPATH=str(sdk.resolve()),
                                    MESH_GEOMETRY_BINARY=rust_bin),
                                capture_output=True, text=True, timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(json.loads(result.stdout)['sealed'])


if __name__ == '__main__':
    unittest.main()
