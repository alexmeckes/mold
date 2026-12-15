"""Measure native precise load/save on a hollow solid, a shell history and an abandoned branch."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import statistics
import struct
import sys
import time
sys.path[:0] = ['sdk/python','scripts']
from review_attribute_quality import assert_polymesh_f32_exact
from mesh_kernel import Client

def shell_edit(name,revision,width):
    return dict(command='precise_apply',request_id=name,expected_revision=revision,commands=[
        dict(command='precise_feature_stack',action=dict(action='edit_shell',name='shell',thickness=width))])

def signature(v):
    return hashlib.sha256(json.dumps(v,sort_keys=True,separators=(',',':')).encode()).hexdigest()

def build_branch(binary,prior,dest):
    with Client(binary,reference=True) as c:
        c.call(dict(command='precise_begin',expected_revision=0))
        c.call(dict(command='precise_load',expected_revision=0,path=str(prior.resolve())))
        state=json.loads(prior.read_bytes())['payload']
        rev=state['revision']
        for i in range(3):
            c.call(dict(command='precise_undo',expected_revision=rev));rev+=1
        c.call(shell_edit('branched',rev,.15))
        c.call(dict(command='precise_save',path=str(dest.resolve())))
    saved=json.loads(dest.read_bytes())['payload']
    assert len(saved['requests'])==len(saved['history'])+3

def run(args):
    bins=[args.baseline.resolve(),args.candidate.resolve()]
    args.out.mkdir(parents=True,exist_ok=False)
    fixtures=[]
    if not args.only_archives:
        branch=args.out/'branched.precise.json';build_branch(bins[0],args.shell,branch)
        fixtures.extend([('hollow',args.hollow),('shell',args.shell),('branched',branch)])
    archives={}
    for archive in args.archive:
        label=archive.name.removesuffix('.precise.json.gz')
        fixture=args.out/(label+'.historical.precise.json')
        fixture.write_bytes(gzip.decompress(archive.read_bytes()))
        fixtures.append((label,fixture))
        archives[label]=archive
    records={}
    for label,fixture in fixtures:
        src=fixture.resolve();raw=src.read_bytes();native=json.loads(raw)['payload'];revisions=native['revision']
        samples={which:[[],[]] for which in ('load','save')};expected=None;canonical_hash=None
        for run in range(args.pairs+1):
            for side in ([0,1] if run%2==0 else [1,0]):
                with Client(bins[side],reference=True) as c:
                    c.call(dict(command='precise_begin',expected_revision=0))
                    start=time.perf_counter_ns()
                    loaded=c.call(dict(command='precise_load',expected_revision=0,path=str(src)))
                    load_ms=(time.perf_counter_ns()-start)/1e6
                    mesh=c.call(dict(command='precise_get_mesh'))['mesh']
                    archived=native['content']['mesh']
                    assert_polymesh_f32_exact(archived,mesh)
                    for vertex,coords in archived['vertices'].items():
                        assert struct.pack('>3d',*coords)==struct.pack('>3d',*mesh['vertices'][vertex])
                    saved=args.out/'roundtrip.precise.json'
                    start=time.perf_counter_ns()
                    c.call(dict(command='precise_save',path=str(saved.resolve())))
                    save_ms=(time.perf_counter_ns()-start)/1e6
                    stored=saved.read_bytes()
                    if label not in archives:
                        assert raw==stored
                    if canonical_hash is None:
                        canonical_hash=hashlib.sha256(stored).hexdigest()
                        if label in archives:
                            # The old writer can omit newly explicit default fields. Every
                            # authored field must still occur unchanged in the current writer.
                            def preserves(old,new):
                                if isinstance(old,dict):
                                    return isinstance(new,dict) and all(k in new and preserves(v,new[k]) for k,v in old.items())
                                if isinstance(old,list):
                                    return isinstance(new,list) and len(old)==len(new) and all(preserves(v,w) for v,w in zip(old,new))
                                return old==new
                            assert preserves(native,json.loads(stored)['payload'])
                    assert hashlib.sha256(stored).hexdigest()==canonical_hash
                    # Replaying a retained request returns a receipt and leaves the current mesh intact,
                    # even when its historical effects were abandoned.
                    request_id=(next((k for k in native['requests'] if k not in {e['receipt']['request_id'] for e in native['history']}),None)
                                or native['history'][0]['receipt']['request_id'])
                    entry=native['requests'][request_id]
                    replay=c.call(dict(command='precise_apply',request_id=request_id,expected_revision=revisions,commands=entry['commands']))
                    assert replay['receipt']['replayed'] and replay['receipt']['revision']==entry['receipt']['revision']
                    assert c.call(dict(command='precise_get_mesh'))['mesh']==mesh
                    controls=signature([loaded,mesh,replay])
                    if expected is None:expected=controls
                    assert controls==expected
                if run:
                    samples['load'][side].append(load_ms);samples['save'][side].append(save_ms)
        records[label]=dict(fixture_sha256=hashlib.sha256(raw).hexdigest(),fixture_bytes=len(raw),
                            writer_sha256=canonical_hash,retained_archive=str(archives[label]) if label in archives else None,
                            history_entries=len(native['history']),retained_requests=len(native['requests']),
                            physical_faces=len(native['content']['mesh']['faces']),control_sha256=expected,
                            samples_ms=samples,median_ms={k:[statistics.median(v) for v in pair] for k,pair in samples.items()})
    (args.out/'summary.json').write_text(json.dumps(dict(executor='explicit-reference',warmup_pairs=1,pairs=args.pairs,
        release_sha256=[hashlib.sha256(p.read_bytes()).hexdigest() for p in bins],cases=records),indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for key in ('baseline','candidate','out'):
        p.add_argument('--'+key,type=Path,required=True)
    for key in ('hollow','shell'):
        p.add_argument('--'+key,type=Path)
    p.add_argument('--archive',action='append',type=Path,default=[])
    p.add_argument('--only-archives',action='store_true')
    p.add_argument('--pairs',type=int,default=7)
    args=p.parse_args()
    if not args.only_archives and (args.hollow is None or args.shell is None):
        p.error('--hollow and --shell are required unless --only-archives is set')
    run(args)
