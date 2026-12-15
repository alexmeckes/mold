"""Measure full persistent-session precision edits for an inward shell and placement stack."""
import argparse
import hashlib
import json
import platform
import statistics
import sys
import time
from pathlib import Path
sys.path.insert(0,str(Path.cwd()/'sdk/python'))
from mesh_kernel import Client,KernelError

def sha(b):
    return hashlib.sha256(b).hexdigest()

def value_hash(v):
    return sha(json.dumps(v,sort_keys=True,separators=(',',':')).encode())

def measure(mesh, thickness):
    points=list(mesh['vertices'].values())
    assert len(points)==8 and len(mesh['faces'])==6 and len(mesh['edges'])==12
    bounds=[[min(p[k] for p in points),max(p[k] for p in points)] for k in range(3)]
    assert bounds[:2]==[[15.,17.],[-1.,1.]]
    assert bounds[2][1]==0. and abs(bounds[2][0]+thickness)<2e-8
    assert all(abs(p[2])<2e-8 or abs(p[2]+thickness)<2e-8 for p in points)
    assert all(len(set(face['vertices']))==4 for face in mesh['faces'].values())
    return bounds

def run(args):
    out=args.out
    out.mkdir(parents=True,exist_ok=False)
    bins=[args.baseline.resolve(),args.candidate.resolve()]
    fixture=Path('docs/examples/precise-feature-stack.jsonl')
    seq=[json.loads(s) for s in fixture.read_text().splitlines()]
    seed=out/'source.precise.json'
    with Client(bins[0],reference=True) as c:
        for q in seq[:3]: c.call(q)
        c.call(dict(command='precise_save',path=str(seed.resolve())))
    records={}
    expected={}
    for reference in [True,False]:
        matched={}
        samples=[[],[]]
        physical={}
        for pair in range(args.pairs):
            for index in ([0,1] if pair%2==0 else [1,0]):
                with Client(bins[index],reference=reference) as c:
                    caps=c.call(dict(command='capabilities'))
                    name=caps['backend']
                    c.call(dict(command='precise_begin',expected_revision=0))
                    c.call(dict(command='precise_load',expected_revision=0,path=str(seed.resolve())))
                    measure(c.call(dict(command='precise_get_mesh'))['mesh'],.1)
                    trial=[]
                    for step in range(args.edits):
                        thickness=.12 if step%2==0 else .1
                        controls=dict(action='edit_shell',name='shell',thickness=thickness)
                        request=dict(command='precise_apply',request_id=f'thickness-{step}',expected_revision=step+1,
                                     commands=[dict(command='precise_feature_stack',action=controls)])
                        start=time.perf_counter_ns()
                        receipt=c.call(request)
                        trial.append((time.perf_counter_ns()-start)/1e6)
                        assert matched.setdefault('receipt-'+str(step),value_hash(receipt))==value_hash(receipt)
                        mesh=c.call(dict(command='precise_get_mesh'))['mesh']
                        physical[str(thickness)]=measure(mesh,thickness)
                        signature=value_hash(mesh)
                        assert expected.setdefault(step,signature)==signature
                    samples[index].append(trial)
                    last=c.call(dict(command='precise_inspect_features',expected_revision=1+args.edits))
                    assert matched.setdefault('final_feature_inspection',value_hash(last))==value_hash(last)
                    invalid=dict(command='precise_apply',request_id='invalid-thickness',expected_revision=1+args.edits,
                                 commands=[dict(command='precise_feature_stack',action=dict(action='edit_shell',name='shell',thickness=0.))])
                    try:c.call(invalid)
                    except KernelError as e:
                        assert matched.setdefault('rejected_zero',value_hash(e.response))==value_hash(e.response)
                    else:raise AssertionError('zero thickness accepted')
                    assert value_hash(c.call(dict(command='precise_get_mesh'))['mesh'])==expected[args.edits-1]
                    path=out/'result.precise.json'
                    c.call(dict(command='precise_save',path=str(path.resolve())))
                    digest=sha(path.read_bytes())
                    assert matched.setdefault('final_native',digest)==digest
        records[name]=dict(adapter=caps.get('adapter'),milliseconds=samples,
            first_edit_median_ms=[statistics.median(t[0] for t in lane) for lane in samples],
            subsequent_median_ms=[statistics.median(v for t in lane for v in t[1:]) for lane in samples],
            matched=matched,physical_bounds=physical)
    (out/'summary.json').write_text(json.dumps(dict(scope='Whole precise_apply call via the Python SDK. First edit per restored live process reported separately from repeated edits. Loaded a fixed native with quad shell and placement, checked source before editing, checked each complete published binary64 mesh and independent bounds.',
        platform=platform.platform(),fixture_sha256=sha(fixture.read_bytes()),frozen_seed_sha256=sha(seed.read_bytes()),
        binary_sha256=[sha(b.read_bytes()) for b in bins],pairs=args.pairs,edits_per_process=args.edits,
        executors=records,mesh_sha256_by_edit=expected),indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ['baseline','candidate','out']:p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--pairs',type=int,default=6)
    p.add_argument('--edits',type=int,default=8)
    run(p.parse_args())
