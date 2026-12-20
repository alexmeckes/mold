"""Original-value guards reject wrong sources before mutation or publication."""
import copy
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mold._legacy.mesh_author import build, revise
from mold._legacy.mesh_parameter_guard import check_parameter_expectations, parameter_value, parse_parameter_value
from mold._legacy.mesh_solid_cli import _updates


class ParameterGuardTests(unittest.TestCase):
    def test_numbers_and_cli_literals(self):
        for value in (True, None, '1', float('inf'), float('nan'), 2**53 + 1, 10**400):
            with self.subTest(value=repr(value)[:30]), self.assertRaises(ValueError):
                parameter_value(value)
        for value in (2**53, 2**53 + 2, -.125, -0.0):
            self.assertIs(parameter_value(value), value)
        for text in ('9007199254740993', '9007199254740993.0', '9007199254740993e0', 'inf', 'nan', '1e400', '1e-999', '-1e-999'):
            with self.subTest(text=text), self.assertRaises(ValueError):
                _updates([['dimension=' + text]])
        self.assertEqual(_updates([['a=.14'], ['b', '2e-3']]), {'a': .14, 'b': .002})
        self.assertEqual(parse_parameter_value('9007199254740994'), 9007199254740994)
        self.assertEqual(__import__('math').copysign(1, parse_parameter_value('-0')), -1)
        with self.assertRaisesRegex(ValueError, '--expect'):
            _updates([['a=1'], ['a=1']], '--expect')

    def test_guard_signed_zero_and_unchanged_parameter(self):
        program = {'parameters': {'width': {'value': .5}, 'datum': {'value': -0.0}}}
        frozen = copy.deepcopy(program)
        self.assertEqual(check_parameter_expectations(program, {'width': .5, 'datum': -0.0}),
                         {'width': .5, 'datum': -0.0})
        for expected in ({'width': .6}, {'datum': 0.0}, {'missing': 1}, {'width': True},
                         {'width': float('nan')}, {'width': 2**53 + 1}, [('width', .5)]):
            with self.subTest(expected=expected), self.assertRaises(ValueError):
                check_parameter_expectations(program, expected)
        self.assertEqual(program, frozen)

    def test_revise_rejections_never_mutate_or_publish(self):
        with tempfile.TemporaryDirectory() as scratch:
            source = Path(scratch)/'source.mesh.json'
            source.write_text('frozen source')
            snapshot = {'program': {'parameters': {'width': {'value': .5}}}}
            for verify in (False, True):
                for values, expected in (({'width': .7}, {'width': .6}),
                                         ({'width': .7}, {'width': float('nan')}),
                                         ({'width': 2**53+1}, {'width': .5})):
                    with self.subTest(verify=verify, values=values, expected=expected):
                        with patch('mold._legacy.mesh_author.Client') as client, patch('mold._legacy.mesh_author.ProgramDocument') as document, patch('mold._legacy.mesh_author._publish') as publish:
                            document.return_value.load.return_value = snapshot
                            with self.assertRaises(ValueError):
                                revise(source, values, expected_parameters=expected,
                                       binary='unused', verify=verify, out=Path(scratch)/'out')
                            document.return_value.set_parameters.assert_not_called()
                            publish.assert_not_called()
            self.assertEqual(source.read_text(), 'frozen source')
            self.assertFalse((Path(scratch)/'out').exists())


@unittest.skipUnless(os.environ.get('MESH_TEST_BINARY'), 'Set MESH_TEST_BINARY; explicit CPU reference')
class NativeGuardTests(unittest.TestCase):
    def test_cell_and_ring_sources(self):
        from mesh import Parameter, Program, cell_solid, ring_solid
        width = Parameter('width', 1, .5, 2)
        cells = Program().add('body', cell_solid([0,width], [0,1], [0,1], [(0,0,0)]))
        height = Parameter('height', 1, .5, 2)
        rings = Program().add('body', ring_solid([
            [(0,0,0),(1,0,0),(1,1,0),(0,1,0)],
            [(0,0,height),(1,0,height),(1,1,height),(0,1,height)]], side_triangles=False))
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            for name, program, parameter in (('cell',cells,'width'), ('ring',rings,'height')):
                first = build(program, binary=os.environ['MESH_TEST_BINARY'], reference=True, out=root/name)
                source = Path(first['paths']['native'])
                frozen = source.read_bytes()
                for verify in (False, True):
                    failed = root/(name+'-failed-'+str(verify))
                    with self.assertRaisesRegex(ValueError, 'expectation failed'):
                        revise(source, {parameter: 1.5}, expected_parameters={parameter: .75},
                               binary=os.environ['MESH_TEST_BINARY'], reference=True, verify=verify, out=failed)
                    self.assertFalse(failed.exists())
                second = revise(source, {parameter: 1.5}, expected_parameters={parameter: 1},
                                binary=os.environ['MESH_TEST_BINARY'], reference=True, verify=True,
                                receipt=True, out=root/(name+'-edited'))
                self.assertEqual(second['edit_receipt']['expected_parameters'], {parameter: 1.0})
                self.assertEqual(second['parameters'][parameter]['value'], 1.5)
                self.assertTrue(second['verification']['reproducible_export_bytes'])
                self.assertEqual(source.read_bytes(), frozen)


if __name__ == '__main__':
    unittest.main()
