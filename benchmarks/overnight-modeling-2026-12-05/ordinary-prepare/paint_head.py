"""Edit the material on the retained smooth head; time only the full ordinary transaction."""
import argparse
from contextlib import ExitStack
import copy
import hashlib
import json
from pathlib import Path
import statistics
import sys
import time

sys.path.insert(0, 'sdk/python')
sys.path.insert(0, 'scripts')
from mesh_kernel import Client, KernelError
from review_attribute_quality import assert_polymesh_f32_exact

HEAD = Path('artifacts/subdivision-topology-tools/head-final/reference/head-smooth-level-2.native.json')
ROLE = 'head_smooth_2'
COUNT = 1376

def digest(data):
    return hashlib.sha256(data).hexdigest()

def wire(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':')).encode()

def paint(n):
    return [dict(command='apply_to_target',target=dict(source=dict(kind='output',step=ROLE,role='quads'),
                entity_kind='face',min_count=n,max_count=n),operation=dict(kind='set_material',material=71))]

def run(args):
    args.out.mkdir(parents=True,exist_ok=False)
    bins=[args.baseline.resolve(),args.candidate.resolve()]
    src=HEAD.resolve()
    source=json.loads(src.read_bytes())['payload']['content']['mesh']
    expected=copy.deepcopy(source)
    assert len(source['faces'])==COUNT and all(len(f['vertices'])==4 and f['material']!=71 for f in source['faces'].values())
    for face in expected['faces'].values():
        face['material']=71
    report={}
    live_file=(args.out/'sample.native.json').resolve()
    for reference in [True,False]:
        with ExitStack() as stack:
            sessions=[stack.enter_context(Client(binary,reference=reference)) for binary in bins]
            revisions=[0,0]
            samples=[[],[]]
            checks={}
            def match(name,data):
                h=digest(data)
                assert checks.setdefault(name,h)==h,name
            for pair in range(-1,args.pairs):
                for side in ([0,1] if pair%2==0 else [1,0]):
                    c=sessions[side]
                    c.call(dict(command='load',expected_revision=revisions[side],path=str(src),detail='compact'))
                    backend=c.call(dict(command='capabilities'))['backend']
                    previous=c.call(dict(command='get_mesh'))['mesh']
                    assert_polymesh_f32_exact(previous,source)
                    begin=time.perf_counter_ns()
                    result=c.apply(paint(COUNT),request_id='paint-complete-head',detail='compact')
                    elapsed=(time.perf_counter_ns()-begin)/1e6
                    match('receipt',wire(result))
                    revisions[side]=result['receipt']['revision']
                    if pair>=0: samples[side].append(elapsed)
                    after=c.call(dict(command='get_mesh'))['mesh']
                    assert_polymesh_f32_exact(expected,after)
                    match('mesh',wire(after))
                    if pair==-1:
                        replay=c.apply(paint(COUNT),request_id='paint-complete-head',detail='compact')
                        assert replay['receipt']['replayed']
                        match('replay',wire(replay))
                        try: c.apply(paint(COUNT-1),request_id='reject-fewer',detail='compact')
                        except KernelError as e: match('count_reject',str(e).encode())
                        else: raise AssertionError('bad selection count accepted')
                        c.call(dict(command='save_current',path=str(live_file)))
                        match('checkpoint',live_file.read_bytes())
            report[backend]=dict(samples_ms=samples,median_ms=list(map(statistics.median,samples)),matches=checks)
    outcome=dict(scope='Compact ordinary apply on an unchanged 1376-quad head, including backend dispatch and validation. Frozen checkpoint reload, full source and published mesh comparisons outside timing. Every face material changes; all vertices, edge IDs/metadata, corner fields and face definitions otherwise retained.',
                 fixture=HEAD.as_posix(),source_sha256=digest(src.read_bytes()),role=ROLE+'.quads',faces=COUNT,
                 pairs=args.pairs,excluded_warmups=1,release_sha256=[digest(x.read_bytes()) for x in bins],executors=report)
    (args.out/'summary.json').write_text(json.dumps(outcome,indent=2)+'\n')

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    for name in ('baseline','candidate','out'): parser.add_argument('--'+name,type=Path,required=True)
    parser.add_argument('--pairs',type=int,default=7)
    run(parser.parse_args())
