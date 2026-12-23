#!/usr/bin/env python3
"""Indexed cage CLI routing, strict numeric parsing and reference delivery checks."""
import contextlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
import mesh
from mold._legacy.mesh_solid_cli import main


class CageCliTests(unittest.TestCase):
    def arguments(self):
        return ['move-indexed-region', '--source', 'source.json', '--step', 'body',
                '--group', 'rim', '--where', 'x=-0', '--where', 'z=.5', '--count', '2',
                '--axis', 'x', '--delta', '.125', '--tolerance', '1e-6',
                '--binary', 'kernel', '--reference', '--out', 'edited']

    def invoke(self, arguments):
        with contextlib.redirect_stdout(io.StringIO()) as stdout, contextlib.redirect_stderr(io.StringIO()) as stderr:
            try:
                status = main(arguments)
            except SystemExit as error:
                status = error.code
        return status, stdout.getvalue(), stderr.getvalue()

    def test_group_and_original_coordinate_conditions_dispatch(self):
        edit = Mock(return_value={'ok': True, 'selected_vertex_count': 2})
        with patch.dict(sys.modules, {'mold._legacy.mesh_cage_edit': SimpleNamespace(move_indexed_region=edit),
                                      'mesh_cage_edit': SimpleNamespace(move_indexed_region=edit)}):
            status, output, _ = self.invoke(self.arguments())
            self.assertEqual(status, 0)
            self.assertEqual(json.loads(output)['selected_vertex_count'], 2)
            edit.assert_called_once_with(Path('source.json'), step='body', group='rim',
                                         where={'x': -0., 'z': .5}, count=2, axis='x',
                                         delta=.125, to=None, tolerance=1e-6, require_convex=False,
                                         binary='kernel', reference=True, out=Path('edited'))
            self.assertEqual(str(edit.call_args.kwargs['where']['x']), '-0.0')

    def test_conditional_absolute_route_and_defaults(self):
        edit = Mock(return_value={'ok': True})
        args = ['move-indexed-region', '--source', 'source.json', '--step', 'body',
                '--where', 'z=1', '--count', '4', '--axis', 'z', '--to', '1.25', '--tolerance', '.00001']
        with patch.dict(sys.modules, {'mold._legacy.mesh_cage_edit': SimpleNamespace(move_indexed_region=edit),
                                      'mesh_cage_edit': SimpleNamespace(move_indexed_region=edit)}):
            self.assertEqual(self.invoke(args)[0], 0)
            options = edit.call_args.kwargs
            self.assertIsNone(options['group'])
            self.assertIsNone(options['delta'])
            self.assertEqual(options['to'], 1.25)
            self.assertEqual(options['out'], Path('.'))
            self.assertFalse(options['reference'])

    def test_numeric_literals_reject_before_edit(self):
        edit = Mock()
        with patch.dict(sys.modules, {'mold._legacy.mesh_cage_edit': SimpleNamespace(move_indexed_region=edit),
                                      'mesh_cage_edit': SimpleNamespace(move_indexed_region=edit)}):
            for option in ('--delta', '--to', '--tolerance', '--where'):
                for literal in ('9007199254740993', '9007199254740993.0', '1e-999', 'nan', 'inf'):
                    args = self.arguments()
                    if option == '--to':
                        args[args.index('--delta')] = '--to'
                    args[args.index(option) + 1] = ('x=' if option == '--where' else '') + literal
                    with self.subTest(option=option, literal=literal):
                        status, _, error = self.invoke(args)
                        self.assertEqual(status, 1)
                        self.assertFalse(json.loads(error)['ok'])
            edit.assert_not_called()

    def test_invalid_selection_and_motion_reject_before_edit(self):
        edit = Mock()
        with patch.dict(sys.modules, {'mold._legacy.mesh_cage_edit': SimpleNamespace(move_indexed_region=edit),
                                      'mesh_cage_edit': SimpleNamespace(move_indexed_region=edit)}):
            for option, value in (('--where', 'w=0'), ('--where', 'z=1'), ('--where', 'x'),
                                  ('--count', '0'), ('--count', '-1'), ('--count', '16385'), ('--step', ''),
                                  ('--group', ''), ('--tolerance', '-1')):
                args = self.arguments()
                args[args.index(option) + 1] = value
                with self.subTest(option=option, value=value):
                    self.assertEqual(self.invoke(args)[0], 1)
            self.assertEqual(self.invoke(self.arguments() + ['--to', '1'])[0], 2)
            args = self.arguments()
            for flag in ('--group', '--where', '--where'):
                index = args.index(flag)
                del args[index:index + 2]
            self.assertEqual(self.invoke(args)[0], 1)
            edit.assert_not_called()

class ReferenceCliTests(unittest.TestCase):
    def test_named_group_edit_in_a_standalone_working_directory(self):
        configured = os.environ.get('MESH_TEST_BINARY') or os.environ.get('MOLD_BINARY')
        if configured:
            binary = Path(configured).resolve()
        else:
            binary = (ROOT / 'target/release/mesh-cli').resolve()
            if not binary.is_file():
                binary = (ROOT / 'target/release/mold').resolve()
        if not binary.is_file():
            self.skipTest('existing release CLI required; no Rust build performed')
        local = ROOT / 'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='cage-cli-', dir=local) as directory:
            out = Path(directory)
            positions = [[0,0,0], [1,0,0], [1,1,0], [0,1,0],
                         [0,0,1], [1,0,1], [1,1,1], [0,1,1]]
            faces = [[3,2,1,0], [4,5,6,7], [0,1,5,4], [1,2,6,5], [2,3,7,6], [3,0,4,7]]
            program = mesh.Program().add('body', mesh.indexed_surface(positions, faces,
                                               vertex_groups={'rim': [4,5,6,7]}))
            source = mesh.build(program, binary=binary, reference=True, out=out/'initial', verify=True)
            native = Path(source['paths']['native'])
            immutable = native.read_bytes()
            env = dict(os.environ, PYTHONPATH=str(ROOT / 'sdk/python'))
            result = subprocess.run([sys.executable, '-m', 'mesh', 'move-indexed-region',
                '--source', str(native), '--step', 'body', '--group', 'rim', '--count', '4',
                '--axis', 'z', '--to', '1.125', '--tolerance', '1e-6', '--binary', str(binary),
                '--reference', '--out', str(out/'edited')], cwd=out, env=env,
                text=True, capture_output=True, timeout=60)
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report['selected_vertex_count'], 4)
            self.assertTrue(report['verification']['submitted_export_from_second_fresh_process'])
            self.assertEqual(native.read_bytes(), immutable)
            self.assertTrue(Path(report['paths']['native']).is_file())
            self.assertTrue(Path(report['paths']['obj']).is_file())
            self.assertTrue(Path(report['paths']['receipt']).is_file())


if __name__ == '__main__':
    unittest.main()
