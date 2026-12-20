"""Retained independent dimensions: Python guards and opt-in reference integration.

Set MESH_TEST_BINARY to test a binary containing the native target commands.
"""
import copy
from contextlib import redirect_stdout
import io
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
import mesh
from mold._legacy.mesh_dimension_policy import retained_dimension_policy, prepare_dimension_policy
from mold._legacy.mesh_measure import dimension_cli_options
from mold._legacy.mesh_output import save_full_history, verify_reopen
from mold._legacy.mesh_solid_cli import main as solid_main
from mold._legacy.mesh_source_edit import main as source_main
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import ProgramDocument


def target():
    return dict(kind='simple_prism', dimensions={'reach': 2},
                outline=[[{'parameter': 'reach', 'scale': -.5}, -.5],
                         [{'parameter': 'reach', 'scale': .5}, -.5],
                         [{'parameter': 'reach', 'scale': .5}, .5],
                         [{'parameter': 'reach', 'scale': -.5}, .5]],
                height=1, origin=[0, 0, -.5], tolerance=1e-6,
                volume_tolerance=1e-6, max_triangles=12)


class TargetTests(unittest.TestCase):
    def test_descriptor_retains_references_and_changes_only_declared_values(self):
        spec = target()
        frozen = copy.deepcopy(spec)
        saved, policy = retained_dimension_policy(spec, target_values={'reach': 3})
        expected = copy.deepcopy(spec)
        expected['dimensions']['reach'] = 3
        self.assertEqual(saved, expected)
        self.assertEqual(spec, frozen)
        self.assertEqual(policy['checks']['bounds']['max'], [1.5, .5, .5])
        for overrides in ({'length': 3}, {'reach': True}, {'reach': 2**53+1},
                          {'reach': float('inf')}):
            with self.subTest(overrides=overrides), self.assertRaises(ValueError):
                retained_dimension_policy(spec, target_values=overrides)
        for field in ('tolerance', 'max_triangles', 'volume_tolerance', 'samples'):
            with self.subTest(field=field), self.assertRaises(ValueError):
                retained_dimension_policy({**spec, field: {'parameter': 'reach'}})

    def test_descriptor_limits_and_invalid_json(self):
        for bad in ({**target(), 'height': float('nan')},
                    {**target(), 'outline': [(0, 0)]},
                    {**target(), 'extra': 'x' * 65536},
                    {**target(), 'extra': [0] * 4096}):
            with self.assertRaises(ValueError):
                retained_dimension_policy(bad)
        cycle = target()
        cycle['extra'] = cycle
        with self.assertRaisesRegex(ValueError, 'depth/node'):
            retained_dimension_policy(cycle)

    def test_saved_reuse_guards_and_no_raw_check_overrides(self):
        snapshot = {'document_id': 2**63+1, 'revision': 2**63+3}
        response = dict(snapshot, target_revision=snapshot['revision'], target=target())
        client = Mock()
        client.call.return_value = response
        retained, checks, export_checks = prepare_dimension_policy(
            client, snapshot, use_saved_target=True, target_values={'reach': 3})
        self.assertEqual(retained['dimensions'], {'reach': 3})
        self.assertIn('bounds', checks)
        self.assertIn('panels', export_checks)
        client.call.assert_called_once_with({'command': 'read_dimension_target'})
        for change in ({'target': None}, {'target_revision': None},
                       {'target_revision': snapshot['revision']-1},
                       {'revision': 4}, {'document_id': 4}):
            client.call.return_value = dict(response, **change)
            with self.assertRaises(ValueError):
                prepare_dimension_policy(client, snapshot, use_saved_target=True)
        for options in ({'dimension_policy': target(), 'checks': {}},
                        {'use_saved_target': True, 'export_checks': {}},
                        {'dimension_policy': target(), 'use_saved_target': True},
                        {'target_values': {}}, {'use_saved_target': 1}):
            with self.assertRaises(ValueError):
                prepare_dimension_policy(client, snapshot, **options)

    def test_missing_or_stale_target_rejects_before_edit(self):
        local = ROOT / 'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=local) as directory:
            source = Path(directory) / 'source.mesh.json'
            source.write_text('original')
            before = {'document_id': 17, 'revision': 20}
            for function, module, document, args in (
                    (mesh.revise, 'mesh_author', 'ProgramDocument', {'length': 3}),
                    (mesh.patch_source, 'mesh_source_edit', 'ProgramSourceDocument', [])):
                for stale in (None, 19):
                    with patch(module + '.Client') as client, patch(module + '.' + document) as doc:
                        doc.return_value.load.return_value = before
                        client.return_value.__enter__.return_value.call.return_value = dict(
                            before, target_revision=stale, target=target())
                        with self.assertRaisesRegex(ValueError, 'missing or stale'):
                            function(source, args, binary='unused', use_saved_target=True,
                                     out=Path(directory) / 'out')
                        doc.return_value.set_parameters.assert_not_called()
                        doc.return_value.edit_steps.assert_not_called()
                        self.assertFalse((Path(directory) / 'out').exists())
            self.assertEqual(source.read_text(), 'original')

    def test_retained_save_never_falls_back(self):
        document = Mock()
        document.client.call.side_effect = RuntimeError('unsupported command')
        with self.assertRaisesRegex(RuntimeError, 'unsupported'):
            save_full_history(document, 'unused', dimension_target=target(), expected_revision=9)
        document.client.call.assert_called_once_with({
            'command': 'save_with_dimension_target', 'path': 'unused',
            'expected_revision': 9, 'target': target()})
        document.save.assert_not_called()

    def test_verified_delivery_reads_actual_target_and_rejects_mismatch(self):
        identity = {'document_id': 7, 'revision': 9}
        live = Mock()
        live.call.return_value = {'backend': 'explicit-reference', 'adapter': None}
        changed = target()
        changed['dimensions']['reach'] = 3
        for response in (dict(identity, target_revision=8, target=target()),
                         dict(identity, target_revision=9, target=changed)):
            with patch('mold._legacy.mesh_output.Client') as other, patch('mold._legacy.mesh_output.ProgramDocument') as document:
                document.return_value.load.return_value = identity
                other.return_value.__enter__.return_value.call.side_effect = [
                    {'backend': 'explicit-reference', 'adapter': None}, response]
                with self.assertRaises(ValueError):
                    verify_reopen(live, Path('unused'), Path('unused.obj'), saved=identity,
                                  expected_dimension_target=target())
                document.return_value.export_obj.assert_not_called()

    def test_cli_legacy_and_explicit_retention_routes(self):
        from argparse import Namespace
        local = ROOT / 'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=local) as directory:
            path = Path(directory) / 'target.json'
            path.write_text(json.dumps(target()))
            args = Namespace(dimension_policy=path, checks=None, export_checks=None,
                             target=[['reach=3']], retain_target=False, use_saved_target=False)
            self.assertEqual(set(dimension_cli_options(args)), {'checks', 'export_checks'})
            args.retain_target = True
            self.assertEqual(dimension_cli_options(args)['dimension_policy'], target())
            args.dimension_policy = None
            args.retain_target = False
            args.use_saved_target = True
            self.assertEqual(dimension_cli_options(args), {'use_saved_target': True,
                                                          'target_values': {'reach': 3.0}})
            for change in ({'checks': path}, {'export_checks': path},
                           {'dimension_policy': path}, {'retain_target': True}):
                with self.assertRaises(ValueError):
                    dimension_cli_options(Namespace(**(vars(args) | change)))


@unittest.skipUnless(os.environ.get('MESH_TEST_BINARY'),
                     'Set MESH_TEST_BINARY; native target command required, explicit CPU reference')
class NativeTargetTests(unittest.TestCase):
    def setUp(self):
        self.binary = Path(os.environ['MESH_TEST_BINARY']).resolve(strict=True)
        local = ROOT / 'artifacts/local'
        local.mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(dir=local, prefix='dimension-target-test-')
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)

    def fresh_target(self, path):
        with Client(self.binary, reference=True) as client:
            snapshot = ProgramDocument(client).load(path)
            result = client.call({'command': 'read_dimension_target'})
        self.assertEqual(result['document_id'], snapshot['document_id'])
        self.assertEqual(result['revision'], snapshot['revision'])
        self.assertEqual(result['target_revision'], snapshot['revision'])
        return result

    def test_sdk_build_revise_patch_and_failure_publication(self):
        program = mesh.Program().add('body', 'box', size=[mesh.Parameter('length', 2, 1, 4), 1, 1])
        original = mesh.build(program, binary=self.binary, reference=True, verify=True,
                              dimension_policy=target(), out=self.directory / 'build')
        source = Path(original['paths']['native'])
        frozen = source.read_bytes()
        self.assertEqual(self.fresh_target(source)['target'], target())
        for verify in (False, True):
            bad = self.directory / ('failed-' + str(verify))
            with self.assertRaises(ValueError):
                mesh.revise(source, {'length': 3}, binary=self.binary, reference=True,
                            verify=verify, use_saved_target=True, out=bad)
            self.assertFalse(bad.exists())
        revised = mesh.revise(source, {'length': 3}, expected_parameters={'length': 2},
                              binary=self.binary, reference=True, verify=True, receipt=True,
                              use_saved_target=True, target_values={'reach': 3},
                              out=self.directory / 'revise')
        expected = target()
        expected['dimensions']['reach'] = 3
        self.assertEqual(self.fresh_target(revised['paths']['native'])['target'], expected)
        self.assertEqual(revised['verification']['dimension_target']['target'], expected)
        with Client(self.binary, reference=True) as client:
            loaded = ProgramDocument(client).load(source)
            old_size = loaded['program']['steps'][0]['action']['size'][0]
        patched = mesh.patch_source(source, [dict(step='body', path=['action', 'size', 0],
                                                expected=old_size, value=3.0)],
                                    binary=self.binary, reference=True, verify=True, receipt=True,
                                    use_saved_target=True, target_values={'reach': 3},
                                    out=self.directory / 'patch')
        self.assertEqual(self.fresh_target(patched['paths']['native'])['target'], expected)
        collision = self.directory / 'collision'
        collision.mkdir()
        (collision / 'model.obj').write_text('keep')
        with self.assertRaises(FileExistsError):
            mesh.build(program, binary=self.binary, reference=True,
                       dimension_policy=target(), out=collision)
        self.assertEqual([p.name for p in collision.iterdir()], ['model.obj'])
        self.assertEqual((collision / 'model.obj').read_text(), 'keep')
        with Client(self.binary, reference=True) as client:
            doc = ProgramDocument(client)
            doc.load(source)
            doc.set_parameters(length=3)
            stale = self.directory / 'stale.mesh.json'
            doc.save(stale)
        with self.assertRaisesRegex(ValueError, 'missing or stale'):
            mesh.revise(stale, {'length': 3.5}, binary=self.binary, reference=True,
                        use_saved_target=True, out=self.directory / 'stale-edit')
        self.assertEqual(source.read_bytes(), frozen)

    def test_cli_retention_discovery_and_one_edit(self):
        spec = dict(parameters={'length': dict(value=2, min=1, max=4)},
                    sketches={'end': {'outer': [[0, 0], [{'parameter': 'length'}, 0], [0, 1]]}},
                    solid=dict(kind='extrude', profile='end', height=1))
        policy = dict(kind='simple_prism', dimensions={'reach': 2}, height=1,
                      outline=[[0, 0], [{'parameter': 'reach'}, 0], [0, 1]],
                      tolerance=1e-6, volume_tolerance=1e-6, max_triangles=8)
        spec_path, target_path = self.directory / 'model.json', self.directory / 'target.json'
        spec_path.write_text(json.dumps(spec))
        target_path.write_text(json.dumps(policy))
        common = ['--binary', str(self.binary), '--reference']
        with redirect_stdout(io.StringIO()):
            self.assertEqual(solid_main(['build', *common, '--spec', str(spec_path),
                '--dimension-policy', str(target_path), '--retain-target', '--verify-reopen',
                '--out', str(self.directory / 'build')]), 0)
        source = self.directory / 'build/native.mesh.json'
        spec_path.unlink()
        target_path.unlink()
        for main, extra in ((solid_main, []), (source_main, [])):
            with redirect_stdout(io.StringIO()) as output:
                self.assertEqual(main(['inspect', *common, '--source', str(source),
                                       '--dimension-target', *extra]), 0)
            self.assertEqual(json.loads(output.getvalue())['dimension_target']['target'], policy)
        with redirect_stdout(io.StringIO()) as output:
            self.assertEqual(solid_main(['revise', *common, '--source', str(source),
                '--expect', 'length=2', '--set', 'length=3', '--use-saved-target',
                '--target', 'reach=3', '--verify-reopen', '--out', str(self.directory / 'edit')]), 0)
        result = json.loads(output.getvalue())
        policy['dimensions']['reach'] = 3
        self.assertEqual(self.fresh_target(result['paths']['native'])['target'], policy)


if __name__ == '__main__':
    unittest.main()
