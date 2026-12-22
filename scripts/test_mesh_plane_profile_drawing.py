"""Public plane-profile drawing/corner integration with unchanged physical gates."""
import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT/'sdk/python'))
import mesh
from mold._legacy.mesh_kernel import Client
BINARY = Path(os.environ.get('MESH_TEST_BINARY', ROOT/'target/release/mesh-cli')).resolve()


def profile():
    return dict(kind='plane_capped_profile',
                outer=[[0.,0.],[6.,0.],[6.,4.],[4.,4.],[4.,3.],[2.,3.],[2.,4.],[0.,4.]],
                holes=[dict(name='bore',points=[[.5,.5],[.5,1.5],[1.5,1.5],[1.5,.5]]),
                       dict(name='vent',points=[[4.5,.5],[4.5,1.5],[5.5,.5]])],
                lower=[0.,0.,0.],upper=[{'parameter':'height'},.1,.025],
                dimensions={'height':1.},tolerance=1e-5,volume_tolerance=1e-4,max_triangles=300)


class PlaneProfileDrawingTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not BINARY.exists(): raise unittest.SkipTest('existing release binary required')

    def setUp(self):
        self.temp=tempfile.TemporaryDirectory(dir=ROOT/'artifacts/local',prefix='plane-profile-test-')
        self.addCleanup(self.temp.cleanup)
        self.path=Path(self.temp.name)
        self.options=dict(binary=BINARY,reference=True)

    def build(self):
        return mesh.build_drawing(profile(),parameter_bounds={'height':dict(min=.8,max=1.2)},
                                  out=self.path/'built',**self.options)

    def edit(self,source,**updates):
        opts=dict(loop='bore',index=0,expected=[.5,.5],value=[.4,.5],out=self.path/'edited')
        opts.update(updates)
        return mesh.edit_profile_corner(source,**opts,**self.options)

    def test_concave_two_named_holes_outer_and_hole_edits_preserve_bindings(self):
        built=self.build(); source=Path(built['paths']['native']); before=source.read_bytes()
        for name,opts in [('hole',{}),('outer',dict(loop='outer',index=1,expected=[6.,0.],value=[6.2,0.]))]:
            with self.subTest(name=name):
                result=self.edit(source,out=self.path/name,**opts)
                self.assertEqual(result['document_id'],built['document_id'])
                self.assertEqual(result['revision'],built['revision']+1)
                self.assertTrue(result['verification']['submitted_export_from_second_fresh_process'])
                a=json.loads(before)['payload']['content']['program']['definition']
                b=json.loads(Path(result['paths']['native']).read_text())['payload']['content']['program']['definition']
                expected=copy.deepcopy(a);params=expected['steps'][0]['action']['params']
                if name=='hole':params['holes'][0]['points'][0]=[.4,.5]
                else:params['outer'][1]=[6.2,0.]
                self.assertEqual(b,expected)
                target=result['verification']['dimension_target']['target']
                original=profile(); expected_target=copy.deepcopy(original)
                if name=='hole':expected_target['holes'][0]['points'][0]=[.4,.5]
                else:expected_target['outer'][1]=[6.2,0.]
                self.assertEqual(target,expected_target)
                self.assertEqual(source.read_bytes(),before)

    def test_rejections_do_not_publish(self):
        built=self.build();source=Path(built['paths']['native']);before=source.read_bytes()
        invalid=[dict(expected=[.6,.5]),dict(value=[.5,.5]),dict(value=[.5,.5+1e-12]),
                 dict(loop='absent'),dict(index=99),dict(value=[7.,.5]),
                 dict(value=[1.5,1.6]),dict(loop='outer',index=1,expected=[6.,0.],value=[-1.,4.])]
        for i,opts in enumerate(invalid):
            out=self.path/f'reject-{i}'
            with self.subTest(opts=opts),self.assertRaises(ValueError):self.edit(source,out=out,**opts)
            self.assertFalse(out.exists())
            self.assertEqual(source.read_bytes(),before)

    def test_invalid_winding_and_overlapping_holes_reject_construction(self):
        for label in ('outer-winding','hole-winding','overlap'):
            spec=profile()
            if label=='outer-winding':spec['outer'].reverse()
            elif label=='hole-winding':spec['holes'][0]['points'].reverse()
            else:spec['holes'][1]['points']=[[.6,.6],[.6,1.4],[1.4,.6]]
            out=self.path/label
            with self.subTest(label=label),self.assertRaises(ValueError):
                mesh.build_drawing(spec,parameter_bounds={'height':dict(min=.8,max=1.2)},out=out,**self.options)
            self.assertFalse(out.exists())

    def test_stale_and_mismatched_saved_drawing_reject(self):
        built=self.build();source=built['paths']['native']
        with Client(BINARY,reference=True) as client:
            doc=mesh.ProgramDocument(client);snap=doc.load(source)
            wrong=profile();wrong['holes'][1]['points'][0][0]=4.4
            mismatch=self.path/'mismatch.json'
            client.call(dict(command='save_with_dimension_target',path=str(mismatch),
                             expected_revision=snap['revision'],target=wrong))
            doc.set_parameters(height=1.1);stale=self.path/'stale.json';doc.save(stale)
        for i,source in enumerate((mismatch,stale)):
            out=self.path/f'invalid-target-{i}'
            with self.subTest(source=source),self.assertRaises(ValueError):self.edit(source,out=out)
            self.assertFalse(out.exists())

    def test_mixed_bound_corner_and_named_dimension_route(self):
        spec=profile();spec['outer'][1][0]={'parameter':'reach'};spec['dimensions']['reach']=6.
        built=mesh.build_drawing(spec,parameter_bounds={'height':dict(min=.8,max=1.2),
                                                       'reach':dict(min=5.8,max=6.2)},
                                out=self.path/'mixed',**self.options)
        source=Path(built['paths']['native'])
        literal=self.edit(source,loop='outer',index=1,expected=[6.,0.],value=[6.,-.2])
        native=json.loads(Path(literal['paths']['native']).read_text())['payload']['content']['program']['definition']
        self.assertEqual(native['steps'][0]['action']['params']['outer'][1][0],
                         {'parameter':'reach','scale':1.,'offset':0.})
        out=self.path/'bound-reject'
        with self.assertRaises(ValueError):
            self.edit(source,loop='outer',index=1,expected=[6.,0.],value=[6.1,0.],out=out)
        self.assertFalse(out.exists())
        moved=self.edit(source,loop='outer',index=1,expected=[6.,0.],value=[6.125,0.],
                        local_offset=True,out=self.path/'offset')
        revised=moved['verification']['dimension_target']['target']
        expected_target=copy.deepcopy(spec)
        expected_target['outer'][1][0]['offset']=.125
        self.assertEqual(revised,expected_target)
        self.assertTrue(moved['verification']['submitted_export_from_second_fresh_process'])
        change=mesh.compare_revisions(source,moved['paths']['native'],**self.options)
        field=change['program']['changes']
        self.assertEqual(len(field),1)
        self.assertEqual(field[0]['path'][-4:],['outer',1,0,'offset'])
        # The original parameter still drives this corner after the local edit.
        resized=mesh.edit_dimension(moved['paths']['native'],name='reach',expected=6.,value=6.125,
                                    out=self.path/'resized',**self.options)
        self.assertAlmostEqual(resized['mesh']['bounds']['max'][0],6.25)
        dimension=mesh.edit_dimension(source,name='reach',expected=6.,value=6.1,
                                      out=self.path/'dimension',**self.options)
        self.assertEqual(dimension['document_id'],built['document_id'])
        self.assertEqual(dimension['revision'],built['revision']+1)
        self.assertEqual(dimension['verification']['dimension_target']['target']['dimensions']['reach'],6.1)

    def test_omitted_holes_constructs_genus_zero(self):
        spec=profile();del spec['holes']
        built=mesh.build_drawing(spec,parameter_bounds={'height':dict(min=.8,max=1.2)},
                                out=self.path/'no-holes',**self.options)
        self.assertEqual(built['verification']['obj_topology']['topology']['euler_characteristic'],2)

    def test_public_cli_draw_and_named_hole_edit(self):
        spec=self.path/'spec.json';spec.write_text(json.dumps(dict(drawing=profile(),parameter_bounds={'height':dict(min=.8,max=1.2)})))
        env=dict(os.environ,PYTHONPATH=str(ROOT/'sdk/python'))
        def invoke(args):
            done=subprocess.run([sys.executable,'-m','mesh',*args,'--binary',str(BINARY),'--reference'],
                                cwd=ROOT,env=env,capture_output=True,text=True)
            self.assertEqual(done.returncode,0,done.stderr+done.stdout)
            return json.loads(done.stdout)
        built=invoke(['draw','--spec',str(spec),'--out',str(self.path/'cli-built')])
        result=invoke(['edit-profile-corner','--source',built['paths']['native'],'--loop','vent',
                       '--index','0','--expect','4.5','.5','--to','4.4','.5','--out',str(self.path/'cli-edited')])
        self.assertEqual(result['document_id'],built['document_id'])
        self.assertEqual(result['revision'],built['revision']+1)


if __name__=='__main__':unittest.main()
