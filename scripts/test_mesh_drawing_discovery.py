"""Public drawing discovery examples and fresh reference CLI deliveries."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mesh import compile_drawing, describe_drawing


class DrawingDiscoveryTests(unittest.TestCase):
    def cli(self, *args, ok=True):
        process = subprocess.run(
            [sys.executable, '-m', 'mesh', *map(str, args)], cwd=ROOT,
            env={**os.environ, 'PYTHONPATH': str(ROOT / 'sdk/python')},
            capture_output=True, text=True)
        self.assertEqual(process.returncode, 0 if ok else 1, process.stderr)
        return json.loads(process.stdout if ok else process.stderr)

    def test_discovery_and_public_examples(self):
        listing = describe_drawing()
        self.assertEqual(self.cli('describe-drawing'), listing)
        kinds = [item['kind'] for item in listing['kinds']]
        self.assertEqual(set(kinds), {'box_union', 'box_difference', 'rectangular_sections',
                                     'faceted_sections', 'rectangular_profile',
                                     'simple_prism', 'plane_capped_profile',
                                     'separable_height_grid', 'indexed_cage'})
        for kind in kinds:
            with self.subTest(kind=kind):
                description = describe_drawing(kind)
                self.assertEqual(self.cli('describe-drawing', kind), description)
                spec = description['example']
                compile_drawing(spec, parameter_bounds={}).program()
                self.assertTrue(set(spec) <= set(description['required_fields'] +
                                                description['optional_fields']))
                for field in set(description['required_fields']) - {'kind'}:
                    with self.assertRaises((ValueError, TypeError)):
                        compile_drawing({k: v for k, v in spec.items() if k != field},
                                        parameter_bounds={})
                with self.assertRaises(ValueError):
                    compile_drawing({**spec, 'unknown_field': 0}, parameter_bounds={})
        with self.assertRaises(ValueError):
            describe_drawing('unknown')
        self.assertIn('unknown drawing kind', self.cli('describe-drawing', 'unknown', ok=False)['error'])

    def test_cli_examples_deliver_every_drawing(self):
        binary = ROOT / 'target/release/mesh-cli'
        if not binary.is_file():
            self.skipTest('existing release CLI required')
        local = ROOT / 'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='drawing-discovery-', dir=local) as temporary:
            directory = Path(temporary)
            for item in describe_drawing()['kinds']:
                kind = item['kind']
                with self.subTest(kind=kind):
                    spec = self.cli('describe-drawing', kind)['example']
                    path = directory / f'{kind}.json'
                    path.write_text(json.dumps(spec))
                    delivery = self.cli('draw', '--spec', path, '--out', directory / kind,
                                        '--binary', binary, '--reference')
                    self.assertTrue(delivery['ok'])
                    self.assertEqual(delivery['verification']['dimension_target']['target'], spec)
                    self.assertTrue(Path(delivery['paths']['native']).is_file())
                    self.assertTrue(Path(delivery['paths']['obj']).is_file())


if __name__ == '__main__':
    unittest.main()
