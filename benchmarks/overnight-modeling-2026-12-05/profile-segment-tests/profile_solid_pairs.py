"""Full apply/edit costs and authoritative independent gates on the retained enclosure."""
import argparse
import hashlib
import json
import platform
import statistics
import sys
import time
from pathlib import Path
sys.path[:0] = ['scripts','sdk/python']
from mesh_kernel import Client, KernelError
from verify_precise_profile_solids import feature_command, edit_command, oracle_args, frozen_fixtures, gate

def sha(obj):
    return hashlib.sha256(json.dumps(obj, sort_keys=True, separators=(',',':')).encode()).hexdigest()

def case(binary, kind, reference, out, matched, shared):
    with Client(binary, reference=reference) as c:
        caps = c.call(dict(command='capabilities'))
        c.call(dict(command='precise_begin', expected_revision=0))
        seed = (out/'seed.precise.json').resolve()
        if seed.is_file():
            c.call(dict(command='precise_load', expected_revision=0, path=str(seed)))
        times = []
        proofs = {}
        def match(key, value):
            digest = sha(value)
            assert matched.setdefault(key, digest) == digest, key
        for n, (name, q) in enumerate([('construct',feature_command(kind)),('edit',edit_command(kind,True))]):
            request = dict(command='precise_apply', expected_revision=n, request_id=name, commands=[q])
            t = time.perf_counter_ns()
            receipt = c.call(request)
            times.append((time.perf_counter_ns()-t)/1e6)
            match(name+'_complete_receipt',receipt)
            mesh = c.call(dict(command='precise_get_mesh'))['mesh']
            signature = sha(mesh)
            assert shared.setdefault((kind,n),signature) == signature
            proof = gate(mesh, kind, **oracle_args(kind,changed=bool(n)))
            proofs[name] = {k:proof[k] for k in ('maximum_position_error','signed_volume','expected_signed_volume','absolute_volume_error','components','boundary_edges','euler_characteristic','quality_passed')}
            proofs[name]['complete_mesh_sha256'] = signature
            replay = c.call(request)
            assert replay['receipt']['replayed'] and replay['current_revision']==n+1
            match(name+'_replay',replay)
        bad = edit_command(kind,True)
        p = bad['action']['params']
        if kind=='draft':p['height']=0
        else:p['wall']=-1
        try:
            c.call(dict(command='precise_apply',request_id='invalid',expected_revision=2,commands=[bad]))
        except KernelError as e:match('invalid',e.response)
        else:raise AssertionError('invalid dimensional edit accepted')
        assert sha(c.call(dict(command='precise_get_mesh'))['mesh']) == shared[kind,1]
        path=(out/'latest.precise.json').resolve()
        c.call(dict(command='precise_save',path=str(path)))
        match('native_file_bytes',hashlib.sha256(path.read_bytes()).hexdigest())
        return caps['backend'], times, proofs

def run(a):
    a.out.mkdir(parents=True,exist_ok=False)
    bins=[a.baseline.resolve(),a.candidate.resolve()]
    with Client(bins[0],reference=True) as seed_client:
        seed_client.call(dict(command='precise_begin',expected_revision=0))
        seed_client.call(dict(command='precise_save',path=str((a.out/'seed.precise.json').resolve())))
    report=dict(scope='Retained precise enclosure; full requests exclude fixture loading, follow-up reads and verification. Construction and first parameter edit measured separately.',platform=platform.platform(),pairs=a.pairs,warmups=1,source_manifests=frozen_fixtures(),release_sha256=[hashlib.sha256(p.read_bytes()).hexdigest() for p in bins],executors={})
    shared={}
    for ref in [True,False]:
        for kind in ('draft','hollow-controls'):
            samples=[[],[]]
            matched={}
            for i in range(a.pairs+1):
                for j in ([1,0] if i%2 else [0,1]):
                    backend,values,proof=case(bins[j],kind,ref,a.out,matched,shared)
                    if i:samples[j].append(values)
            report['executors'].setdefault(backend,{})[kind]=dict(milliseconds=samples,median_ms={k:[statistics.median(v[l] for v in lane) for lane in samples] for l,k in enumerate(['construct','edit'])},physical=proof,matched=matched)
    (a.out/'summary.json').write_text(json.dumps(report,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for k in ['baseline','candidate','out']:p.add_argument('--'+k,type=Path,required=True)
    p.add_argument('--pairs',type=int,default=7)
    run(p.parse_args())
