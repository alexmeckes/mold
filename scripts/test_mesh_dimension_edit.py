"""Guarded named drawing edits, complete original audit and source race safety."""
from copy import deepcopy
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'sdk/python'))
from mold._legacy.mesh_dimension_edit import edit_dimension, edit_dimensions
from mold._legacy.mesh_drawing import build_drawing
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import ProgramDocument
from mold._legacy.mesh_author import revise
from test_mesh_drawing import examples

BINARY=Path(os.environ.get('MESH_TEST_BINARY',ROOT/'target/release/mesh-cli')).resolve()


class DimensionEditTests(unittest.TestCase):
    def setUp(self):
        if not BINARY.exists():self.skipTest('existing release CLI required')
        self.temp=tempfile.TemporaryDirectory(dir=ROOT/'artifacts/local',prefix='dimension-edit-')
        self.addCleanup(self.temp.cleanup)
        self.path=Path(self.temp.name)
        self.options=dict(binary=BINARY,reference=True)

    def build(self,spec=None,bounds=None,folder='original'):
        if spec is None:spec,bounds,_=examples()[0]
        return build_drawing(spec,parameter_bounds=bounds,out=self.path/folder,**self.options)

    def edit(self,source,name='w',expected=2,value=2.1,folder='revised'):
        return edit_dimension(source,name=name,expected=expected,value=value,
                              out=self.path/folder,**self.options)

    def test_batch_changes_two_controls_in_one_revision_and_rejects_partial_edits(self):
        spec, bounds, _ = examples()[0]
        spec['dimensions']['depth'] = 1
        spec['height'] = {'parameter': 'depth'}
        bounds['depth'] = {'min': .5, 'max': 2}
        original = self.build(spec, bounds)
        source = Path(original['paths']['native'])
        original_bytes = source.read_bytes()
        first = ('w', 2, 2.1)
        for last in [('depth', 1, 3), ('depth', .9, 1.5), ('w', 2, 2.2), ('depth', 1, 1)]:
            with self.subTest(last=last), self.assertRaises((ValueError, RuntimeError)):
                edit_dimensions(source, changes=[first, last], out=self.path/'rejected', **self.options)
            self.assertFalse((self.path/'rejected').exists())
        report = edit_dimensions(source, changes=[first, ('depth', 1, 1.5)],
                                 out=self.path/'revised', **self.options)
        self.assertEqual(report['document_id'], original['document_id'])
        self.assertEqual(report['revision'], original['revision'] + 1)
        self.assertEqual(report['verification']['dimension_target']['target']['dimensions'],
                         dict(w=2.1, depth=1.5))
        self.assertTrue(report['edit_receipt']['unchanged_retained_program_fields'])
        self.assertTrue(report['verification']['submitted_export_from_second_fresh_process'])
        from mold._legacy.mesh_receipt import check_delivery_receipt
        locality = check_delivery_receipt(report['paths']['receipt'])['recorded_edit_locality']
        drawing = locality['drawing_changes']
        self.assertEqual([(c['path'], c['old'], c['new']) for c in drawing['changes']],
                         [(['dimensions', 'depth'], 1, 1.5), (['dimensions', 'w'], 2, 2.1)])
        self.assertFalse(drawing['truncated'])
        self.assertEqual(drawing, report['edit_receipt']['drawing_changes'])
        self.assertEqual(source.read_bytes(), original_bytes)

    def test_each_drawing_kind_retains_source_and_independent_target(self):
        relief=dict(kind='separable_height_grid',dimensions={'peak':1},x=[0,1,2],y=[0,1],
                    f=[0,{'parameter':'peak'},0],g=[0,.5],base=1,bottom=0,
                    tolerance=1e-5,volume_tolerance=1e-4,max_triangles=100)
        fixtures=examples()+[(relief,{'peak':{'min':.5,'max':1.5}},{'peak':1.25})]
        for i,(spec,bounds,updates) in enumerate(fixtures):
            with self.subTest(kind=spec['kind']):
                built=self.build(spec,bounds,folder=str(i)+'-original')
                source=Path(built['paths']['native']);before=source.read_bytes()
                name,value=next(iter(updates.items()))
                changed=self.edit(source,name,spec['dimensions'][name],value,str(i)+'-revised')
                self.assertEqual(source.read_bytes(),before)
                self.assertEqual(changed['document_id'],built['document_id'])
                self.assertEqual(changed['revision'],built['revision']+1)
                target=deepcopy(spec);target['dimensions'][name]=value
                self.assertEqual(changed['verification']['dimension_target']['target'],target)
                receipt=changed['edit_receipt']
                self.assertEqual(receipt['parameters'],{name:{'before':spec['dimensions'][name],'after':value}})
                self.assertTrue(receipt['unchanged_retained_program_fields'])
                self.assertEqual(receipt['source_sha256'],hashlib.sha256(before).hexdigest())
                self.assertTrue(changed['verification']['submitted_export_from_second_fresh_process'])
                self.assertEqual(json.loads(Path(changed['paths']['receipt']).read_text()),changed)

    def test_reject_unknown_wrong_expected_noop_outside_bounds(self):
        built=self.build();source=Path(built['paths']['native']);before=source.read_bytes()
        for args in [dict(name='missing'),dict(expected=1.9),dict(value=2),dict(value=3),
                     dict(value=True),dict(value=2**53+1),dict(expected=float('nan'))]:
            with self.subTest(args=args),self.assertRaises((ValueError,RuntimeError)):
                self.edit(source,**args)
            self.assertFalse((self.path/'revised').exists())
            self.assertEqual(source.read_bytes(),before)

    def test_reject_mismatched_target_and_stale_target(self):
        spec,bounds,_=examples()[0];built=self.build(spec,bounds)
        for label,target in [('wrong-old',{**spec,'dimensions':{'w':2.05}}),
                             ('wrong-geometry',{**spec,'height':4})]:
            source=self.path/(label+'.json')
            with Client(BINARY,reference=True) as client:
                snapshot=ProgramDocument(client).load(built['paths']['native'])
                client.call(dict(command='save_with_dimension_target',path=str(source),
                                 expected_revision=snapshot['revision'],target=target))
            with self.assertRaises(ValueError):self.edit(source)
            self.assertFalse((self.path/'revised').exists())
        source=self.path/'wrong-native-value.json'
        with Client(BINARY,reference=True) as client:
            doc=ProgramDocument(client);doc.load(built['paths']['native'])
            doc.set_parameters(w=2.05);snapshot=doc.inspect()
            client.call(dict(command='save_with_dimension_target',path=str(source),
                             expected_revision=snapshot['revision'],target=spec))
        with self.assertRaisesRegex(ValueError,'Retained parameter expectation failed'):
            self.edit(source)
        source=self.path/'stale.json'
        with Client(BINARY,reference=True) as client:
            doc=ProgramDocument(client);doc.load(built['paths']['native'])
            doc.set_parameters(w=2.05);doc.save(source)
        with self.assertRaisesRegex(ValueError,'stale'):self.edit(source)

    def test_signed_zero_old_values_are_exact(self):
        spec,bounds,_=examples()[0]
        spec['dimensions']['offset']=-0.0
        spec['origin'][0]={'parameter':'offset'}
        bounds['offset']={'min':-.1,'max':.1}
        built=self.build(spec,bounds)
        with self.assertRaises(ValueError):
            self.edit(built['paths']['native'],'offset',0.0,.05)
        changed=self.edit(built['paths']['native'],'offset',-0.0,.05)
        self.assertEqual(changed['parameters']['offset']['value'],.05)

    def test_reject_different_f64_with_unchanged_physical_geometry(self):
        import math
        built=self.build()
        with self.assertRaisesRegex(ValueError,'represented surface geometry unchanged'):
            self.edit(built['paths']['native'],value=math.nextafter(2.0,math.inf))
        self.assertFalse((self.path/'revised').exists())
        spec,bounds,_=examples()[0]
        spec['dimensions']['offset']=0.0
        spec['origin'][0]={'parameter':'offset'}
        bounds['offset']={'min':-.1,'max':.1}
        built=self.build(spec,bounds,folder='zero-original')
        with self.assertRaisesRegex(ValueError,'represented surface geometry unchanged'):
            self.edit(built['paths']['native'],'offset',0.0,-0.0)
        self.assertFalse((self.path/'revised').exists())

    def test_reaudit_source_hash_guard_between_clients(self):
        built=self.build();source=Path(built['paths']['native'])
        def race(*args,**kwargs):
            source.write_bytes(source.read_bytes()+b'\n')
            return revise(*args,**kwargs)
        with patch('mold._legacy.mesh_dimension_edit.revise',side_effect=race):
            with self.assertRaisesRegex(ValueError,'Source changed'):
                self.edit(source)
        self.assertFalse((self.path/'revised').exists())

    def test_revise_source_hash_guard_before_publication(self):
        from mold._legacy import mesh_author
        built=self.build();source=Path(built['paths']['native'])
        original_verify=mesh_author.verify_reopen
        def race(*args,**kwargs):
            result=original_verify(*args,**kwargs)
            source.write_bytes(source.read_bytes()+b'\n')
            return result
        with patch('mold._legacy.mesh_author.verify_reopen',side_effect=race):
            with self.assertRaisesRegex(ValueError,'Source changed before publication'):
                self.edit(source)
        self.assertFalse((self.path/'revised').exists())


if __name__=='__main__':unittest.main()
