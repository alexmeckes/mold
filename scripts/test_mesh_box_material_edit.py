"""Reject box drawing edits that move grid panels without changing material."""
from copy import deepcopy
from fractions import Fraction
import math
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
from mold._legacy.mesh_author import _surface_geometry, revise
from mold._legacy.mesh_box_check import _expected
from mold._legacy.mesh_box_material import (_boundary_signature, _represented_box_material,
                               _require_box_material_change)
from mold._legacy.mesh_dimension_edit import edit_dimension, edit_dimensions
from mold._legacy.mesh_drawing import build_drawing
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import ProgramDocument

BINARY = Path(os.environ.get('MESH_TEST_BINARY', ROOT/'target/release/mesh-cli')).resolve()


def box(lo, hi):
    return dict(min=lo, max=hi)


def spec(kind, *, boxes, cutters=None, dimensions=None):
    result = dict(kind=kind, boxes=boxes, dimensions=dimensions or {}, tolerance=1e-6,
                  volume_tolerance=1e-5, max_triangles=2048, grid_panels=True)
    if cutters is not None:
        result['cutters'] = cutters
    return result


def fixtures(kind, *, redundant):
    p = {'parameter': 'p', 'scale': -2, 'offset': 2}
    end = {'parameter': 'p', 'scale': -2, 'offset': 2.25}
    moving = box([p, 1, 1], [end, 2, 2])
    if kind == 'box_union':
        boxes = [box([0, 0, 0], [4, 4, 4]), moving] if redundant else [
            box([0, 0, 0], [4, 4, 1]), box([p, 1, 1], [end, 2, 2])]
        return spec(kind, boxes=boxes, dimensions={'p': .5})
    cutters = [box([.25, .25, .25], [3.75, 3.75, 4]), moving] if redundant else [
        box([p, 1, 1], [end, 2, 4])]
    return spec(kind, boxes=[box([0, 0, 0], [4, 4, 4])], cutters=cutters,
                dimensions={'p': .5})


def exact_material_volume(signature):
    # Divergence integral using only X-normal boundary rectangles. Integrating
    # their corner differences gives signed area as sum(weight * u * v).
    return sum(Fraction(plane)*Fraction(u)*Fraction(v)*weight
               for (axis, plane, u, v), weight in signature.items() if axis == 0)


def cross_cutter_fixture():
    drawing = fixtures('box_difference', redundant=False)
    drawing['dimensions']['q'] = .5
    drawing['cutters'][0]['min'][1] = {'parameter':'q', 'scale':2, 'offset':0}
    drawing['cutters'][0]['max'][1] = {'parameter':'q', 'scale':2, 'offset':1}
    # Both dimensions also bind a second cutter that stays inside the first.
    drawing['cutters'].append(box(
        [{'parameter':'p', 'scale':-2, 'offset':2.0625},
         {'parameter':'q', 'scale':2, 'offset':.25}, 2],
        [{'parameter':'p', 'scale':-2, 'offset':2.1875},
         {'parameter':'q', 'scale':2, 'offset':.75}, 3]))
    return drawing


class BoxMaterialSignatureTests(unittest.TestCase):
    def test_signed_corner_events_cancel_subdivisions_exactly(self):
        outer = [box([0, 0, 0], [4, 4, 4])]
        whole, _ = _expected(outer)
        subdivided, _ = _expected(outer + [box([.5, 1, 1], [1.25, 2, 2])])
        self.assertNotEqual(len(whole), len(subdivided))
        self.assertEqual(_boundary_signature(whole), _boundary_signature(subdivided))
        self.assertEqual(len(_boundary_signature(whole)), 24)
        # Orientation and exact plane positions remain part of the boundary.
        flipped = [(a, -s, p, t, b) for a, s, p, t, b in whole]
        self.assertNotEqual(_boundary_signature(whole), _boundary_signature(flipped))

    def test_union_and_difference_material_ignore_redundant_affine_motion(self):
        for kind in ('box_union', 'box_difference'):
            drawing = fixtures(kind, redundant=True)
            frozen = deepcopy(drawing)
            with self.subTest(kind=kind), self.assertRaisesRegex(ValueError, 'box material unchanged'):
                _require_box_material_change(drawing, {'p': .625})
            self.assertEqual(drawing, frozen)
            _require_box_material_change(fixtures(kind, redundant=False), {'p': .625})

    def test_native_f64_affine_then_f32_and_signed_zero(self):
        # Two f64 dimensions give one represented boundary. No tolerance is used.
        drawing = spec('box_union', boxes=[box([0, 0, 0], [{'parameter': 'p'}, 1, 1])],
                       dimensions={'p': 2.0})
        with self.assertRaisesRegex(ValueError, 'box material unchanged'):
            _require_box_material_change(drawing, {'p': math.nextafter(2.0, math.inf)})
        affine = deepcopy(drawing)
        affine['boxes'][0]['max'][0] = {'parameter': 'p', 'scale': .1, 'offset': .3}
        literal = spec('box_union', boxes=[box([0, 0, 0], [(2.0*.1)+.3, 1, 1])])
        self.assertEqual(_represented_box_material(affine), _represented_box_material(literal))
        zero = spec('box_union', boxes=[box([{'parameter':'z'}, 0, 0], [1, 1, 1])],
                    dimensions={'z': -0.0})
        with self.assertRaisesRegex(ValueError, 'box material unchanged'):
            _require_box_material_change(zero, {'z': 0.0})

    def test_cross_cutter_dimensions_resolve_in_each_state(self):
        drawing = cross_cutter_fixture()
        _require_box_material_change(drawing, {'p': .625, 'q': .625})
        with self.assertRaises(ValueError):
            _represented_box_material(drawing, target_values={'missing': 1})
        with self.assertRaises(ValueError):
            _represented_box_material(drawing, target_values={'p': 4})


class BoxMaterialEditTests(unittest.TestCase):
    def setUp(self):
        if not BINARY.is_file():
            self.skipTest('existing release CLI required')
        local = ROOT/'artifacts/local'
        local.mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(dir=local, prefix='box-material-edit-')
        self.addCleanup(self.temp.cleanup)
        self.path = Path(self.temp.name)
        self.options = dict(binary=BINARY, reference=True)

    def build(self, drawing, folder='original'):
        bounds = {name:dict(min=.375, max=.625) for name in drawing['dimensions']}
        return build_drawing(drawing, parameter_bounds=bounds, out=self.path/folder, **self.options)

    def test_grid_only_motion_rejects_both_kinds_before_publication(self):
        for kind in ('box_union', 'box_difference'):
            with self.subTest(kind=kind):
                built = self.build(fixtures(kind, redundant=True), kind+'-original')
                source = Path(built['paths']['native'])
                before = source.read_bytes()
                # Demonstrate the original triangle comparison sees motion.
                raw = revise(source, {'p':.625}, out=self.path/(kind+'-raw'), **self.options)
                self.assertNotEqual(_surface_geometry(built['paths']['obj']),
                                    _surface_geometry(raw['paths']['obj']))
                for batch in (False, True):
                    out = self.path/(kind+'-rejected-'+str(batch))
                    with self.assertRaisesRegex(ValueError, 'box material unchanged'):
                        if batch:
                            edit_dimensions(source, changes=[('p', .5, .625)], out=out, **self.options)
                        else:
                            edit_dimension(source, name='p', expected=.5, value=.625, out=out, **self.options)
                    self.assertFalse(out.exists())
                    self.assertEqual(source.read_bytes(), before)

    def test_changed_material_passes_with_same_bounds_and_volume(self):
        for kind in ('box_union', 'box_difference'):
            with self.subTest(kind=kind):
                drawing = fixtures(kind, redundant=False)
                built = self.build(drawing, kind+'-original')
                source = Path(built['paths']['native'])
                before = source.read_bytes()
                revised = edit_dimension(source, name='p', expected=.5, value=.625,
                                         out=self.path/(kind+'-revised'), **self.options)
                self.assertEqual(built['mesh']['bounds'], revised['mesh']['bounds'])
                original_volume = exact_material_volume(_represented_box_material(drawing))
                self.assertEqual(original_volume, Fraction(65, 4) if kind == 'box_union' else Fraction(253, 4))
                self.assertEqual(original_volume, exact_material_volume(
                    _represented_box_material(drawing, target_values={'p':.625})))
                self.assertEqual(source.read_bytes(), before)
                self.assertTrue(revised['verification']['submitted_export_from_second_fresh_process'])
                self.assertTrue(revised['export_checks'][kind]['ok'])
                self.assertTrue(revised['edit_receipt']['unchanged_retained_program_fields'])

    def test_original_audit_and_all_native_parameter_guards_remain(self):
        drawing = fixtures('box_union', redundant=True)
        drawing['dimensions']['q'] = .5
        drawing['boxes'][1]['min'][1] = {'parameter':'q'}
        built = self.build(drawing)
        source = Path(built['paths']['native'])
        before = source.read_bytes()
        with patch('mold._legacy.mesh_dimension_edit.check_export', side_effect=ValueError('original surface audit')), \
                patch('mold._legacy.mesh_dimension_edit._require_box_material_change') as material:
            with self.assertRaisesRegex(ValueError, 'original surface audit'):
                edit_dimension(source, name='p', expected=.5, value=.625,
                               out=self.path/'rejected', **self.options)
            material.assert_not_called()
        forged = deepcopy(drawing)
        forged['dimensions']['q'] = .55
        other = self.path/'forged.json'
        with Client(BINARY, reference=True) as client:
            snapshot = ProgramDocument(client).load(source)
            client.call(dict(command='save_with_dimension_target', path=str(other),
                             expected_revision=snapshot['revision'], target=forged))
        with self.assertRaisesRegex(ValueError, 'Retained parameter expectation failed: q'):
            edit_dimension(other, name='p', expected=.5, value=.625,
                           out=self.path/'rejected', **self.options)
        self.assertFalse((self.path/'rejected').exists())
        self.assertEqual(source.read_bytes(), before)

    def test_cross_cutter_affine_batch_and_out_of_bounds_are_atomic(self):
        drawing = cross_cutter_fixture()
        built = self.build(drawing)
        source = Path(built['paths']['native'])
        before = source.read_bytes()
        with self.assertRaises((RuntimeError, ValueError)):
            edit_dimensions(source, changes=[('p', .5, .625), ('q', .5, .75)],
                            out=self.path/'rejected', **self.options)
        self.assertFalse((self.path/'rejected').exists())
        revised = edit_dimensions(source, changes=[('p', .5, .625), ('q', .5, .625)],
                                  out=self.path/'revised', **self.options)
        self.assertEqual(source.read_bytes(), before)
        self.assertEqual(revised['verification']['dimension_target']['target']['dimensions'],
                         dict(p=.625, q=.625))


if __name__ == '__main__':
    unittest.main()
