"""Cell boundary authoring and optional native reference roundtrip."""
import os
from pathlib import Path
import sys
import tempfile
import unittest
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mold._legacy.mesh_cells import cell_solid
from mold._legacy.mesh_program import Parameter, Program
from mold._legacy.mesh_author import build, revise
from mold._legacy.mesh_kernel import KernelError


class CellsTests(unittest.TestCase):
    def test_shared_boundary_deterministic_winding(self):
        cells = [(0,0,0), (1,0,0)]
        action = cell_solid([0,1,2], [0,1], [0,1], cells)
        self.assertEqual(action, cell_solid([0,1,2], [0,1], [0,1], cells[::-1]))
        self.assertEqual(action, cell_solid([0,1,2], [0,1], [0,1], set(cells)))
        self.assertEqual(action, cell_solid([0,1,2], [0,1], [0,1], frozenset(cells)))
        p = action['params']
        self.assertEqual((len(p['positions']), len(p['faces'])), (12,10))
        edges = {}
        for face in p['faces']:
            for a,b in zip(face, face[1:]+face[:1]):
                edges[a,b] = edges.get((a,b),0)+1
        self.assertTrue(all(n == 1 and edges.get((b,a)) == 1 for (a,b),n in edges.items()))
        self.assertEqual(set(p['face_groups']), {'x_min','x_max','y_min','y_max','z_min','z_max'})

    def test_scalars_and_ordering(self):
        h = Parameter('height',1,.5,2)
        action = cell_solid([0,1], [0,1], [0,h.ref(scale=1.25,offset=.125)], [(0,0,0)])
        encoded = Program().add('body',action).program()
        self.assertIn({'parameter':'height','scale':1.25,'offset':.125},
                      [p[2] for p in encoded['steps'][0]['action']['params']['positions']])
        for planes in ([1,0], [0,0], [0,Parameter('bad',1,-1,2)], [0, float('nan')]):
            with self.assertRaises(ValueError):
                cell_solid(planes,[0,1],[0,1],[(0,0,0)])

    def test_correlated_fixed_thickness_planes(self):
        position = Parameter('plate_bottom', .6, .2, 1.4)
        for lower, upper in ((position, position.ref(offset=.06)),
                             (position.ref(scale=-2,offset=.1), position.ref(scale=-2,offset=.16)),
                             (position.ref(scale=.5,offset=-.03), position.ref(scale=.5,offset=.03))):
            action = cell_solid([0,1], [0,1], [lower,upper], [(0,0,0)])
            program = Program().add('body',action).program()
            self.assertEqual(program['parameters']['plate_bottom'], {'value':.6,'min':.2,'max':1.4})
            coords = [point[2] for point in program['steps'][0]['action']['params']['positions']]
            self.assertTrue(all(isinstance(value,dict) and value['parameter']=='plate_bottom' for value in coords))
            self.assertEqual({value.get('offset',0) for value in coords},
                             {getattr(lower,'offset',0), getattr(upper,'offset',0)})

    def test_correlated_proof_rejects_owners_scales_and_zero_gap(self):
        p = Parameter('moving', .6, .2, 1.4)
        same_definition = Parameter('moving', .6, .2, 1.4)
        other_definition = Parameter('moving', .7, .2, 1.4)
        other_name = Parameter('other', .6, .2, 1.4)
        for planes in ([p,p.ref(offset=-.06)], [p,p.ref(offset=-0.0)],
                       [p,p.ref(scale=1.01,offset=.06)],
                       [p,same_definition.ref(offset=.06)],
                       [p,other_definition.ref(offset=.06)],
                       [p,other_name.ref(offset=.06)],
                       [p.ref(scale=-0.0,offset=-0.0),p.ref(scale=0.0,offset=0.0)]):
            with self.subTest(planes=planes), self.assertRaises(ValueError):
                cell_solid([0,1],[0,1],planes,[(0,0,0)])
        # Independent interval separation still works across different owners.
        action = cell_solid([p,Parameter('far',3,2,4)],[0,1],[0,1],[(0,0,0)])
        self.assertEqual(len(action['params']['faces']),6)

    def test_correlated_rounding_collapse_rejects(self):
        huge = Parameter('huge', 2**53, 2**53, 2**53+4)
        # At the declared lower bound, adding .06 rounds back to the same f64.
        self.assertEqual(float(huge.min)+.06,float(huge.min))
        with self.assertRaises(ValueError):
            cell_solid([huge,huge.ref(offset=.06)],[0,1],[0,1],[(0,0,0)])
        # Endpoints alone can be ordered while an interior binary64 value collapses.
        self.assertLess(float(huge.min)+1,float(huge.min)+2)
        self.assertLess(float(huge.max)+1,float(huge.max)+2)
        self.assertEqual(float(huge.min+2)+1,float(huge.min+2)+2)
        with self.assertRaises(ValueError):
            cell_solid([huge.ref(offset=1),huge.ref(offset=2)],[0,1],[0,1],[(0,0,0)])

    @unittest.skipUnless(os.environ.get('MESH_TEST_BINARY'), 'Set MESH_TEST_BINARY for native tests')
    def test_native_moving_plate_after_fresh_reopen(self):
        from mold._legacy.mesh_kernel import Client
        from mold._legacy.mesh_program import ProgramDocument
        position = Parameter('plate_bottom', .6, .2, 1.4)
        program = Program().add('plate',cell_solid([0,1],[0,2],
                                  [position,position.ref(offset=.06)],[(0,0,0)]))
        options = dict(binary=Path(os.environ['MESH_TEST_BINARY']).resolve(), reference=True,
                       verify=True, checks={'components':1,'boundary_loop_count':0,
                                            'volume':{'min':.119999,'max':.120001}})
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            first = build(program,out=root/'first',**options)
            source = Path(first['paths']['native'])
            frozen = source.read_bytes()
            # Independent fresh load confirms the stored source kept both expressions.
            with Client(options['binary'],reference=True) as client:
                original = ProgramDocument(client).load(source)
                retained = original['program']
                points = retained['steps'][0]['action']['params']['positions']
                self.assertEqual({point[2].get('offset',0) for point in points},{0,.06})
            edited = revise(source,{'plate_bottom':1.2},expected_parameters={'plate_bottom':.6},
                            out=root/'edited',**options)
            self.assertAlmostEqual(edited['mesh']['bounds']['min'][2],1.2,places=6)
            self.assertAlmostEqual(edited['mesh']['bounds']['max'][2],1.26,places=6)
            self.assertTrue(edited['verification']['reproducible_export_bytes'])
            self.assertEqual(source.read_bytes(),frozen)
            # A successful f64 order proof does not bypass native f32 precision.
            high = Parameter('high', 10000, 9999, 10001)
            too_thin = Program().add('thin',cell_solid([0,1],[0,1],
                                      [high,high.ref(offset=.0001)],[(0,0,0)]))
            with self.assertRaises(KernelError):
                build(too_thin,out=root/'precision-rejected',**options)
            self.assertFalse((root/'precision-rejected').exists())

    def test_sparse_invalid_and_limits(self):
        for cells in ([], [(0,0,0)]*2, [(True,0,0)], [(1,0,0)], [(-1,0,0)], [(0,0)]):
            with self.assertRaises(ValueError):
                cell_solid([0,1],[0,1],[0,1],cells)
        with self.assertRaises(ValueError):
            cell_solid(list(range(6001)), [0,1], [0,1], [(i,0,0) for i in range(0,6000,2)])
        # No artificial connectedness rule; pinch vertices remain shared too.
        for second, count in (((2,0,0),16), ((1,1,1),15), ((1,1,0),14)):
            p = cell_solid([0,1,2,3],[0,1,2],[0,1,2],[(0,0,0),second])['params']
            self.assertEqual(len(p['positions']),count)

    @unittest.skipUnless(os.environ.get('MESH_TEST_BINARY'), 'Set MESH_TEST_BINARY for native tests')
    def test_native_revise_reopen_gates(self):
        h = Parameter('height',1,.5,2)
        program = Program().add('body',cell_solid([0,1,2],[0,1],[0,h],[(0,0,0),(1,0,0)]))
        options = dict(binary=Path(os.environ['MESH_TEST_BINARY']).resolve(),reference=True,verify=True,
                       checks={'components':1,'boundary_loop_count':0,'volume':{'outward':True}})
        local = ROOT/'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='cells-test-',dir=local) as directory:
            first = build(program,out=Path(directory)/'first',**options)
            second = revise(first['paths']['native'],{'height':1.5},out=Path(directory)/'raised',**options)
            self.assertAlmostEqual(first['mesh']['signed_volume'],2)
            self.assertAlmostEqual(second['mesh']['signed_volume'],3)

    @unittest.skipUnless(os.environ.get('MESH_TEST_BINARY'), 'Set MESH_TEST_BINARY for native tests')
    def test_native_components_and_pinches(self):
        local = ROOT/'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='cells-topology-',dir=local) as directory:
            for name, cell in [('separate',(2,0,0)), ('vertex',(1,1,1)), ('edge',(1,1,0))]:
                program = Program().add('body',cell_solid(
                    [0,1,2,3],[0,1,2],[0,1,2],[(0,0,0),cell]))
                options = dict(binary=Path(os.environ['MESH_TEST_BINARY']).resolve(),
                               reference=True,verify=True,out=Path(directory)/name,
                               checks={'components':2,'boundary_loop_count':0,
                                       'volume':{'outward':True}})
                if name == 'separate':
                    build(program,**options)
                else:
                    with self.assertRaises(KernelError):
                        build(program,**options)


if __name__ == '__main__':
    unittest.main()
