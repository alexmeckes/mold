"""Public CPU and Metal material edits on the same baked source-edge hatch."""
import argparse
import hashlib
import json
import platform
import statistics
import sys
import tempfile
import time
from pathlib import Path

sys.path.insert(0, str(Path.cwd()/'sdk/python'))
from mesh_kernel import Client

def signature(value):
    return hashlib.sha256(json.dumps(value,sort_keys=True,separators=(',',':')).encode()).hexdigest()

def run(args):
    seed=args.native.resolve()
    bins=[args.baseline.resolve(),args.candidate.resolve()]
    records={}
    expected_mesh=None
    for reference in (True, False):
        receipts={}
        times=[[],[]]
        for pair in range(args.pairs+1):
            for index in ([0,1] if pair%2==0 else [1,0]):
                with Client(bins[index],reference=reference) as c:
                    backend=c.call(dict(command='capabilities'))['backend']
                    c.call(dict(command='load',expected_revision=0,path=str(seed)))
                    before=c.call(dict(command='get_mesh'))['mesh']
                    faces=c.call(dict(command='resolve', name='bead.outer_walls'))['references']
                    ids={str(f['entity']['id']) for f in faces}
                    assert len(ids)==512 and len(before['faces'])==513
                    edit=dict(command='apply_to_target',target=dict(source=dict(kind='output',step='bead',role='outer_walls'),
                        entity_kind='face',min_count=512,max_count=512),operation=dict(kind='set_material',material=71),
                        output_prefix='finish')
                    request=dict(command='apply',expected_revision=c.revision,request_id='finish-hatch',commands=[edit],detail='compact')
                    start=time.perf_counter_ns()
                    result=c.call(request)
                    elapsed=(time.perf_counter_ns()-start)/1e6
                    receipt=signature(result)
                    assert receipts.setdefault('receipt',receipt)==receipt
                    mesh=c.call(dict(command='get_mesh'))['mesh']
                    for id in ids: before['faces'][id]['material']=71
                    # The ordinary transaction also advances the allocation cursor.
                    # Compare actual full result including that cursor across executors and binaries.
                    assert mesh["next_id"] >= before["next_id"]
                    before["next_id"] = mesh["next_id"]
                    sha=signature(mesh)
                    assert sha==signature(before)
                    if expected_mesh is None: expected_mesh=sha
                    assert sha==expected_mesh
                    with tempfile.TemporaryDirectory(dir=args.out.parent) as work:
                        out=Path(work)/'committed.json'
                        c.call(dict(command='save',path=str(out)))
                        native=hashlib.sha256(out.read_bytes()).hexdigest()
                        assert receipts.setdefault('native',native)==native
                    if pair: times[index].append(elapsed)
        records[backend]=dict(milliseconds=times,median_ms=[statistics.median(x) for x in times],matched=receipts)
    args.out.write_text(json.dumps(dict(scope='Public material edit on 512 of 513 faces. Encoded request through decoded compact SDK receipt, fresh loaded processes after untimed source inspection and role resolution.',
        platform=platform.platform(),pairs=args.pairs,excluded_warmups=1,executors=records,
        frozen_source_sha256=hashlib.sha256(seed.read_bytes()).hexdigest(),output_mesh_sha256=expected_mesh,
        binary_sha256=[hashlib.sha256(b.read_bytes()).hexdigest() for b in bins]),indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser()
    for name in ['native','baseline','candidate','out']: p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--pairs',type=int,default=8)
    run(p.parse_args())
