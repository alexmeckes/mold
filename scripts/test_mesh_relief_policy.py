"""Independent relief dimensions, drawing bindings and complete surface audit."""
from copy import deepcopy
from fractions import Fraction as F
from pathlib import Path
import sys
import tempfile
import unittest
sys.path.insert(0, str(Path(__file__).resolve().parents[1]/'sdk/python'))
from mold._legacy.mesh_dimension_policy import dimension_policy_from_spec, retained_dimension_policy
from mold._legacy.mesh_drawing import compile_drawing
from mold._legacy.mesh_panel_check import check_panels
from mold._legacy.mesh_relief_policy import separable_height_grid_policy


def example():
    return dict(kind='separable_height_grid', x=[0,1,2], y=[0,1],
                f=[0,{'parameter':'peak'},0], g=[0,.5], base=1, bottom=0,
                dimensions={'peak':1}, tolerance=1e-5, volume_tolerance=1e-4,
                max_triangles=100)


class ReliefPolicyTests(unittest.TestCase):
    def test_exact_continuous_integral_and_complete_cage(self):
        result = dimension_policy_from_spec(example())
        checks, panels = result['checks'], result['export_checks']['panels']
        self.assertEqual(checks['euler_characteristic'],2)
        self.assertEqual(len(panels['vertices']),12)
        self.assertEqual(len(panels['faces']),10)
        interval=checks['volume']
        center=F(7,2)
        self.assertLessEqual(center-F(interval['min']),F(1e-4))
        self.assertLessEqual(F(interval['max'])-center,F(1e-4))
        self.assertLess(F(interval['min']),center)
        self.assertGreater(F(interval['max']),center)

    def test_retain_original_inputs_and_resolve_named_knot(self):
        spec=example()
        retained, result=retained_dimension_policy(spec,target_values={'peak':1.25})
        self.assertEqual(retained['f'],spec['f'])
        self.assertEqual(retained['dimensions'],{'peak':1.25})
        self.assertEqual(spec['dimensions'],{'peak':1})
        self.assertEqual(result['checks']['bounds']['max'][2],2.75)
        program=compile_drawing(spec,parameter_bounds={'peak':{'min':.5,'max':1.5}}).program()
        action=program['steps'][0]['action']
        self.assertEqual(action['kind'],'separable_height_grid')
        self.assertEqual(action['params']['f'][1],{'parameter':'peak','scale':1,'offset':0})
        self.assertEqual(action['params']['coordinate_bound'],1e6)
        self.assertEqual(action['params']['max_rounding_error'],1e-5)
        self.assertEqual(program['parameters']['peak'],{'value':1,'min':.5,'max':1.5})

    def test_bind_all_geometry_fields(self):
        spec=example()
        spec['dimensions']={'k':1}
        spec.update(x=[0,{'parameter':'k','scale':2}], y=[0,{'parameter':'k'}],
                    f=[0,{'parameter':'k'}],g=[0,{'parameter':'k','scale':.5}],
                    base={'parameter':'k'},bottom={'parameter':'k','scale':0,'offset':-1})
        compile_drawing(spec,parameter_bounds={'k':{'min':.9,'max':1.1}})

    def test_reject_invalid_and_precision_fields(self):
        for fields in [dict(x=[0,0,2]),dict(x=[0,2,1]),dict(f=[0]),dict(y=[0]),
                       dict(base=-2),dict(bottom=1),dict(coordinate_bound=0),
                       dict(coordinate_bound=1),dict(max_rounding_error=-1),
                       dict(max_rounding_error={'parameter':'peak'}),
                       dict(coordinate_bound={'parameter':'peak'}),
                       dict(base=True),dict(g=[0,float('inf')]),
                       dict(x=list(range(34)),f=[0]*34),dict(x=[1e-50,1,2]),
                       dict(x=list(range(12)),f=[0]*12,y=list(range(12)),g=[0]*12),
                       dict(max_triangles=1)]:
            with self.subTest(fields=fields),self.assertRaises(ValueError):
                dimension_policy_from_spec({**example(),**fields})
        with self.assertRaisesRegex(ValueError,'rounding'):
            dimension_policy_from_spec({**example(),'base':1.1,'max_rounding_error':0})
        with self.assertRaisesRegex(ValueError,'volume_tolerance'):
            dimension_policy_from_spec({**example(),'base':1.1,'volume_tolerance':0})
        with self.assertRaisesRegex(ValueError,'collapses'):
            dimension_policy_from_spec({**example(),'x':[1,1+1e-8,2]})

    def test_export_rejects_local_top_floor_wall_defects(self):
        panels=dimension_policy_from_spec(example())['export_checks']['panels']
        triangles=[]
        for face in panels['faces']:
            triangles.extend([[face[0],face[i],face[i+1]] for i in range(1,len(face)-1)])
        def audit(vertices,faces):
            with tempfile.TemporaryDirectory() as directory:
                path=Path(directory)/'mesh.obj'
                path.write_text(''.join('v '+' '.join(map(str,p))+'\n' for p in vertices)
                                + ''.join('f '+' '.join(str(i+1) for i in t)+'\n' for t in faces))
                return check_panels(path,**panels)
        self.assertTrue(audit(panels['vertices'],triangles)['ok'])
        for index in (0,7,11):
            vertices=deepcopy(panels['vertices'])
            vertices[index][2]+=.01
            self.assertFalse(audit(vertices,triangles)['ok'])
        self.assertFalse(audit(panels['vertices'],triangles[:-1])['ok'])
        triangles[0].reverse()
        self.assertFalse(audit(panels['vertices'],triangles)['ok'])

    def test_native_build_named_edit_and_target_retention(self):
        from mold._legacy.mesh_drawing import build_drawing
        from mesh import revise
        root=Path(__file__).resolve().parents[1]
        binary=root/'target/release/mesh-cli'
        if not binary.is_file():
            self.skipTest('existing release CLI required')
        # A stale release binary cannot exercise this newly added action.
        from mold._legacy.mesh_kernel import Client
        with Client(binary, reference=True) as client:
            capabilities=client.call({'command':'capabilities'})
        if 'separable_height_grid' not in capabilities.get('modeling_primitives', {}):
            self.skipTest('release CLI requires separable_height_grid support')
        local=root/'artifacts/local'
        local.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix='relief-test-',dir=local) as directory:
            spec=example()
            original=build_drawing(spec,parameter_bounds={'peak':{'min':.5,'max':1.5}},
                        binary=binary,out=Path(directory)/'original',reference=True)
            self.assertTrue(original['ok'])
            self.assertEqual(original['verification']['dimension_target']['target'],spec)
            revised=revise(original['paths']['native'],{'peak':1.25},binary=binary,
                        out=Path(directory)/'revised',reference=True,verify=True,
                        expected_parameters={'peak':1},use_saved_target=True,
                        target_values={'peak':1.25})
            self.assertTrue(revised['ok'])
            target=revised['verification']['dimension_target']['target']
            self.assertEqual(target['f'],spec['f'])
            self.assertEqual(target['dimensions'],{'peak':1.25})

    def test_f64_height_association_and_zero_tolerance(self):
        result=separable_height_grid_policy([0,1],[0,1],[0,.5],[0,.25],1,0,
                   tolerance=1e-12,volume_tolerance=0,max_triangles=12,max_rounding_error=0)
        self.assertEqual(result['checks']['volume'],{'min':1.375,'max':1.375})
        self.assertEqual(result['export_checks']['panels']['vertices'][-1],[1,1,1.75])


if __name__=='__main__':
    unittest.main()
