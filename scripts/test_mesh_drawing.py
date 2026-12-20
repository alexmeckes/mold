"""Drawing compilation and real reference build/edit delivery for four targets."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
sys.path.insert(0,str(Path(__file__).resolve().parents[1]/'sdk/python'))
from mold._legacy.mesh_drawing import compile_drawing, build_drawing


def examples():
    ref = lambda name: {'parameter': name}
    common = dict(tolerance=1e-5,volume_tolerance=1e-4,max_triangles=300)
    return [
        ({**common,'kind':'simple_prism','dimensions':{'w':2},
          'outline':[[0,0],[ref('w'),0],[ref('w'),1],[0,1]],'height':1,
          'plane':'xz','origin':[0,3,0]},
         {'w':{'min':1.8,'max':2.2}}, {'w':2.1}),
        ({**common,'kind':'box_union','dimensions':{'w':2},
          'boxes':[{'min':[0,0,0],'max':[ref('w'),1,1]}]},
         {'w':{'min':1.8,'max':2.2}}, {'w':2.1}),
        ({**common,'kind':'faceted_sections','dimensions':{'r':1.2},'sides':8,
          'plane':'yz','sections':[{'station':0,'radius':1},
                                   {'station':1,'radius':ref('r')},
                                   {'station':2,'radius':.8}]},
         {'r':{'min':1.1,'max':1.4}}, {'r':1.3}),
        ({**common,'kind':'rectangular_profile','dimensions':{'a':-1,'b':2,'w':4},
          'outer':{'min':[0,0],'max':[ref('w'),3]},
          'holes':[{'min':[1,1],'max':[2,2]}], 'axis':'Y',
          'interval':[ref('a'),ref('b')]},
         {'a':{'min':-1.2,'max':-.8},'b':{'min':1.8,'max':2.2},
          'w':{'min':3.8,'max':4.2}}, {'a':-1.1,'b':2.1,'w':4.1}),
    ]


class DrawingTests(unittest.TestCase):
    def test_original_names_values_and_bounds(self):
        for spec,bounds,_ in examples():
            program = compile_drawing(spec,parameter_bounds=bounds).program()
            self.assertEqual(program['parameters'],{
                name:{'value':value,**bounds[name]} for name,value in spec['dimensions'].items()})
        spec,bounds,_ = examples()[-1]
        program = compile_drawing(spec,parameter_bounds=bounds).program()
        text = str(program)
        self.assertIn("'parameter': 'a'",text)
        self.assertIn("'parameter': 'b'",text)

    def test_affine_references_stay_native(self):
        spec,bounds,_ = examples()[0]
        spec['height'] = {'parameter':'h','scale':2,'offset':.5}
        spec['dimensions']['h'] = 1
        bounds['h'] = {'min':.8,'max':1.2}
        program = compile_drawing(spec,parameter_bounds=bounds).program()
        action = program['steps'][-1]['action']
        self.assertIn("'parameter': 'h', 'scale': 2, 'offset': 0.5",str(action))
        self.assertEqual(program['parameters']['h']['value'],1)

    def test_omitted_bounds_only_support_literal_drawings(self):
        spec, _, _ = examples()[0]
        with self.assertRaisesRegex(ValueError, 'every declared dimension'):
            compile_drawing(spec)
        literal = dict(kind='simple_prism', outline=[[0,0], [1,0], [0,1]], height=1,
                       tolerance=1e-6, volume_tolerance=1e-6, max_triangles=16)
        self.assertEqual(compile_drawing(literal).program(),
                         compile_drawing(literal, parameter_bounds={}).program())

    def test_reject_bad_domains(self):
        spec,bounds,_ = examples()[0]
        for bad in ({}, {'extra':{'min':0,'max':1}}, {'w':{'min':3,'max':4}},
                    {'w':{'min':1,'max':3,'extra':0}}):
            with self.assertRaises(ValueError):
                compile_drawing(spec,parameter_bounds=bad)
        with self.assertRaises(ValueError):
            compile_drawing({**spec,'unsupported':1},parameter_bounds=bounds)

    def test_wrapper_preserves_drawing(self):
        spec,bounds,_ = examples()[0]
        with patch('mold._legacy.mesh_drawing.build',return_value={'ok':True}) as build:
            self.assertTrue(build_drawing(spec,parameter_bounds=bounds,binary='mesh-cli')['ok'])
        self.assertEqual(build.call_args.kwargs['dimension_policy'],spec)
        self.assertTrue(build.call_args.kwargs['verify'])
        self.assertTrue(build.call_args.kwargs['receipt'])

    def test_native_build_and_edit_all_four(self):
        from mesh import revise
        root=Path(__file__).resolve().parents[1]
        binary=root/'target/release/mesh-cli'
        if not binary.is_file():
            self.skipTest('existing release CLI required')
        local=root/'artifacts/local'
        local.mkdir(exist_ok=True)
        temporary = tempfile.TemporaryDirectory(prefix='drawing-test-', dir=local)
        self.addCleanup(temporary.cleanup)
        out = Path(temporary.name)
        for spec,bounds,values in examples():
            kind=spec['kind']
            (out/kind).mkdir()
            result=build_drawing(spec,parameter_bounds=bounds,binary=binary,
                                 out=out/kind/'original',reference=True)
            self.assertTrue(result['ok'])
            self.assertEqual(result['verification']['dimension_target']['target'], spec)
            changed=revise(result['paths']['native'],values,binary=binary,
                          out=out/kind/'revised',reference=True,verify=True,
                          expected_parameters=spec['dimensions'],
                          use_saved_target=True,target_values=values)
            self.assertTrue(changed['ok'])
            for name,value in values.items():
                self.assertEqual(changed['parameters'][name]['value'],value)


if __name__=='__main__':
    unittest.main()
