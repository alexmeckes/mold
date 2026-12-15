"""Time the retained hollow-enclosure edit on identical binary64 sources and grade its solid."""
import argparse
import collections
import gzip
import hashlib
import json
import math
import platform
import statistics
import subprocess
import time
from pathlib import Path

FIXTURE = Path('artifacts/precise-profile-solids/workflow/reference/hollow-controls')
def digest(x): return hashlib.sha256(x).hexdigest()
def encoded(x): return json.dumps(x,sort_keys=True,separators=(',',':')).encode()

def volume(mesh):
    points=mesh['vertices']
    uses=collections.Counter()
    products=[]
    for face in mesh['faces'].values():
        ring=face['vertices']
        uses.update(zip(ring,ring[1:]+ring[:1]))
        diagonal=face.get('quad_diagonal')
        if len(ring)==3: triangles=[(0,1,2)]
        elif diagonal=='zero_two': triangles=[(0,1,2),(0,2,3)]
        else:
            assert diagonal=='one_three'
            triangles=[(1,2,3),(1,3,0)]
        for triangle in triangles:
            a,b,c=(points[str(ring[i])] for i in triangle)
            products.append(sum(a[i]*(b[(i+1)%3]*c[(i+2)%3]-b[(i+2)%3]*c[(i+1)%3]) for i in range(3))/6)
    assert all(n==uses[(j,i)]==1 for (i,j),n in uses.items())
    assert len(products)==160 and len(mesh['vertices'])==80 and len(mesh['edges'])==170 and len(mesh['faces'])==90
    return math.fsum(products)

def run(args):
    bins=[args.baseline.resolve(),args.candidate.resolve()]
    out=args.out
    out.mkdir(parents=True,exist_ok=False)
    source=out/'source.precise.json'
    source.write_bytes(gzip.decompress((FIXTURE/'changed-discard.precise.json.gz').read_bytes()))
    seq=json.loads((FIXTURE/'paired-request-sequence.json').read_text())
    edit=seq[34]
    failure=seq[41]
    assert edit['command']=='precise_apply' and edit['request_id']=='changed'
    assert failure['request_id']=='invalid-precise_apply-0'
    expected={stage:json.loads((FIXTURE/stage/'mesh.json').read_text()) for stage in ['baseline','changed']}
    expected_volumes=[volume(expected[n]) for n in ['baseline','changed']]
    assert all(abs(x-y)<1e-12 for x,y in zip(expected_volumes,[134.84375,171.6875]))
    matched={}
    times=[[],[]]
    def compare(key,raw):
        sha=digest(raw)
        assert matched.setdefault(key,sha)==sha,key
    for pair in range(args.pairs+1):
        for label in ([0,1] if pair%2==0 else [1,0]):
            with subprocess.Popen([str(bins[label]),'run','--reference'],stdin=subprocess.PIPE,stdout=subprocess.PIPE) as proc:
                def call(q,ok=True):
                    wire=encoded(q)+b'\n'
                    start=time.perf_counter_ns()
                    proc.stdin.write(wire);proc.stdin.flush()
                    raw=proc.stdout.readline()
                    response=json.loads(raw)
                    ms=(time.perf_counter_ns()-start)/1e6
                    assert response['ok']==ok,response
                    return response.get('result',response),ms,raw
                try:
                    call(seq[5])
                    _,_,raw=call(dict(command='precise_load',expected_revision=0,path=str(source.resolve())))
                    compare('source_load',raw)
                    s,_,raw=call(dict(command='precise_get_mesh'))
                    assert encoded(s['mesh'])==encoded(expected['baseline'])
                    compare('source_mesh',raw)
                    _,ms,raw=call(edit)
                    compare('edit_receipt',raw)
                    if pair: times[label].append(ms)
                    v,_,raw=call(dict(command='precise_get_mesh'))
                    assert encoded(v['mesh'])==encoded(expected['changed'])
                    assert abs(volume(v['mesh'])-171.6875)<1e-12
                    compare('changed_mesh',raw)
                    _,_,raw=call(dict(command='precise_inspect_features',expected_revision=2))
                    compare('features',raw)
                    _,_,raw=call(failure,ok=False)
                    compare('invalid_solid_rejection',raw)
                    _,_,raw=call(dict(command='precise_get_mesh'))
                    compare('changed_mesh',raw)
                    path=out/'committed.precise.json'
                    call(dict(command='precise_save',path=str(path.resolve())))
                    compare('saved_native',path.read_bytes())
                finally:
                    proc.stdin.close()
                assert proc.wait(timeout=20)==0
    report=dict(scope='CPU reference precise edit, full JSONL request through parsed receipt. Fresh processes loaded from the archived discarded-preview state and inspected before the edit.',
                source_sha256=digest(source.read_bytes()),fixture=str(FIXTURE),platform=platform.platform(),
                binary_sha256=[digest(b.read_bytes()) for b in bins],excluded_warmup_pairs=1,measured_pairs=args.pairs,
                milliseconds=times,median_ms=[statistics.median(s) for s in times],signed_volumes=expected_volumes,
                physical_triangles=160,closed_directed_incidence=True,matched_sha256=matched)
    (out/'summary.json').write_text(json.dumps(report,indent=2)+'\n')

if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ['baseline','candidate','out']:p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--pairs',type=int,default=5)
    run(p.parse_args())
