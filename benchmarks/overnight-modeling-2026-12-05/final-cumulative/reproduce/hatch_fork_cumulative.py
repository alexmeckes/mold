"""Compare edit history on the retained 62-module hatch, including physical checks and recovery."""
import argparse,hashlib,json,platform,statistics,subprocess,sys,time
from pathlib import Path
sys.path[:0]=['sdk/python','scripts']
from mesh_kernel import Client
from benchmark_live_shape_edit import physical_checks,INITIAL_SHA256
def digest(b):return hashlib.sha256(b).hexdigest()
def signature(v):return digest(json.dumps(v,sort_keys=True,separators=(',',':'),allow_nan=False).encode())
def rss_bytes(c):
    return int(subprocess.check_output(['ps','-o','rss=','-p',str(c._process.pid)],text=True))*1024
def go(c,fixture,out,checks,n,warmup):
    c.call(dict(command='asset_load',expected_revision=0,path=str(fixture)))
    source=c.call(dict(command='asset_inspect_subassemblies',expected_revision=1))
    physical_checks(source,2.4)
    times=[];resident={};receipt_hashes=[]
    for edit in range(n):
        width=2.7 if edit%2==0 else 2.4
        cmd=dict(command='asset_apply',expected_revision=edit+1,request_id='perf-hatch-'+str(edit),
                 commands=[dict(command='set_asset_parameters',values=dict(width=width))])
        start=time.perf_counter_ns()
        receipt=c.call(cmd)
        times.append((time.perf_counter_ns()-start)/1e6)
        receipt_hashes.append(signature(receipt))
        if edit+1 in [1,8,n]:
            # Collect resident memory at the same point, before geometry readback.
            resident[str(edit+1)]=rss_bytes(c)
            hierarchy=c.call(dict(command='asset_inspect_subassemblies',expected_revision=edit+2))
            physical=physical_checks(hierarchy,width)
            for part in ['wall','clip']:assert hierarchy['part_sources'][part]==source['part_sources'][part]
            for part in ['plate','seal']:
                geometry=c.call(dict(command='asset_get_mesh',part=part))['mesh']
                key=f'mesh-{edit+1}-{part}'
                assert checks.setdefault(key,signature(geometry))==signature(geometry),key
            key='hierarchy-'+str(edit+1)
            assert checks.setdefault(key,signature(hierarchy))==signature(hierarchy),key
            checks[key+'-physical']=physical
    assert checks.setdefault('receipts',receipt_hashes)==receipt_hashes
    # A retained retry after undo must return the historical receipt, keep the
    # earlier mesh current, and leave redo available.
    c.call(dict(command='asset_undo',expected_revision=n+1))
    last_width=2.7 if n%2 else 2.4
    before_retry=c.call(dict(command='asset_get_mesh',part='seal'))['mesh']
    replay=c.call(dict(command='asset_apply',expected_revision=n,request_id='perf-hatch-'+str(n-1),
                       commands=[dict(command='set_asset_parameters',values=dict(width=last_width))]))
    assert 'true' in json.dumps(replay.get('replayed',replay.get('receipt',{}).get('replayed',False)))
    assert c.call(dict(command='asset_get_mesh',part='seal'))['mesh']==before_retry
    c.call(dict(command='asset_redo',expected_revision=n+2))
    if warmup:
        after=c.call(dict(command='asset_inspect_subassemblies',expected_revision=n+3))
        physical_checks(after,last_width)
    return times,resident
def native_control(binary,fixture,out,ref):
    with Client(binary,reference=ref) as c:
        c.call(dict(command='asset_load',expected_revision=0,path=str(fixture)))
        for i,w in enumerate([2.7,2.4]):
            c.call(dict(command='asset_apply',expected_revision=1+i,request_id='native-edit-'+str(i),
                        commands=[dict(command='set_asset_parameters',values=dict(width=w))]))
        c.call(dict(command='asset_undo',expected_revision=3))
        c.call(dict(command='asset_apply',expected_revision=4,request_id='native-branch',
                    commands=[dict(command='set_asset_parameters',values=dict(width=2.6))]))
        path=(out/'hatch-history.asset.native.json').resolve()
        c.call(dict(command='asset_save_compact',path=str(path)))
        before=c.call(dict(command='asset_get_mesh',part='seal'))['mesh']
        with Client(binary,reference=not ref) as other:
            other.call(dict(command='asset_load',expected_revision=0,path=str(path)))
            assert other.call(dict(command='asset_get_mesh',part='seal'))['mesh']==before
            physical_checks(other.call(dict(command='asset_inspect_subassemblies',expected_revision=5)),2.6)
            replay=other.call(dict(command='asset_apply',expected_revision=2,request_id='native-edit-1',
                commands=[dict(command='set_asset_parameters',values=dict(width=2.4))]))
            assert replay.get('replayed',replay.get('receipt',{}).get('replayed',False))
            assert other.call(dict(command='asset_get_mesh',part='seal'))['mesh']==before
        return digest(path.read_bytes())
def compare_checkpoint_files(first, second):
    # Both readers have validated and replayed their own complete files.
    added = set()
    def walk(a, b, path=()):
        if a == b:
            return
        if isinstance(a, dict) and isinstance(b, dict):
            assert a.keys() == b.keys(), path
            for k in a:
                if k == 'checksum' and set(a) in ({'schema','checksum','payload'}, {'format','schema','checksum','payload'}):
                    assert a[k].startswith('fnv1a64:') and b[k].startswith('fnv1a64:'), path
                    continue
                walk(a[k], b[k], path+(k,))
            return
        if path and path[-1] == 'capabilities':
            assert isinstance(a,list) and isinstance(b,list) and b[:len(a)]==a, path
            assert all(isinstance(x,str) for x in b) and len(set(b))==len(b),path
            added.update(b[len(a):]);return
        if isinstance(a,list) and isinstance(b,list):
            assert len(a)==len(b), path
            for i,(x,y) in enumerate(zip(a,b)):
                walk(x,y,path+(i,))
            return
        raise AssertionError(('unexpected native payload difference',path))
    walk(json.loads(first.read_bytes()), json.loads(second.read_bytes()))
    return sorted(added)

def run(a):
    a.out.mkdir(parents=True,exist_ok=False)
    fixture=a.fixture.resolve()
    assert digest(fixture.read_bytes())==INITIAL_SHA256
    bins=[a.baseline.resolve(),a.candidate.resolve()]
    report=dict(fixture_sha256=INITIAL_SHA256,release_sha256=[digest(b.read_bytes()) for b in bins],platform=platform.platform(),
                pairs=a.pairs,edits=a.edits,scope='Decoded public asset_apply after restore and full source hierarchy check; time excludes each readback, replay and recovery. RSS is a live ps sample after the edit, not peak.',executors={})
    for ref in (True,False):
        checks={};samples=[[],[]];resident=[[],[]];native=[]
        for pair in range(a.pairs+1):
            for i in ([0,1] if pair%2==0 else [1,0]):
                with Client(bins[i],reference=ref) as c:
                    backend=c.call(dict(command='capabilities'))['backend']
                    sample,rss=go(c,fixture,a.out,checks,a.edits,pair==0)
                if pair:
                    samples[i].append(sample);resident[i].append(rss)
                else:
                    lane=a.out/('reference' if ref else 'metal')/str(i)
                    lane.mkdir(parents=True)
                    native.append(native_control(bins[i],fixture,lane,ref))
        files=[a.out/('reference' if ref else 'metal')/str(i)/'hatch-history.asset.native.json' for i in range(2)]
        flags=compare_checkpoint_files(*files)
        report['executors'][backend]=dict(per_edit_ms=samples,median_first_ms=[statistics.median(v[0] for v in lane) for lane in samples],
                 median_last_four_ms=[statistics.median(y for v in lane for y in v[-4:]) for lane in samples],
                 live_rss_bytes=resident,median_final_rss_bytes=[statistics.median(v[str(a.edits)] for v in lane) for lane in resident],
                 checks=checks,branched_checkpoint_sha256=native,added_native_capabilities=flags)
    (a.out/'summary.json').write_text(json.dumps(report,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for k in ['baseline','candidate','fixture','out']:p.add_argument('--'+k,type=Path,required=True)
    p.add_argument('--pairs',type=int,default=7);p.add_argument('--edits',type=int,default=16)
    run(p.parse_args())
