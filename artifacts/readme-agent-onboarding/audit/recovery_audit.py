import hashlib
import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[3]
OUT = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / 'sdk/python'))
from mesh_kernel import Client, KernelError

BINARY = ROOT / 'target/release/mesh-cli'
records = []

def request(client, data, expect_error=False):
    try:
        result = client.call(data)
        records.append({'request':data, 'ok':True, 'result':result, 'observed_revision':client.revision})
        assert not expect_error, data
        return result
    except KernelError as error:
        records.append({'request':data, 'ok':False, 'response':error.response, 'observed_revision':client.revision})
        assert expect_error, error.response
        return error.response

box = {'command':'apply','request_id':'source','expected_revision':0,'commands':[{'command':'operation','operation':{'kind':'primitive','parameters':{'kind':'box','size':[2,2,2]}},'output_prefix':'box'}]}
top = {'source':{'kind':'query','query':{'kind':'normal','direction':[0,0,1],'min_dot':0.999}},'entity_kind':'face','min_count':1,'max_count':1}
extrude = {'command':'apply_to_target','target':top,'operation':{'kind':'extrude','offset':[0,0,1]},'output_prefix':'raised'}
with Client(BINARY,reference=True) as c:
    request(c,box)
    request(c,{'command':'resolve_target','expected_revision':1,'target':top})
    wrong = dict(top, min_count=2,max_count=2)
    request(c,{'command':'resolve_target','expected_revision':1,'target':wrong},True)
    assert c.revision==1
    prepared=request(c,{'command':'prepare','request_id':'preview','expected_revision':1,'commands':[extrude]})
    token=prepared['token']
    request(c,{'command':'inspect_preview','token':token,'detail_limit':8})
    assert c.revision==1
    request(c,{'command':'select_normal','request_id':'name-top','expected_revision':1,'name':'top','normal':[0,0,1],'min_dot':0.999})
    request(c,{'command':'commit','token':token},True)
    assert c.revision==2
    request(c,{'command':'commit','token':token},True)
    request(c,box)
    assert c.revision==2
    changed=dict(box, expected_revision=2,commands=[{'command':'operation','operation':{'kind':'primitive','parameters':{'kind':'box','size':[3,2,2]}}}])
    request(c,changed,True)
    request(c,{'command':'apply','request_id':'raise','expected_revision':2,'commands':[extrude]})
    state=request(c,{'command':'inspect'})
    assert state['revision']==3
    request(c,{'command':'undo','expected_revision':3})
    request(c,{'command':'redo','expected_revision':4})
    assert c.revision==5

feature_requests=[json.loads(line) for line in (ROOT/'docs/examples/precise-feature-stack.jsonl').read_text().splitlines()]
with Client(BINARY,reference=True) as c:
    for data in feature_requests[:3]: request(c,data)
    assert c.revision==1
    try:
        c.inspect()
        raise AssertionError('ordinary inspect unexpectedly succeeded')
    except KernelError as e:
        records.append({'convenience_method':'Client.inspect()','ok':False,'response':e.response,'observed_revision':c.revision})
    request(c,{'command':'precise_inspect'})
    assert c.revision==1
    before=request(c,{'command':'precise_get_mesh'})
    invalid={'command':'precise_apply','request_id':'invalid-thickness','expected_revision':1,'commands':[{'command':'precise_feature_stack','action':{'action':'edit_shell','name':'shell','thickness':-0.2}}]}
    request(c,invalid,True)
    after=request(c,{'command':'precise_get_mesh'})
    assert before==after
    change={'command':'precise_prepare','request_id':'thicker','expected_revision':1,'commands':[{'command':'precise_feature_stack','action':{'action':'edit_shell','name':'shell','thickness':0.12}}]}
    prepared=request(c,change)
    assert c.revision==1
    request(c,{'command':'precise_commit','token':prepared['token']})
    assert c.revision==2
    request(c,{'command':'precise_save','path':str(OUT/'precise-feature.native.json')})
    request(c,{'command':'precise_undo','expected_revision':2})
    assert c.revision==3
    request(c,change)
    assert c.revision==3
    request(c,{'command':'precise_load','path':str(OUT/'precise-feature.native.json')},True)
    request(c,{'command':'precise_load','expected_revision':3,'path':str(OUT/'precise-feature.native.json')})
    assert c.revision==2
    request(c,{'command':'precise_inspect_features','expected_revision':2})

(OUT/'recovery.stdout.json').write_text(json.dumps(records,indent=2)+'\n')
(OUT/'recovery.summary.json').write_text(json.dumps({'requests':len(records),'expected_rejections':sum(not x['ok'] for x in records),'checks':'ordinary count rejection; private preview; stale token consumed; same-ID replay; changed-ID conflict; fresh-target extrusion; undo/redo; explicit precise call transport; ordinary inspect rejection; invalid precise regeneration atomicity; precise prepare/commit; replay after undo; native reopening','executor':'explicit-reference','passed':True},indent=2)+'\n')
print(json.dumps({'records':len(records),'expected_rejections':sum(not x['ok'] for x in records),'passed':True}))
