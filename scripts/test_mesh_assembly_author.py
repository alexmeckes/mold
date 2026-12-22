"""Focused generic named assembly delivery checks, using explicit CPU execution."""
import json
import subprocess
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch, Mock

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
sys.path.insert(0, str(ROOT / 'scripts/oracles'))
from mold._legacy.mesh_assembly_author import build_assembly, revise_assembly, _names, _edit, _check_spec, _check_export, repeated_dimensions, assembly_box_policy
from mold._legacy.mesh_delivery import _hash
from mold._legacy.mesh_layout import Layout
from python_export_checks.mesh_assembly_author import _check_export as oracle_check_export


class NamesTests(unittest.TestCase):
    def test_export_spec_rejects_misspellings_and_implicit_tolerance(self):
        for spec in ({}, {'tolerence': 0}, {'tolerance': -1}, {'tolerance': True},
                     {'bounds': {'a': {'min': [0, 0, 0], 'max': [1, 1, 1]}}},
                     {'max_triangles': True}, {'closed_outward': 1},
                     {'bounds': {'a': {'min': [0, 0, 0], 'max': [1, 1, 1], 'extra': 1}}, 'tolerance': 0}):
            with self.subTest(spec=spec), self.assertRaises(ValueError):
                _check_spec(spec)

    def test_distance_spec_types_and_limits(self):
        valid = {'axis': 'x', 'from': ['a', 'min'], 'to': ['a', 'max'], 'metres': 1}
        self.assertEqual(_check_spec({'tolerance': 0, 'distances': [valid]})['distances'][0]['metres'], 1.0)
        bad = [None, (), [dict(valid, extra=1)], [dict(valid, axis=True)],
               [dict(valid, axis='X')], [dict(valid, metres=True)], [dict(valid, metres=float('nan'))],
               [dict(valid, metres=2**53+1)], [dict(valid, **{'from': ('a','min')})],
               [dict(valid, **{'from': ['a','minimum']})], [dict(valid, to=['','max'])],
               [dict(valid, to=[[], 'max'])], [valid]*257, [{'axis':'x'}]]
        with self.assertRaisesRegex(ValueError, 'explicit tolerance'):
            _check_spec({'distances': [valid]})
        for distances in bad:
            with self.subTest(distances=str(distances)[:100]), self.assertRaises(ValueError):
                _check_spec({'tolerance': 0, 'distances': distances})

    def test_repeated_dimensions_complete_and_directional(self):
        checks = repeated_dimensions(['a', 'b', 'c'], axis='x', width=.6, spacing=.05,
                                     start=['base', 'min'], end=['base', 'max'], reveals=(.05, .05))
        self.assertEqual(len(checks), 7)
        self.assertEqual([c['from'][0] for c in checks[:3]], ['a', 'b', 'c'])
        self.assertEqual(checks[-1]['to'], ['base', 'max'])
        reverse = repeated_dimensions(['c', 'b', 'a'], axis='z', width=2, spacing=.1, direction=-1)
        self.assertEqual(reverse[0], dict(axis='z', **{'from': ['c', 'max'], 'to': ['c', 'min'], 'metres': -2.0}))
        for kwargs in ({'names': []}, {'names': ['a', 'a']}, {'names': ['a\n']},
                       {'width': 2**53+1}, {'width': True}, {'spacing': float('inf')},
                       {'width': 0}, {'spacing': -1}, {'axis': 'X'}, {'direction': True},
                       {'direction': 0}, {'start': ['base', 'min']},
                       {'start': ['base', 'min'], 'end': ['base', 'max'], 'reveals': (-1, 0)},
                       {'start': ['a', 'min'], 'end': ['base', 'max'], 'reveals': (0, 0)}):
            args = dict(names=['a', 'b'], axis='x', width=1, spacing=.1)
            args.update(kwargs)
            with self.subTest(kwargs=kwargs), self.assertRaises(ValueError):
                repeated_dimensions(**args)

    def test_repeated_dimensions_checks_every_member_and_rejects_unknown(self):
        instances = [dict(name=name, bounds={'min': [x, 0, 0], 'max': [x+1, 1, 1]}, counts={})
                     for name, x in [('a', 0), ('b', 1.1), ('c', 2.2)]]
        decoded = dict(ok=True, coordinate_system='native_z_up_metres', instances=instances,
                       counts={'drawn_triangles': 36})
        distances = repeated_dimensions(['a', 'b', 'c'], axis='x', width=1, spacing=.1)
        spec = _check_spec(dict(tolerance=1e-6, distances=distances))
        with patch('mold._legacy.mesh_glb_check.check_glb', return_value=decoded), patch('mold._legacy.mesh_assembly_author._hash', return_value='test'):
            self.assertEqual(len(_check_export(Path('unused'), spec, {'instances': instances})['distances']), 5)
            large_limit = dict(spec, max_triangles=2**80 + 1)
            self.assertEqual(_check_export(Path('unused'), large_limit, {'instances': instances})
                             ['policy']['max_triangles'], 2**80 + 1)
            for index in range(3):
                instances[index]['bounds']['max'][0] += .01
                with self.subTest(index=index), self.assertRaisesRegex(ValueError, 'distance assertion'):
                    _check_export(Path('unused'), spec, {'instances': instances})
                instances[index]['bounds']['max'][0] -= .01
            spec['distances'] = repeated_dimensions(['a', 'missing'], axis='x', width=1, spacing=.1)
            with self.assertRaisesRegex(ValueError, 'unknown drawn'):
                _check_export(Path('unused'), spec, {'instances': instances})

    def test_box_policy_independent_targets_and_guards(self):
        import copy
        fixed = {'frame': {'min': [0, 0, 0], 'max': [4, 1, 2]}}
        row = dict(names=['a', 'b', 'c'], axis='x', start=['frame', 'min'],
                   end=['frame', 'max'], reveals=[.1, .1], gap=.1,
                   transverse={'y': [0, .1], 'z': [.2, 1.8]})
        def policy(r=row, f=fixed, tolerance=1e-6):
            return assembly_box_policy(f, rows=[r], tolerance=tolerance, max_triangles=48)
        result = policy()
        self.assertEqual(len(result['bounds']), 4)
        self.assertEqual(len(result['distances']), 7)
        self.assertTrue(result['closed_outward'])
        self.assertEqual(result['bounds']['b']['min'][1:], [0, .2])
        self.assertEqual(set(fixed), {'frame'})
        reverse = dict(row, names=['c', 'b', 'a'], start=['frame','max'], end=['frame','min'], direction=-1)
        self.assertEqual(policy(reverse)['bounds'], result['bounds'])
        for changed in (dict(row, names=['a','a']), dict(row, names=['frame']),
                        dict(row, end=['missing','max']), dict(row, gap=4),
                        dict(row, transverse={'y': [0,.1]}), dict(row, typo=True)):
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                policy(changed)
        with self.assertRaises(ValueError):
            assembly_box_policy(fixed, rows=[row,row], tolerance=.002, max_triangles=100)
        # A permissive tolerance cannot conceal finite positive increments that collapse.
        huge = {'frame': {'min': [1e16,0,0], 'max': [1e16+8,1,2]}}
        with self.assertRaisesRegex(ValueError, 'collapse'):
            policy(f=huge, tolerance=100)
        with self.assertRaises(ValueError):
            policy(tolerance=0)
        decoded = dict(ok=True, coordinate_system='native_z_up_metres', counts={'drawn_triangles':48},
                       instances=[dict(name=n, bounds=copy.deepcopy(b), counts={'closed_outward':True,'signed_volume':1})
                                  for n,b in result['bounds'].items()])
        with patch('mold._legacy.mesh_glb_check.check_glb', return_value=decoded), patch('mold._legacy.mesh_assembly_author._hash', return_value='test'):
            _check_export(Path('unused'), result, {'instances':decoded['instances']})
            decoded['instances'][2]['bounds']['max'][0] += .01
            with self.assertRaisesRegex(ValueError, 'bounds differ|distance assertion'):
                _check_export(Path('unused'), result, {'instances':decoded['instances']})

    def test_ambiguous_drawn_names_reject(self):
        decoded = dict(ok=True, coordinate_system='native_z_up_metres', instances=[{'name': 'a'}, {'name': 'a'}])
        with patch('mold._legacy.mesh_glb_check.check_glb', return_value=decoded):
            with self.assertRaisesRegex(ValueError, 'ambiguous'):
                _check_export(Path('unused'), {'tolerance': 0}, {'instances': []})

    def test_edit_rejects_changed_sign_value_and_retained_bounds(self):
        import copy
        before = dict(asset_id='asset', revision=1, parametric={
            'parameters': {'offset': {'value': 1.0, 'min': -2.0, 'max': 2.0}},
            'bindings': [{'tolerance': -0.0}]})
        for requested, retained, corrupt in ((-0.0, 0.0, False), (0.5, 0.6, False),
                                              (0.5, 0.5, True)):
            after = copy.deepcopy(before)
            after['revision'] = 2
            after['parametric']['parameters']['offset']['value'] = retained
            if corrupt:
                after['parametric']['bindings'][0]['tolerance'] = 0.0
            asset = Mock()
            asset.inspect.side_effect = [before, after]
            with self.subTest(requested=requested, retained=retained, corrupt=corrupt), self.assertRaises(ValueError):
                _edit(asset, {'offset': requested})
        after = copy.deepcopy(before)
        after['revision'] = 2
        after['parametric']['parameters']['offset']['value'] = -0.0
        asset = Mock()
        asset.inspect.side_effect = [before, after]
        receipt = _edit(asset, {'offset': -0.0})
        self.assertEqual(json.dumps(receipt['parameters']['offset']['after']), '-0.0')

    def test_names_are_distinct_simple_files(self):
        for name in ('../x', '/x', 'a/b', 'a\\b', '', '.', '..', 'a\n'):
            with self.subTest(name=name), self.assertRaises(ValueError):
                _names(name, 'x.glb', 'proof.json')
        with self.assertRaises(ValueError):
            _names('same', 'same', 'proof')


@unittest.skipUnless((ROOT / 'target/release/mesh-cli').is_file(), 'existing release CLI required')
class NativeTests(unittest.TestCase):
    def test_cli_inspects_and_guards_the_frozen_source(self):
        layout = Layout()
        width = layout.parameter("width", 2, min=1, max=4)
        layout.box("beam", lo=(0, 0, 0), hi=(width, .5, 1))
        binary = ROOT / "target/release/mesh-cli"
        local = ROOT / "artifacts/local"
        local.mkdir(exist_ok=True, parents=True)
        with tempfile.TemporaryDirectory(dir=local) as directory:
            root = Path(directory)
            first = build_assembly(layout, out=root / "build", translation_tolerance=1e-6,
                                   binary=binary, reference=True)
            source = Path(first["paths"]["native"])
            old_hash = _hash(source)

            def cli(command, *arguments, expected_exit=0):
                proc = subprocess.run([sys.executable, ROOT / "sdk/python/mesh.py", command,
                                       "--reference", "--binary", binary, "--source", source, *arguments],
                                      capture_output=True, text=True, cwd=root, timeout=60)
                self.assertEqual(proc.returncode, expected_exit, proc.stderr)
                return json.loads(proc.stderr if expected_exit else proc.stdout)

            inspected = cli("inspect-assembly")
            self.assertEqual(inspected["parameters"]["width"]["value"], 2)
            self.assertEqual(inspected["instances"], ["beam"])
            guard = ["--expect", "width=2", "--set", "width=3"]
            policy = root / "checks.json"
            policy.write_text(json.dumps({"closed_outward": True, "max_triangles": 12,
                                          "tolerance": 1e-6,
                                          "bounds": {"beam": {"min": [0, 0, 0], "max": [3, .5, 1]}}}))
            revised = cli("revise-assembly", *guard, "--out", root / "edit", "--export-checks", policy,
                          "--native-name", "beam.mesh", "--glb-name", "beam.glb", "--evidence-name", "record.json")
            self.assertEqual(revised["edit"]["expected_parameters"], {"width": 2})
            self.assertEqual(revised["edit"]["asset_id"], inspected["asset_id"])
            self.assertEqual(revised["edit"]["source_sha256"], old_hash)
            self.assertTrue(revised["export_checks"]["ok"])
            self.assertEqual(revised, json.loads((root / "edit/record.json").read_text()))
            bad = cli("revise-assembly", "--set", "width=3", "--expect", "width=4",
                      "--out", root / "bad", expected_exit=1)
            self.assertFalse(bad["ok"])
            self.assertIn("width", bad["error"])
            self.assertFalse((root / "bad").exists())
            self.assertEqual(_hash(source), old_hash)

    def test_build_revise_identity_measurements_and_failures(self):
        layout = Layout()
        extent = layout.parameter('extent', 2, min=1, max=4)
        layout.box('base', lo=(0, 0, 0), hi=(extent, 1, 1))
        layout.box('cap', lo=(0, 0, 1), hi=(extent, 1, 1.5))
        options = dict(binary=ROOT / 'target/release/mesh-cli', reference=True)
        local = ROOT / 'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='assembly-author-', dir=local) as scratch:
            root = Path(scratch)
            (root / 'notes.txt').write_text('preserve')
            replace = Path.replace
            with patch('mold._legacy.mesh_delivery.Path.replace', autospec=True, side_effect=replace) as promotion:
                first = build_assembly(layout, out=root, translation_tolerance=1e-6,
                                       native_name='parts.mesh', glb_name='parts.glb', evidence_name='proof.json', export_checks={'tolerance': 1e-6, 'closed_outward': True, 'max_triangles': 24,
                                       'distances': [
                                           {'axis':'x','from':['base','min'],'to':['base','max'],'metres':2},
                                           {'axis':'z','from':['base','max'],'to':['cap','min'],'metres':0},
                                           {'axis':'z','from':['cap','max'],'to':['base','min'],'metres':-1.5}]}, **options)
            promotion.assert_called_once()
            self.assertEqual(promotion.call_args.args[0].name, 'reopened.glb')
            self.assertEqual(promotion.call_args.args[1].name, 'model.glb')
            self.assertEqual(json.loads((root / 'proof.json').read_text()), first)
            self.assertTrue(first['submitted_export_from_second_fresh_process'])
            self.assertEqual(first['native_sha256'], _hash(root / 'parts.mesh'))
            self.assertEqual(first['export_sha256'], _hash(root / 'parts.glb'))
            self.assertEqual({p['name'] for p in first['measurements']['instances']}, {'base', 'cap'})
            from mold._legacy.mesh_delivery import deliver
            from mold._legacy.mesh_kernel import Client
            from mold._legacy.mesh_layout import Assembly
            with Client(options['binary'], reference=True) as client:
                Assembly.open(client, root / 'parts.mesh')
                legacy = deliver(client, root / 'legacy', kind='asset')
            self.assertNotIn('asset_inspection', legacy)
            self.assertNotIn('submitted_export_from_second_fresh_process', legacy)
            self.assertEqual(first['export_checks'], oracle_check_export(
                root / 'parts.glb', first['export_checks']['policy'], first['measurements']))
            self.assertEqual(first['export_checks']['counts']['drawn_triangles'], 24)
            self.assertEqual(first['export_checks']['export_sha256'], first['export_sha256'])
            for piece in first['export_checks']['instances'].values():
                self.assertTrue(piece['closed_outward'])
                self.assertGreater(piece['signed_volume'], 0)
            assertions = first['export_checks']['distances']
            for assertion, expected in zip(assertions, [2.0, 0.0, -1.5]):
                self.assertAlmostEqual(assertion['actual_metres'], expected, delta=1e-6)
                self.assertEqual(assertion['error_metres'], abs(assertion['signed_error_metres']))
                self.assertEqual(assertion['expected_metres'], expected)
                self.assertTrue(assertion['ok'])
            source_hash = _hash(root / 'parts.mesh')
            for distance in (
                    {'axis':'x','from':['base','min'],'to':['base','max'],'metres':999},
                    {'axis':'x','from':['missing','min'],'to':['base','max'],'metres':2}):
                with self.assertRaises(ValueError):
                    revise_assembly(root / 'parts.mesh', {}, out=root / 'failed-distance',
                                    export_checks={'tolerance':1e-6,'distances':[distance]}, **options)
                self.assertFalse((root / 'failed-distance').exists())
                self.assertEqual(_hash(root / 'parts.mesh'), source_hash)
            second = revise_assembly(root / 'parts.mesh', {'extent': 3}, out=root / 'revision',
                                     export_checks={'tolerance': 1e-6, 'closed_outward': True,
                                     'bounds': {'base': {'min': [0,0,0], 'max': [3,1,1]},
                                                'cap': {'min': [0,0,1], 'max': [3,1,1.5]}}}, **options)
            self.assertEqual(_hash(root / 'parts.mesh'), source_hash)
            self.assertEqual(second['asset_inspection']['asset_id'], first['asset_inspection']['asset_id'])
            self.assertEqual(second['edit']['parameters'], {'extent': {'before': 2.0, 'after': 3.0}})
            self.assertEqual(second['measurements']['bounds']['max'], [3.0, 1.0, 1.5])
            self.assertEqual(layout._parameters['extent']['value'], 2)
            self.assertEqual(first['asset_inspection']['parameters']['extent']['max'], 4)
            self.assertEqual(set(first['asset_inspection']['parts']), {'base', 'cap'})
            self.assertNotIn('parametric', first['asset_inspection'])
            self.assertNotIn('program', first['asset_inspection']['parts']['base'])
            self.assertEqual(len(first['asset_inspection']['parametric_sha256']), 64)
            for bounds in (
                    {'base': {'min': [0,0,0], 'max': [999,1,1]}, 'cap': {'min': [0,0,1], 'max': [2,1,1.5]}},
                    {'bsae': {'min': [0,0,0], 'max': [2,1,1]}, 'cap': {'min': [0,0,1], 'max': [2,1,1.5]}}):
                with self.assertRaises(ValueError):
                    revise_assembly(root / 'parts.mesh', {}, out=root / 'failed',
                                    export_checks={'bounds': bounds, 'tolerance': 1e-6}, **options)
                self.assertFalse((root / 'failed').exists())
                self.assertEqual(_hash(root / 'parts.mesh'), source_hash)
            for values in ({'extent': 5}, {'unknown': 2}):
                with self.assertRaises(Exception):
                    revise_assembly(root / 'parts.mesh', values, out=root / 'failed', **options)
                self.assertFalse((root / 'failed').exists())
            with self.assertRaises(FileExistsError):
                revise_assembly(root / 'parts.mesh', {}, out=root, native_name='another.mesh',
                                glb_name='another.glb', evidence_name='proof.json', **options)
            self.assertFalse((root / 'another.mesh').exists())
            self.assertFalse((root / 'another.glb').exists())
            self.assertEqual((root / 'notes.txt').read_text(), 'preserve')
            from mold._legacy.mesh_delivery import DeliveryError
            def changed_reexport(path):
                return '0' * 64 if Path(path).name == 'reopened.glb' else _hash(path)
            with patch('mold._legacy.mesh_delivery._hash', side_effect=changed_reexport):
                with self.assertRaisesRegex(DeliveryError, 'identical export bytes'):
                    revise_assembly(root / 'parts.mesh', {}, out=root / 'failed', **options)
            self.assertFalse((root / 'failed').exists())
            with patch('mold._legacy.mesh_assembly_author.deliver', side_effect=ValueError('comparison failed')):
                with self.assertRaisesRegex(ValueError, 'comparison failed'):
                    revise_assembly(root / 'parts.mesh', {}, out=root / 'failed', **options)
            self.assertFalse((root / 'failed').exists())


if __name__ == '__main__':
    unittest.main()
