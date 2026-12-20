"""Frozen indexed-region edits against actual ordinary native cages (CPU)."""
from copy import deepcopy
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'sdk/python'))
import mesh
from mold._legacy.mesh_cage_edit import move_indexed_region, _replacement
from mold._legacy.mesh_kernel import Client


class CageEditTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.root = Path(__file__).resolve().parents[1]
        cls.binary = Path(os.environ.get('MESH_CLI', cls.root / 'target/release/mesh-cli')).resolve()
        if not cls.binary.is_file():
            raise unittest.SkipTest('existing release CLI required')

    def setUp(self):
        local = self.root / 'artifacts/local'
        local.mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(prefix='cage-edit-test-', dir=local)
        self.addCleanup(self.temp.cleanup)
        self.directory = Path(self.temp.name)

    def source(self, *, shared=False):
        vertices = [[0.,0.,0.],[1.,0.,0.],[1.,1.,0.],[0.,1.,0.],
                    [0.,0.,1.],[1.,0.,1.],[1.,1.,1.],[0.,1.,1.]]
        if shared:
            height = mesh.Parameter('height', 1., .5, 2.)
            for point in vertices:
                if point[2] == 1.:
                    point[2] = height.ref(scale=.5, offset=.5)
        faces = [[3,2,1,0],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7],[4,5,6,7]]
        program = mesh.Program().add('cage', mesh.indexed_surface(vertices,faces,
                    vertex_groups={'top':[4,5,6,7], 'front':[0,1,4,5]}))
        report = mesh.build(program,binary=self.binary,reference=True,out=self.directory/'source')
        return Path(report['paths']['native'])

    def move(self, source, **options):
        kwargs = dict(step='cage',count=4,axis='z',group='top',delta=.25,tolerance=1e-6,
                      binary=self.binary,reference=True,out=self.directory/'edited')
        kwargs.update(options)
        return move_indexed_region(source,**kwargs)

    def inspect(self, source):
        with Client(self.binary,reference=True) as client:
            return mesh.ProgramDocument(client).load(source)

    def test_shared_controls_local_offsets_full_history_and_frozen_domain(self):
        source = self.source(shared=True)
        immutable = source.read_bytes()
        before = self.inspect(source)
        result = self.move(source,where={'z':1.})
        self.assertEqual(source.read_bytes(),immutable)
        self.assertEqual(result['selected_vertex_count'],4)
        self.assertEqual(result['target_domain']['original_local_indices'],[4,5,6,7])
        receipt = json.loads(Path(result['paths']['receipt']).read_text())
        self.assertEqual(receipt['selected_vertex_count'],4)
        self.assertEqual(receipt['target_domain'],result['target_domain'])
        self.assertTrue(result['verification']['submitted_export_from_second_fresh_process'])
        after = self.inspect(result['paths']['native'])
        expected = deepcopy(before['program'])
        for point in expected['steps'][0]['action']['params']['positions'][4:]:
            point[2]['offset'] = .75
        self.assertEqual(after['program'],expected)
        self.assertEqual(after['revision'],before['revision']+1)
        self.assertEqual(after['document_id'],before['document_id'])

    def test_exact_where_to_and_group_intersection(self):
        source = self.source()
        result = self.move(source,group='front',where={'z':1.},count=2,delta=None,to=1.5)
        after = self.inspect(result['paths']['native'])
        points = after['program']['steps'][0]['action']['params']['positions']
        self.assertEqual([p[2] for p in points],[0.,0.,0.,0.,1.5,1.5,1.,1.])

    def test_argument_failures_and_noop_are_atomic(self):
        source = self.source()
        immutable = source.read_bytes()
        cases = [dict(count=3),dict(count=True),dict(axis='xy'),dict(tolerance=-1),
                 dict(group=None),dict(group='missing'),dict(where={'q':1.}),
                 dict(where={'z':{'parameter':'height'}}),dict(delta=0.),dict(to=1.5),
                 dict(delta=None,to=1.),dict(delta=1e-300),dict(step='other'),
                 dict(where={'z':1.0000000000000002}),dict(delta=2**53+1)]
        for case in cases:
            with self.subTest(case=case),self.assertRaises(ValueError):
                self.move(source,**case)
            self.assertFalse((self.directory/'edited').exists())
            self.assertEqual(source.read_bytes(),immutable)

    def test_source_race_rejected(self):
        source = self.source()
        from mold._legacy import mesh_cage_edit
        real = mesh_cage_edit.patch_source
        def race(*args,**kwargs):
            source.write_bytes(source.read_bytes()+b'\n')
            return real(*args,**kwargs)
        with patch('mold._legacy.mesh_cage_edit.patch_source',side_effect=race):
            with self.assertRaisesRegex(ValueError,'Source changed'):
                self.move(source)
        self.assertFalse((self.directory/'edited').exists())

    def test_attached_target_is_rejected(self):
        source = self.source()
        attached = self.directory/'attached.mesh.json'
        with Client(self.binary,reference=True) as client:
            snapshot = mesh.ProgramDocument(client).load(source)
            client.call(dict(command='save_with_dimension_target',path=str(attached),
                             expected_revision=snapshot['revision'],target=dict(
                                 kind='simple_prism',outline=[[0.,0.],[1.,0.],[1.,1.],[0.,1.]],
                                 height=1.,tolerance=1e-6,volume_tolerance=1e-5,max_triangles=12)))
        with self.assertRaisesRegex(ValueError,'Attached dimension target'):
            self.move(attached)
        self.assertFalse((self.directory/'edited').exists())

    def test_actual_original_export_must_match_full_cage(self):
        source = self.source()
        program = self.inspect(source)['program']
        for point in program['steps'][0]['action']['params']['positions']:
            point[0] += 3.
        extra = self.directory/'extra-base.mesh.json'
        with Client(self.binary,reference=True) as client:
            client.apply([dict(command='operation',operation=dict(kind='primitive',
                          parameters=dict(kind='box',size=[.2,.2,.2])))])
            document = mesh.ProgramDocument(client)
            document.build(program)
            document.save(extra)
        with self.assertRaisesRegex(ValueError,'Measurement'):
            self.move(extra)
        self.assertFalse((self.directory/'edited').exists())

    def test_unrepresentable_affine_target_rejects_without_rounding(self):
        parameters = {'x':{'value':1e8}}
        with self.assertRaisesRegex(ValueError,'local affine offset'):
            _replacement({'parameter':'x','offset':-1e8},parameters,0.,.1)

    def test_affine_target_cancellation_uses_exact_alternative(self):
        parameters = {'x':{'value':1e20}}
        self.assertEqual(_replacement({'parameter':'x','scale':0.,'offset':1e20},
                                     parameters,1e20,1.),
                         {'parameter':'x','scale':0.,'offset':1.})

    def test_zero_tolerance_and_signed_zero_numeric_match(self):
        source = self.source()
        result = self.move(source,group='front',where={'y':-0.,'z':1.},count=2,tolerance=0.)
        self.assertEqual(result['selected_vertex_count'],2)


if __name__ == '__main__':
    unittest.main()
