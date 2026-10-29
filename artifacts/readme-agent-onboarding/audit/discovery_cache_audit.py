import hashlib
import json
import pathlib
import sys
ROOT = pathlib.Path(__file__).resolve().parents[3]
sys.path.insert(0,str(ROOT/'sdk/python'))
from mesh_kernel import Client, KernelError
out=pathlib.Path(__file__).resolve().parent
phase=sys.argv[1]
records={'phase':phase,'client_sha256':hashlib.sha256((ROOT/'sdk/python/mesh_kernel.py').read_bytes()).hexdigest()}
with Client(ROOT/'target/release/mesh-cli',reference=True) as client:
    ordinary=client.describe_operation('subdivide')
    client.describe_operation('extrude')
    client.apply([{'command':'operation','operation':{'kind':'primitive','parameters':{'kind':'box','size':[2,2,2]}}}])
    entered=client.call({'command':'precise_begin','expected_revision':1})
    cached=client.describe_operation('subdivide')
    actual=client.call({'command':'describe_operation','operation':'subdivide'})
    records.update(ordinary_subdivide=ordinary,entered=entered,client_subdivide=cached,runtime_subdivide=actual,subdivide_matches_runtime=cached==actual)
    try:
        value=client.describe_operation('extrude')
        records['client_extrude']={'ok':True,'result':value}
    except KernelError as error:
        records['client_extrude']={'ok':False,'response':error.response}
    try:
        value=client.call({'command':'describe_operation','operation':'extrude'})
        records['runtime_extrude']={'ok':True,'result':value}
    except KernelError as error:
        records['runtime_extrude']={'ok':False,'response':error.response}
    if phase == 'after':
        checkpoint=out/'discovery-cache.native.json'
        client.call({'command':'precise_save','path':str(checkpoint)})
        records['cache_before_load']=sorted(client._descriptions)
        records['load']=client.call({'command':'precise_load','expected_revision':0,'path':str(checkpoint)})
        records['cache_after_load']=sorted(client._descriptions)
        assert not client._descriptions
        records['load_subdivide_matches_runtime']=client.describe_operation('subdivide')==client.call({'command':'describe_operation','operation':'subdivide'})
        assert records['load_subdivide_matches_runtime']
(out/f'discovery-cache-{phase}.json').write_text(json.dumps(records,indent=2)+'\n')
print(json.dumps({'phase':phase,'subdivide_matches_runtime':records['subdivide_matches_runtime'],'client_extrude_ok':records['client_extrude']['ok'],'runtime_extrude_ok':records['runtime_extrude']['ok']}))
