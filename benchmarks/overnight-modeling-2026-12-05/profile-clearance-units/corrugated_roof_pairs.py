"""Corrugated game roofing with 60 physical sheet facets and independently known sloping surface area."""
import argparse, hashlib, json, platform, statistics, sys, time
from fractions import Fraction as F
from pathlib import Path
sys.path.insert(0, 'sdk/python')
from mesh_kernel import Client, KernelError

def profile():
    return dict(points=[[i*3/16, (i%2)/4] for i in range(61)],material=7,uv1=True)
def h(v):
    return hashlib.sha256(json.dumps(v,sort_keys=True,separators=(',',':')).encode()).hexdigest()
def physical(mesh,z):
    expected={(F(x),F(y),F(level)) for x,y in profile()['points'] for level in (0,z)}
    points={k:tuple(map(F,v)) for k,v in mesh['vertices'].items()}
    assert set(points.values())==expected,(list(set(points.values())-expected)[:2],list(expected-set(points.values()))[:2])
    assert len(mesh['faces'])==60 and len(mesh['edges'])==181
    uses={};total=F(0)
    for face in mesh['faces'].values():
        ring=[points[str(v)] for v in face['vertices']]
        assert len(ring)==4 and face['material']==7
        low,high=sorted({p[0] for p in ring})
        across=sorted({p[1] for p in ring})
        assert high-low==F(3,16) and across==[0,F(1,4)] and {p[2] for p in ring}=={0,z}
        total+=F(5,16)*F(z)
        for a,b in zip(ring,ring[1:]+ring[:1]):
            key=tuple(sorted([a,b]));uses[key]=uses.get(key,0)+1
    assert sum(n==1 for n in uses.values())==122 and max(uses.values())==2
    assert len(mesh['game_attributes']['uv1'])==60 and total==60*F(5,16)*F(z)
    return dict(points=122,facets=60,boundary_edges=122,sheet_area=str(total),mesh_sha256=h(mesh))
def run_case(binary,ref,folder,matches,shared,sweep=False):
    with Client(binary,reference=ref) as c:
        caps=c.call(dict(command='capabilities'))
        c.call(dict(command='precise_begin',expected_revision=0))
        seed = (folder/'seed.precise.json').resolve()
        if seed.is_file():
            c.call(dict(command='precise_load', expected_revision=0, path=str(seed)))
        params=lambda z:dict(kind='draft',height=z,top_offset=0)
        trials=[];proofs={}
        def match(k,x):
            val=h(x); assert matches.setdefault(k,val)==val,k
        for i,z in enumerate((1.25,1.75)):
            controls=dict(path=[[0,0,0],[0,0,z]],up=[0,1,0])
            operation=dict(operation='open_sweep',source=profile(),params=controls)
            edit='edit_open_sweep'
            if i==0:action=dict(action='define',features=[dict(name='roof',operation=operation)])
            else:action=dict(action=edit,name='roof',params=controls)
            q=dict(command='precise_apply',expected_revision=i,request_id='stage-'+str(i),commands=[dict(command='precise_feature_stack',action=action)])
            t=time.perf_counter_ns();resp=c.call(q);trials.append((time.perf_counter_ns()-t)/1e6)
            match('receipt_'+str(i),resp)
            m=c.call(dict(command='precise_get_mesh'))['mesh']
            proof=physical(m,z)
            assert shared.setdefault(i,proof)==proof
            proofs[str(z)]=proof
            again=c.call(q);assert again['receipt']['replayed']
            match('replay_'+str(i),again)
        path=(folder/'result.precise.json').resolve()
        c.call(dict(command='precise_save',path=str(path)))
        match('native_sha256',hashlib.sha256(path.read_bytes()).hexdigest())
        return caps['backend'],proofs,trials
def run(a):
    a.out.mkdir(parents=True,exist_ok=False)
    bins=[a.baseline.resolve(),a.candidate.resolve()]
    with Client(bins[0],reference=True) as seed_client:
        seed_client.call(dict(command='precise_begin',expected_revision=0))
        seed_client.call(dict(command='precise_save',path=str((a.out/'seed.precise.json').resolve())))
    report=dict(scope='Complete precise feature definition and first edit. Checks, reads, save and replay outside sample.',pairs=a.pairs,warmups=1,platform=platform.platform(),binary_sha256=[hashlib.sha256(p.read_bytes()).hexdigest() for p in bins],authored_profile=profile(),operation="precise_open_sweep",executors={})
    shared={}
    for ref in (True,False):
        matches={};samples=[[],[]]
        for n in range(a.pairs+1):
            for j in ([1,0] if n%2 else [0,1]):
                backend,proofs,times=run_case(bins[j],ref,a.out,matches,shared,a.sweep)
                if n:samples[j].append(times)
        report['executors'][backend]=dict(physical=proofs,checks=matches,milliseconds=samples,median_ms={k:[statistics.median(x[i] for x in lane) for lane in samples] for i,k in enumerate(('construct','edit'))})
    (a.out/'summary.json').write_text(json.dumps(report,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for k in ('baseline','candidate','out'):p.add_argument('--'+k,type=Path,required=True)
    p.add_argument('--pairs',type=int,default=7)
    p.add_argument('--sweep',action='store_true')
    run(p.parse_args())
