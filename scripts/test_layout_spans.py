"""Physical spacing survives a native assembly parameter edit and reopen."""
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
from mesh import Layout, build_assembly, revise_assembly
from mold._legacy.mesh_delivery import _hash
from mold._legacy.mesh_kernel import KernelError


class SpanTests(unittest.TestCase):
    def test_invalid_span(self):
        layout = Layout()
        for args in [(0, 1, 0, 0, 0), (0, 1, 2, 1, 0), (0, 1, 1, 0, -.5),
                     (0, 1, True, 0, 0), (0, 2**54+1, 2, 0, 0)]:
            a, b, count, gap, margin = args
            with self.assertRaises(ValueError):
                layout.split_span(a, b, count, gap=gap, margin=margin)
        other = Layout().parameter("w", 1, min=0, max=2)
        with self.assertRaises(ValueError):
            layout.split_span(0, other, 1)


    def test_literal_spacing_preserves_legacy_expression_budget(self):
        layout = Layout()
        extent = layout.parameter('length', 4, min=2, max=7)
        lo, hi, count, gap, margin = -extent/2, extent/2, 3, .125, .25
        left, right = layout._expr(lo) + margin, layout._expr(hi) - margin
        width = (right - left - (count - 1) * gap) / count
        legacy = []
        for i in range(count):
            start = left if i == 0 else left + i * (width + gap)
            end = right if i == count - 1 else start + width
            legacy.append((start, end))
        actual = layout.split_span(lo, hi, count, gap=gap, margin=margin)
        for expected_pair, actual_pair in zip(legacy, actual):
            for expected, result in zip(expected_pair, actual_pair):
                self.assertEqual((result._tree, result._nodes, result._depth, result._value),
                                 (expected._tree, expected._nodes, expected._depth, expected._value))

    def test_spacing_expression_ranges(self):
        layout = Layout()
        safe = layout.parameter('safe', .2, min=0, max=1)
        crosses = layout.parameter('crosses', .2, min=-1, max=1)
        denominator = layout.parameter('denominator', 1, min=-1, max=2)
        for field in ('gap', 'margin'):
            for expression in (crosses, safe - .1, .1 / denominator,
                               Layout().parameter('foreign', .2, min=0, max=1)):
                with self.subTest(field=field, expression=expression), self.assertRaises(ValueError):
                    layout.split_span(0, 4, 2, **{field: expression})
        # A zero lower bound and arithmetic retain useful nonnegative controls.
        self.assertEqual(len(layout.split_span(0, 4, 2, gap=safe * .5, margin=safe / 2)), 2)
        # Deliberately conservative: reference correlation is not a proof system.
        with self.assertRaises(ValueError):
            layout.split_span(0, 4, 2, gap=safe - safe)
        huge = layout.parameter('huge', 1, min=0, max=1e308)
        with self.assertRaises(ValueError):
            layout.split_span(0, 4, 2, gap=huge * 2)

    def test_edit_recomputes_bounds(self):
        layout = Layout()
        width = layout.parameter("length", 4, min=2, max=7)
        spacing = layout.parameter('spacing', .125, min=0, max=2)
        reveal = layout.parameter('reveal', .5, min=0, max=1)
        for i, (a, b) in enumerate(layout.split_span(-width/2, width/2, 3, gap=spacing, margin=reveal / 2)):
            layout.box(f"rail_{i}", lo=(a, 0, 0), hi=(b, 1, 1))
        with tempfile.TemporaryDirectory(dir=ROOT/'artifacts/local') as d:
            opts = dict(binary=ROOT/'target/release/mesh-cli', reference=True)
            first = build_assembly(layout, out=Path(d)/'initial', translation_tolerance=1e-6, **opts)
            source_hash = _hash(first['paths']['native'])
            edited = revise_assembly(first['paths']['native'], {'length': 6, 'spacing': .25, 'reveal': .8},
                                     out=Path(d)/'edits', **opts)
            self.assertEqual(_hash(first['paths']['native']), source_hash)
            for values in ({'spacing': -.1}, {'reveal': -.1}, {'length': 2, 'spacing': 2}):
                with self.subTest(values=values), self.assertRaises(KernelError):
                    revise_assembly(first['paths']['native'], values, out=Path(d)/'failed', **opts)
                self.assertFalse((Path(d)/'failed').exists())
            for report, extent, gap, margin in ((first, 4, .125, .25), (edited, 6, .25, .4)):
                self.assertEqual(report['asset_inspection']['parameters']['spacing']['min'], 0)
                self.assertEqual(report['asset_inspection']['parameters']['spacing']['value'], gap)
                pieces = sorted(report['measurements']['instances'], key=lambda p: p['name'])
                w = (extent - 2*margin - 2*gap)/3
                for i, piece in enumerate(pieces):
                    left = -extent/2 + margin + i*(w+gap)
                    self.assertAlmostEqual(piece['bounds']['min'][0], left, places=6)
                    self.assertAlmostEqual(piece['bounds']['max'][0], left+w, places=6)


if __name__ == '__main__':
    unittest.main()
