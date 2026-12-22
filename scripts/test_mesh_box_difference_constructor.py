"""Box subtraction authoring and optional ordinary reference replay checks."""
import math
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mold._legacy.mesh_boxes import box_difference
from mold._legacy.mesh_program import Parameter, Program, ProgramDocument
from mold._legacy.mesh_author import build, revise
from mold._legacy.mesh_kernel import Client, KernelError


def box(lo, hi):
    return {'min': lo, 'max': hi}


def volume(action):
    """Independent signed tetrahedral sum of the authored literal boundary."""
    points = action['params']['positions']
    terms = []
    for face in action['params']['faces']:
        a = points[face[0]]
        for i in range(1, len(face) - 1):
            b, c = points[face[i]], points[face[i+1]]
            terms.append((a[0]*(b[1]*c[2]-b[2]*c[1])
                          + a[1]*(b[2]*c[0]-b[0]*c[2])
                          + a[2]*(b[0]*c[1]-b[1]*c[0])) / 6)
    return math.fsum(terms)


class BoxDifferenceTests(unittest.TestCase):
    def test_through_pocket_and_enclosed_cavity(self):
        stock = [box([0,0,0], [4,4,4])]
        for lo, hi, expected in (([1,1,-1], [3,3,5], 48),
                                 ([1,1,2], [3,3,5], 56),
                                 ([1,1,1], [3,3,3], 56)):
            with self.subTest(lo=lo, hi=hi):
                action = box_difference(stock, [box(lo, hi)], material=7,
                                        coordinate_bound=10, max_rounding_error=0)
                self.assertEqual(action['kind'], 'indexed_surface')
                self.assertAlmostEqual(volume(action), expected)
                params = action['params']
                self.assertEqual((params['material'], params['coordinate_bound'],
                                  params['max_rounding_error']), (7,10,0))
                self.assertEqual(set(params['face_groups']),
                                 {'x_min','x_max','y_min','y_max','z_min','z_max'})
                edges = {}
                for face in params['faces']:
                    for a,b in zip(face, face[1:] + face[:1]):
                        edges[a,b] = edges.get((a,b), 0) + 1
                self.assertTrue(all(n == 1 and edges.get((b,a)) == 1
                                    for (a,b),n in edges.items()))

    def test_unions_are_deterministic_and_cut_once(self):
        stock = [box([0,0,0], [3,4,4]), box([1,0,0], [4,4,4])]
        cuts = [box([1,1,-1], [3,3,3]), box([1,1,1], [3,3,5])]
        action = box_difference(stock, cuts)
        self.assertAlmostEqual(volume(action), 48)
        self.assertEqual(action, box_difference(stock[::-1], cuts[::-1]))
        self.assertEqual(action, box_difference(stock + stock, cuts + cuts))
        # Outside and redundant cutters are allowed within an effective batch.
        outside = box([8,1,1], [9,3,3])
        self.assertAlmostEqual(volume(box_difference(stock, cuts + [outside])), 48)

    def test_empty_ineffective_and_invalid_inputs(self):
        stock = [box([0,0,0], [4,4,4])]
        cut = [box([1,1,1], [3,3,5])]
        invalid = (([], cut), (stock, []), ({}, cut), (stock, {}),
                   (stock, stock),
                   (stock, [box([-1,-1,-1], [5,5,5])]),
                   (stock, [box([5,1,1], [6,2,2])]),
                   (stock, [box([4,1,1], [5,2,2])]),
                   (stock, [box([1,1,1], [1,2,2])]),
                   (stock, [box([3,1,1], [1,2,2])]),
                   (stock, [box([1,1], [2,2,2])]),
                   (stock, [box([True,1,1], [2,2,2])]),
                   (stock, [box([1,1,1], [float('inf'),2,2])]),
                   (stock, [box([{'parameter':'p'},1,1], [2,2,2])]))
        for boxes, cutters in invalid:
            with self.subTest(boxes=boxes, cutters=cutters), self.assertRaises(ValueError):
                box_difference(boxes, cutters)

    def test_symbolic_planes_and_guard_values_retained(self):
        p = Parameter('bottom', .6, .2, 1.4)
        lower, upper = p.ref(scale=-2, offset=.1), p.ref(scale=-2, offset=4.1)
        floor, beyond = p.ref(scale=-2, offset=2.1), p.ref(scale=-2, offset=5.1)
        bound = Parameter('bound', 10, 8, 12)
        action = box_difference([box([0,0,lower], [4,4,upper])],
                                [box([1,1,floor], [3,3,beyond])],
                                coordinate_bound=bound)
        encoded = Program().add('body', action).program()
        self.assertEqual(encoded['parameters']['bottom'], {'value':.6, 'min':.2, 'max':1.4})
        params = encoded['steps'][0]['action']['params']
        self.assertEqual(params['coordinate_bound'], {'parameter':'bound'})
        values = [point[2] for point in params['positions']]
        self.assertEqual({value['offset'] for value in values}, {.1,2.1,4.1})
        self.assertTrue(all(value['scale'] == -2 for value in values))

    def test_signed_zeros_declarations_and_full_domain_order(self):
        stock = [box([0,0,0], [4,4,4])]
        p = Parameter('p', 1.5, 1, 2)
        q = Parameter('q', 2, 1.5, 2.5)
        huge = Parameter('huge', 2**53, 2**53, 2**53+4)
        bad_cuts = ([box([-0.0,1,1], [2,3,5])],
                    [box([p,1,1], [q,3,5])],
                    [box([p,1,1], [p.ref(scale=1.01,offset=.5),3,5])],
                    [box([huge.ref(offset=1),1,1], [huge.ref(offset=2),3,5])])
        for cutters in bad_cuts:
            with self.subTest(cutters=cutters), self.assertRaises(ValueError):
                box_difference(stock, cutters)
        # Even an outside cutter is fully validated, including declarations.
        for conflicting in (Parameter('p', 1.6, 1, 2), Parameter('p', 1.5, .5, 2)):
            with self.assertRaisesRegex(ValueError, 'Conflicting declarations'):
                box_difference([box([p,0,0], [4,4,4])],
                               [box([conflicting,8,8], [3,9,9])])
        for duplicate in (Parameter('p', 1.5, 1, 2), p.ref(), p.ref(offset=-0.0)):
            with self.assertRaises(ValueError):
                box_difference([box([p,0,0], [4,4,4])],
                               [box([duplicate,1,1], [3,3,5])])

    def test_combined_resource_limits_before_boundary_emission(self):
        unit = box([0,0,0], [1,1,1])
        cases = (([unit]*256, [unit]),
                 ([unit], [unit]*256),
                 ([box([0,0,0], [1,1,1])],
                  [box([2*i]*3, [2*i+1]*3) for i in range(1,14)]),
                 ([box([0]*3, [20]*3)]*100,
                  [box([2*i+1]*3, [2*i+2]*3) for i in range(6)]),
                 # Neither category alone exceeds the visit limit.
                 ([box([0]*3, [20]*3)]*15,
                  [box([0]*3, [20]*3)]*15 +
                  [box([2*i+1]*3, [2*i+2]*3) for i in range(6)]))
        for stock, cuts in cases:
            with self.subTest(stock=len(stock), cuts=len(cuts)), patch('mold._legacy.mesh_boxes.cell_solid') as emit:
                with self.assertRaises(ValueError):
                    box_difference(stock, cuts)
                emit.assert_not_called()

    @unittest.skipUnless(os.environ.get('MESH_TEST_BINARY'), 'Set MESH_TEST_BINARY for native tests')
    def test_native_shapes_and_reopened_shared_parameter_revision(self):
        options = dict(binary=Path(os.environ['MESH_TEST_BINARY']).resolve(),
                       reference=True, verify=True)
        local = ROOT / 'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='box-difference-', dir=local) as directory:
            root = Path(directory)
            for name, lo, hi, expected, components in (
                    ('through', [1,1,-1], [3,3,5], 48, 1),
                    ('pocket', [1,1,2], [3,3,5], 56, 1),
                    ('cavity', [1,1,1], [3,3,3], 56, 2)):
                program = Program().add('body', box_difference(
                    [box([0,0,0], [4,4,4])], [box(lo, hi)]))
                report = build(program, out=root/name,
                               checks={'components':components, 'boundary_loop_count':0,
                                       'volume':{'outward':True}}, **options)
                self.assertAlmostEqual(report['mesh']['signed_volume'], expected)
                self.assertTrue(report['verification']['reproducible_export_bytes'])
            height = Parameter('height', 4, 3, 5)
            program = Program().add('body', box_difference(
                [box([0,0,0], [4,4,height])],
                [box([1,1,2], [3,3,height])]))
            first = build(program, out=root/'shared', **options)
            source = Path(first['paths']['native'])
            frozen = source.read_bytes()
            edited = revise(source, {'height':5}, expected_parameters={'height':4},
                            out=root/'edited', **options)
            self.assertAlmostEqual(first['mesh']['signed_volume'], 56)
            self.assertAlmostEqual(edited['mesh']['signed_volume'], 68)
            self.assertEqual(edited['mesh']['bounds']['max'], [4.,4.,5.])
            self.assertTrue(edited['verification']['reproducible_export_bytes'])
            self.assertEqual(source.read_bytes(), frozen)

    @unittest.skipUnless(os.environ.get('MESH_TEST_BINARY'), 'Set MESH_TEST_BINARY for native tests')
    def test_native_nonmanifold_and_precision_rejections_are_atomic(self):
        pinched = box_difference([box([0,0,0], [2,2,1])],
                                 [box([0,1,0], [1,2,1]), box([1,0,0], [2,1,1])])
        high = Parameter('high', 10000, 9999, 10001)
        thin = box_difference([box([0,0,high], [4,4,high.ref(offset=.0001)])],
                              [box([1,1,high], [3,3,high.ref(offset=.0001)])])
        with Client(Path(os.environ['MESH_TEST_BINARY']).resolve(), reference=True) as client:
            document = ProgramDocument(client)
            before = document.inspect()
            for action in (pinched, thin):
                with self.subTest(action=action), self.assertRaises(KernelError):
                    document.build(Program().add('body', action))
                after = document.inspect()
                self.assertEqual(after['revision'], before['revision'])
                self.assertEqual(after['mesh'], before['mesh'])


if __name__ == '__main__':
    unittest.main()
