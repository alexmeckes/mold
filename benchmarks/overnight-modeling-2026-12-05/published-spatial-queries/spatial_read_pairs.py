"""Paired public ray and nearest-surface queries on unchanged ordinary documents."""
import argparse
import gzip
import hashlib
import json
import math
import platform
import statistics
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, 'sdk/python')
from mesh_kernel import Client, KernelError

FIXTURES = [
    Path('artifacts/agent-workflow/baseline/reference/forearm_housing/continuation.native.json.gz'),
    Path('artifacts/subdivision-topology-tools/head-final/reference/head-smooth-level-2.native.json'),
]

def sha(data):
    return hashlib.sha256(data).hexdigest()

def rss(client):
    text = subprocess.check_output(['ps','-o','rss=','-p',str(client._process.pid)], text=True)
    return int(text) * 1024

def queries(mesh):
    vertices = list(mesh['vertices'].values())
    low, high = zip(*[(min(v[k] for v in vertices), max(v[k] for v in vertices)) for k in range(3)])
    span = max(b-a for a,b in zip(low,high))
    # Directly above a vertex of maximum height, the nearest point is that vertex.
    highest = max(vertices, key=lambda v:v[2])
    first = dict(command='nearest', point=[highest[0],highest[1],highest[2]+span])
    batch = []
    for i in range(16):
        x = low[0]+(high[0]-low[0])*(.13+.26*(i%4))
        y = low[1]+(high[1]-low[1])*(.11+.27*(i//4))
        batch.append(dict(command='ray_cast',origin=[x,y,high[2]+span],direction=[0,0,-1]))
        batch.append(dict(command='nearest',point=[x,y,high[2]+span/4]))
    batch.append(dict(command='ray_cast',origin=[high[0]+span, high[1]+span, high[2]+span],direction=[0,0,-1]))
    return highest, first, batch

def measurement(mesh):
    # Beyond each axis extremum, the nearest point is the known extremal
    # vertex if the other two coordinates coincide. Miss rays point farther away.
    vertices = list(mesh['vertices'].values())
    span = max(max(v[k] for v in vertices)-min(v[k] for v in vertices) for k in range(3))
    samples = {}
    for i in range(16):
        k = i % 3
        sign = 1 if i%2 else -1
        vertex = max(vertices,key=lambda v: sign*v[k])
        distance = (.5+i/8)*span
        point = list(vertex)
        point[k] += sign*distance
        direction = [0.,0.,0.]
        direction[k] = sign
        # JSON decimal source vertices decode to binary32; use an explicit
        # tolerance in model units, fixed from the fixture scale alone.
        tolerance = 2e-6*max(1.,span)
        samples[f'landmark_{i}'] = dict(kind='nearest',point=point,
                distance=dict(min=distance-tolerance,max=distance+tolerance))
        samples[f'clear_{i}'] = dict(kind='ray',origin=point,direction=direction,hit=False)
    return dict(samples=samples)

def measure(binary, fixture, checks):
    with Client(binary, reference=True) as c:
        c.call(dict(command='load',expected_revision=0,path=str(fixture),detail='compact'))
        mesh = c.call(dict(command='get_mesh'))['mesh']
        high, first, batch = queries(mesh)
        before = rss(c)
        start = time.perf_counter_ns()
        cold = c.call(first)
        cold_ms = (time.perf_counter_ns()-start)/1e6
        after = rss(c)
        hit = cold['hit']
        # JSON mesh coordinates are stored binary32 and decoded surface points are f64.
        assert max(abs(a-b) for a,b in zip(hit['point'],high)) < 2e-6*max(1,abs(high[2]))
        assert str(hit['face']) in mesh['faces'] and hit['approximate']
        start = time.perf_counter_ns()
        responses = [c.call(q) for q in batch]
        warm_ms = (time.perf_counter_ns()-start)/1e6
        rays = [r['hit'] for r,q in zip(responses,batch) if q['command']=='ray_cast']
        assert any(h is not None for h in rays) and rays[-1] is None
        for q,r in zip(batch,responses):
            h = r['hit']
            if h is None:
                assert q['command']=='ray_cast'
                continue
            assert str(h['face']) in mesh['faces'] and math.isfinite(h['distance']) and h['distance']>=0
            expected = math.dist(q.get('origin', q.get('point')),h['point'])
            assert math.isclose(h['distance'],expected,rel_tol=2e-12,abs_tol=1e-11)
        authored = measurement(mesh)
        request = dict(command='measure_geometry',expected_document_id=cold['document_id'],
                       expected_revision=cold['revision'],specification=authored,metres_per_model_unit=1.,
                       sample_order=list(authored['samples']))
        start = time.perf_counter_ns()
        measured = c.call(request)
        gate_ms = (time.perf_counter_ns()-start)/1e6
        checks['native_measurement_samples'] = len(authored['samples'])
        checks['native_measurement_policy_sha256'] = sha(json.dumps(authored,sort_keys=True).encode())
        data = json.dumps([cold,responses,measured],sort_keys=True,separators=(',',':')).encode()
        fingerprint = sha(data)
        assert checks.setdefault('response_sha256',fingerprint)==fingerprint
        checks.update(queries_per_batch=len(batch),rays_hit=sum(h is not None for h in rays),
                      faces=len(mesh['faces']),vertices=len(mesh['vertices']))
        return dict(cold_ms=cold_ms,batch_ms=warm_ms,measure_geometry_ms=gate_ms,before_rss_bytes=before,after_rss_bytes=after)

def run(a):
    a.out.mkdir(parents=True,exist_ok=False)
    bins = [a.baseline.resolve(),a.candidate.resolve()]
    report = dict(platform=platform.platform(),executor='ordinary reference session; spatial reads execute on CPU',
                  pairs=a.pairs,excluded_warmups=1,binary_sha256=[sha(p.read_bytes()) for p in bins], fixtures={})
    for original in FIXTURES:
        raw = original.read_bytes()
        if original.suffix=='.gz':
            f = (a.out/'forearm.native.json').resolve()
            f.write_bytes(gzip.decompress(raw))
        else:
            f = original.resolve()
        samples = [[],[]]
        checks = {}
        for pair in range(a.pairs+1):
            for i in ([0,1] if pair%2==0 else [1,0]):
                measurement = measure(bins[i], f, checks)
                if pair:samples[i].append(measurement)
        medians = {k:[statistics.median(s[k] for s in lane) for lane in samples] for k in samples[0][0]}
        report['fixtures'][str(original)] = dict(sha256=sha(raw),checks=checks,samples=samples,medians=medians)
    (a.out/'summary.json').write_text(json.dumps(report,indent=2)+'\n')

if __name__=='__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ['baseline','candidate','out']:parser.add_argument('--'+name,type=Path,required=True)
    parser.add_argument('--pairs', type=int, default=7)
    run(parser.parse_args())
