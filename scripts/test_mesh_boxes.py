"""Generic box-union authoring and explicit-reference native roundtrip checks."""
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mold._legacy.mesh_boxes import box_solid
from mold._legacy.mesh_program import Parameter, Program
from mold._legacy.mesh_author import build, revise


def box(lo, hi):
    return {'min': lo, 'max': hi}


class BoxesTests(unittest.TestCase):
    def test_joined_and_overlapping_boxes(self):
        joined = [box([0,0,0], [1,1,1]), box([1,0,0], [2,1,1])]
        action = box_solid(joined)
        self.assertEqual(action, box_solid(joined[::-1]))
        self.assertEqual((len(action['params']['positions']), len(action['params']['faces'])), (12,10))
        overlap = [box([0,0,0], [2,1,1]), box([1,0,0], [3,1,1])]
        fused = box_solid(overlap)
        self.assertEqual(fused, box_solid(overlap[::-1]))
        self.assertEqual(fused, box_solid(overlap + overlap))
        self.assertEqual(len(fused['params']['faces']),14)
        self.assertEqual(set(fused['params']['face_groups']),
                         {'x_min','x_max','y_min','y_max','z_min','z_max'})
        edges = {}
        for face in fused['params']['faces']:
            for a,b in zip(face, face[1:]+face[:1]):
                edges[a,b] = edges.get((a,b),0)+1
        self.assertTrue(all(n == 1 and edges.get((b,a)) == 1 for (a,b),n in edges.items()))

    def test_declared_affine_fixed_thickness(self):
        p = Parameter('position', .6, .2, 1.4)
        lower = p.ref(scale=-2, offset=.1)
        upper = p.ref(scale=-2, offset=.16)
        action = box_solid([box([0,0,lower],[1,1,upper]),
                            box([1,0,lower],[2,1,upper])])
        encoded = Program().add('body', action).program()
        values = [point[2] for point in encoded['steps'][0]['action']['params']['positions']]
        self.assertEqual({v['offset'] for v in values}, {.1,.16})
        self.assertTrue(all(v['scale'] == -2 for v in values))
        self.assertEqual(encoded['parameters']['position'], {'value':.6,'min':.2,'max':1.4})

    def test_invalid_and_crossing_planes(self):
        p = Parameter('p', 1, .5, 2)
        q = Parameter('q', 1.1, .6, 2.1)
        invalid = ([], {}, [box([0,0],[1,1,1])],
                   [box([0,0,0],[0,1,1])], [box([1,0,0],[0,1,1])],
                   [box([0,0,0],[True,1,1])], [box([0,0,0],[float('inf'),1,1])],
                   [box([0,0,0],[{'parameter':'p'},1,1])],
                   [box([p,0,0],[q,1,1])],
                   [box([p,0,0],[p.ref(scale=1.01,offset=.06),1,1])],
                   [box([0,0,0],[p,1,1]), box([1,0,0],[3,1,1])])
        for boxes in invalid:
            with self.subTest(boxes=boxes), self.assertRaises(ValueError):
                box_solid(boxes)

    def test_no_symbolic_or_signed_zero_coalescing(self):
        p = Parameter('p', .6, .2, 1.4)
        same = Parameter('p', .6, .2, 1.4)
        for other in (same, p.ref(), p.ref(scale=1,offset=-0.0)):
            with self.subTest(other=other), self.assertRaises(ValueError):
                box_solid([box([0,0,0],[p,1,1]), box([0,0,0],[other,1,1])])
        with self.assertRaises(ValueError):
            box_solid([box([0,0,0],[1,1,1]), box([-0.0,0,0],[1,1,1])])
        # Even declarations on an ultimately interior plane must be checked.
        for conflicting in (Parameter('p', .7, .2,1.4), Parameter('p', .6,-0.0,1.4)):
            with self.assertRaises(ValueError):
                box_solid([box([0,0,0],[3,3,3]), box([p,0,0],[2,1,1]),
                           box([conflicting,0,0],[2,1,1])])
        positive = Parameter('zero_bound', .1, 0.0, 1)
        negative = Parameter('zero_bound', .1, -0.0, 1)
        with self.assertRaises(ValueError):
            box_solid([box([0,0,0],[positive,1,1]),
                       box([0,0,0],[negative,1,1])])
        huge = Parameter('huge',2**53,2**53,2**53+4)
        with self.assertRaises(ValueError):
            box_solid([box([huge.ref(offset=1),0,0],[huge.ref(offset=2),1,1])])

    def test_bounds_before_cell_expansion(self):
        unit = box([0,0,0],[1,1,1])
        cases = ([unit]*257,
                 [box([2*i]*3,[2*i+1]*3) for i in range(14)],
                 [box([0]*3,[20]*3)]*100 +
                 [box([2*i+1]*3,[2*i+2]*3) for i in range(6)])
        for boxes in cases:
            with self.subTest(count=len(boxes)), patch('mold._legacy.mesh_boxes.cell_solid') as emit:
                with self.assertRaises(ValueError):
                    box_solid(boxes)
                emit.assert_not_called()

    @unittest.skipUnless(os.environ.get('MESH_TEST_BINARY'), 'Set MESH_TEST_BINARY for native tests')
    def test_native_overlap_and_fresh_parameter_revision(self):
        h = Parameter('height',1,.5,2)
        program = Program().add('body',box_solid([
            box([0,0,0],[2,1,h]), box([1,0,0],[3,1,h])]))
        options = dict(binary=Path(os.environ['MESH_TEST_BINARY']).resolve(),
                       reference=True,verify=True,
                       checks={'components':1,'boundary_loop_count':0,'volume':{'outward':True}})
        local = ROOT/'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='boxes-test-',dir=local) as directory:
            first = build(program,out=Path(directory)/'first',**options)
            source = Path(first['paths']['native'])
            frozen = source.read_bytes()
            edited = revise(source,{'height':1.5},expected_parameters={'height':1},
                            out=Path(directory)/'edited',**options)
            self.assertAlmostEqual(first['mesh']['signed_volume'],3)
            self.assertAlmostEqual(edited['mesh']['signed_volume'],4.5)
            self.assertEqual(edited['mesh']['bounds']['max'],[3.0,1.0,1.5])
            self.assertTrue(edited['verification']['reproducible_export_bytes'])
            self.assertEqual(source.read_bytes(),frozen)
            bottom = Parameter('plate_bottom',.6,.2,1.4)
            plate = Program().add('plate',box_solid([
                box([0,0,bottom],[1,2,bottom.ref(offset=.06)])]))
            first_plate = build(plate,out=Path(directory)/'plate',**options)
            moved = revise(first_plate['paths']['native'],{'plate_bottom':1.2},
                           out=Path(directory)/'moved',**options)
            self.assertAlmostEqual(moved['mesh']['signed_volume'],.12,places=6)
            self.assertAlmostEqual(moved['mesh']['bounds']['min'][2],1.2,places=6)
            self.assertAlmostEqual(moved['mesh']['bounds']['max'][2],1.26,places=6)


if __name__ == '__main__':
    unittest.main()
