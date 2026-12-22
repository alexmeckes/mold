"""Thin Assembly JSONL wires and failure propagation; no Rust process/build."""
from pathlib import Path
import copy
import sys
import unittest
from unittest.mock import patch
ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT/'sdk/python'))
from mold._legacy.mesh_layout import Assembly

class FakeClient:
    def __init__(self):self.requests=[];self.revision=7;self.failure=None
    def inspect(self,**kwargs):
        self.requests.append(dict(command='inspect',**kwargs));return {'revision':7}
    def call(self,request):
        self.requests.append(copy.deepcopy(request))
        if self.failure:raise self.failure
        return {'revision':7,'asset_id':'asset','request':request}

class AssemblyReadTests(unittest.TestCase):
    def test_open_only_internal_compact_reads_and_full_public_default(self):
        c=FakeClient();assembly=Assembly.open(c,Path('source.native.json'))
        self.assertIs(assembly.client,c)
        self.assertEqual(c.requests,[{'command':'inspect','detail':'compact'},
            {'command':'asset_load','expected_revision':7,'path':'source.native.json','detail':'compact'}])
        assembly.inspect();self.assertEqual(c.requests[-1],{'command':'asset_inspect'})
        assembly.inspect(detail='full');self.assertEqual(c.requests[-1],{'command':'asset_inspect','detail':'full'})
        assembly.inspect(detail='compact');self.assertEqual(c.requests[-1],{'command':'asset_inspect','detail':'compact'})
        count=len(c.requests)
        with self.assertRaises(ValueError):assembly.inspect(detail='invalid')
        self.assertEqual(len(c.requests),count)

    def test_explicit_inspection_guards_and_part_local_f64_wires(self):
        c=FakeClient();a=Assembly(c)
        a.inspect_part_program('guide',expected_asset_id='A',expected_revision=2)
        self.assertEqual(c.requests[-1],{'command':'asset_inspect_part_program','part':'guide','expected_asset_id':'A','expected_revision':2})
        a.inspect_part_program('guide',expected_asset_id='A',expected_revision=2,detail='full')
        self.assertEqual(c.requests[-1]['detail'],'full')
        a.inspect_part_path('guide','route',expected_asset_id='A',expected_revision=2)
        self.assertEqual(c.requests[-1],{'command':'asset_inspect_part_path','part':'guide','name':'route','expected_asset_id':'A','expected_revision':2})
        distances=[1.123456789123,0.,1.123456789123]
        a.inspect_part_path('guide','route',expected_asset_id='A',expected_revision=2,distances=distances,parameterization='ideal_clothoid_arclength')
        self.assertEqual(c.requests[-1]['distances'],distances)
        self.assertEqual(c.requests[-1]['parameterization'],'ideal_clothoid_arclength')
        distances[0]=0;self.assertEqual(c.requests[-1]['distances'][0],1.123456789123)
        a.inspect_part_path('guide','bend',expected_asset_id='A',expected_revision=2,distances=distances,parameterization='ideal_arc_arclength')
        self.assertEqual(c.requests[-1]['distances'],distances)
        self.assertEqual(c.requests[-1]['parameterization'],'ideal_arc_arclength')
        count=len(c.requests)
        with self.assertRaises(ValueError):a.inspect_part_path('guide','route',expected_asset_id='A',expected_revision=2,distances=[True])
        with self.assertRaises(TypeError):a.inspect_part_program('guide',expected_revision=2)
        self.assertEqual(len(c.requests),count)

    def test_part_control_edit_one_request_no_retry_and_shared_control_route_unchanged(self):
        c=FakeClient();a=Assembly(c);values={'length':2.5}
        a.set_part_parameters('guide',values,expected_revision=3,request_id='edit')
        self.assertEqual(c.requests,[{'command':'asset_apply','expected_revision':3,'request_id':'edit','commands':[{'command':'edit_part','part':'guide','commands':[{'command':'set_parameters','values':values}]}]}])
        a.set_parameters({'shared':4},request_id='shared')
        self.assertEqual(c.requests[-1],{'command':'asset_apply','expected_revision':7,'request_id':'shared','commands':[{'command':'set_asset_parameters','values':{'shared':4.}}]})
        c.failure=RuntimeError('stale or timeout')
        count=len(c.requests)
        with self.assertRaisesRegex(RuntimeError,'stale or timeout'):a.set_part_parameters('guide',values,expected_revision=3,request_id='edit')
        self.assertEqual(len(c.requests),count+1)
        for values in ({},{'x':True},{'x':float('inf')},{'x':2**54+1}):
            with self.assertRaises(ValueError):a.set_part_parameters('guide',values,expected_revision=3)
        with self.assertRaises(ValueError):a.set_part_parameters('guide',{'x':2},expected_revision=3,request_id='')
        self.assertEqual(len(c.requests),count+1)
        c.failure=None
        with patch('mold._legacy.mesh_layout.uuid.uuid4',return_value='generated-id'):
            a.set_part_parameters('guide',{'x':2},expected_revision=9)
        self.assertEqual(c.requests[-1]['request_id'],'generated-id')

    def test_save_pair_and_failed_open_propagate_without_retries(self):
        c=FakeClient();a=Assembly(c)
        a.save(Path('pretty.json'));a.save_compact(Path('compact.json'))
        self.assertEqual(c.requests,[{'command':'asset_save','path':'pretty.json'},{'command':'asset_save_compact','path':'compact.json'}])
        c=FakeClient();c.failure=RuntimeError('rejected load')
        with self.assertRaisesRegex(RuntimeError,'rejected load'):Assembly.open(c,'bad.json')
        self.assertEqual(len(c.requests),2)

if __name__=='__main__':unittest.main()
