"""Transport-level compact apply tests; no CLI build required."""
import io, json, os, queue, sys, threading, unittest
from pathlib import Path
from types import SimpleNamespace
ROOT=next(p for p in Path(__file__).resolve().parents if (p/'Cargo.toml').exists())
sys.path.insert(0, os.environ.get('MESH_TEST_SDK',str(ROOT/'sdk/python')))
from mold._legacy.mesh_kernel import Client
from mold._legacy.mesh_program import ProgramDocument, Program

def client():
 c=Client.__new__(Client)
 c.timeout=0; c.revision=0; c._ordinary_identity=None; c._session_mode='ordinary'
 c._lock=threading.Lock(); c._send_generation=0; c._responses=queue.Queue(); c._pending=None; c._closed=False; c._descriptions={}
 c._process=SimpleNamespace(stdin=io.BytesIO())
 return c

def answer(c, revision=1):
 c._responses.put({'ok':True,'result':{'current_revision':revision,'receipt':{'revision':1,'replayed':revision>1}}})
def sent(c): return [json.loads(x) for x in c._process.stdin.getvalue().splitlines()]
class CompactApplyTests(unittest.TestCase):
 def test_detail_and_goals_are_protocol_only(self):
  for detail in [None,'full','compact']:
   c=client(); answer(c); commands=[{'command':'check_goals','goals':[]}]; goals=[{'kind':'topology','vertices':0}]
   c.apply(commands,goals,request_id='same',detail=detail)
   request=sent(c)[0]
   self.assertEqual(request['commands'],commands+[{'command':'check_goals','goals':goals}])
   self.assertEqual(commands,[{'command':'check_goals','goals':[]}])
   self.assertEqual(request.get('detail'),detail)
   self.assertEqual(request['request_id'],'same')
 def test_invalid_detail_precedes_revision_bootstrap(self):
  c=client(); c.revision=None
  with self.assertRaises(ValueError): c.apply([],detail='bad')
  self.assertEqual(sent(c),[])
 def test_historical_receipt_does_not_roll_back_sdk_revision(self):
  c=client(); answer(c,3); c.apply([],request_id='old',detail='compact')
  self.assertEqual(c.revision,3)
 def test_build_forwarding_and_parameter_named_detail(self):
  class Recorder:
   def __init__(self): self.calls=[]
   def apply(self,*args,**kwargs): self.calls.append((args,kwargs)); return 'ok'
  c=Recorder(); d=ProgramDocument(c); definition={'version':1,'parameters':{},'steps':[]}
  d.build(definition); self.assertEqual(c.calls[-1][1],{})
  d.build(Program(),detail='compact'); self.assertEqual(c.calls[-1][1],{'detail':'compact'})
  d.set_parameters(detail=3); self.assertEqual(c.calls[-1],(([{'command':'set_parameters','values':{'detail':3}}],),{}))
if __name__=='__main__': unittest.main()
