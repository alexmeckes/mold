"""Measure one real authored-target surface edit with unchanged source, precision and recovery."""
import argparse
import hashlib
import json
import platform
import statistics
import sys
import time
from pathlib import Path
sys.path[:0]=[str(Path.cwd()/'sdk/python'),str(Path.cwd()/'benchmarks/overnight-modeling-2026-12-05')]
from mesh_kernel import Client
from measure_hatch_bead import measure
def digest(x): return hashlib.sha256(x).hexdigest()
def value_hash(x): return digest(json.dumps(x,sort_keys=True,separators=(',',':')).encode())

def run(args):
    out=args.out
    out.mkdir(parents=True,exist_ok=False)
    bins=[args.baseline.resolve(),args.candidate.resolve()]
    program_path=Path('docs/examples/edge-path-sweep/program.json')
    program=json.loads(program_path.read_text())
    src=out/'source.native.json'
    with Client(bins[0],reference=True) as c:
        c.apply([dict(command='define_program',program=program)],request_id='hatch')
        _,initial=measure(c,2.4,.04)
        c.call(dict(command='save_current',path=str(src.resolve())))
    records={}
    geom=None
    for reference in [True,False]:
        matched={}
        samples=[[],[]]
        for pair in range(args.pairs+1):
            for label in ([0,1] if pair%2==0 else [1,0]):
                with Client(bins[label],reference=reference) as c:
                    backend=c.call(dict(command='capabilities'))['backend']
                    c.call(dict(command='load',expected_revision=0,path=str(src.resolve())))
                    c.call(dict(command='get_mesh'))
                    request=dict(command='apply',detail='compact',expected_revision=c.revision,request_id='resize-and-thicken',
                                 commands=[dict(command='set_parameters',values=dict(width=2.7,bead_radius=.05))])
                    start=time.perf_counter_ns()
                    result=c.call(request)
                    elapsed=(time.perf_counter_ns()-start)/1e6
                    if pair: samples[label].append(elapsed)
                    sha=value_hash(result)
                    assert matched.setdefault('receipt',sha)==sha
                    m,row=measure(c,2.7,.05)
                    sha=value_hash(m)
                    if geom is None:geom=sha
                    assert geom==sha
                    replay=c.call(request)
                    assert replay['receipt']['replayed']
                    path=out/'edited.native.json'
                    c.call(dict(command='save',path=str(path.resolve())))
                    sha=digest(path.read_bytes())
                    assert matched.setdefault('native',sha)==sha
        records[backend]=dict(milliseconds=samples,median_ms=[statistics.median(x) for x in samples],matched=matched,physical=row)
    (out/'summary.json').write_text(json.dumps(dict(scope='SDK request through decoded compact receipt on a source-edge hatch. One fresh fixed source, untimed source mesh inspection, independent corner/radius and replay graders after timing.',
        platform=platform.platform(),fixture_sha256=digest(program_path.read_bytes()),source_sha256=digest(src.read_bytes()),
        binary_sha256=[digest(b.read_bytes()) for b in bins],excluded_warmup_pairs=1,pairs=args.pairs,
        edited_mesh_sha256=geom,initial=initial,executors=records),indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ['baseline','candidate','out']:p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--pairs',type=int,default=5)
    run(p.parse_args())
