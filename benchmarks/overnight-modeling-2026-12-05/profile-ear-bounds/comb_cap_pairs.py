"""Twelve castellations on a closed housing fin with independently known cap area 18."""
import argparse, hashlib, json, platform, statistics, sys, time
from fractions import Fraction as F
from pathlib import Path
sys.path.insert(0, 'sdk/python')
from mesh_kernel import Client, KernelError

OUTER=[[0,0],[12,0],[12,2]]
for i in reversed(range(12)):
    OUTER.extend([[i+.75,2],[i+.75,1],[i+.25,1],[i+.25,2]])
OUTER.append([0,2])
CENTERS=[]
BORE=[]
def profile():
    return dict(outer=OUTER,holes=[],material=7,uv1=True)
def h(v):
    return hashlib.sha256(json.dumps(v,sort_keys=True,separators=(',',':')).encode()).hexdigest()
def area(r):
    return abs(sum(F(a[0])*F(b[1])-F(a[1])*F(b[0]) for a,b in zip(r, r[1:]+r[:1]))/2)
def orient(a,b,p):
    return (b[0]-a[0])*(p[1]-a[1])-(b[1]-a[1])*(p[0]-a[0])
def physical(mesh,z):
    points={int(k):[F(x) for x in v] for k,v in mesh['vertices'].items()}
    caps={F(0):[],F(z):[]}
    expected=F(18)
    assert area(OUTER)==expected
    assert len(points)==104
    assert set(map(tuple,points.values()))=={(F(x),F(y),F(k)) for x,y in OUTER for k in (0,z)}
    assert set(mesh['game_attributes']['uv1'])==set(mesh['faces'])
    side=0
    for face in mesh['faces'].values():
        ring=[points[i] for i in face['vertices']]
        assert face['material']==7
        if len(ring)==3:
            assert len({p[2] for p in ring})==1
            caps[ring[0][2]].append(ring)
        else:
            assert len(ring)==4 and {p[2] for p in ring}=={0,z}
            side+=1
    assert side==len(points)//2
    for height,triangles in caps.items():
        assert sum(area(tri) for tri in triangles)==expected
        assert len(triangles)==side+2*len(CENTERS)-2
        for p,filled in [((i+.5,1.5),False) for i in range(12)]+[((i+.125,1.5),True) for i in range(12)]+[((6,.5),True)]:
            p=list(map(F,p))
            def contains(t):
                sides=[orient(a,b,p) for a,b in zip(t,t[1:]+t[:1])]
                return min(sides)>=0 or max(sides)<=0
            assert any(contains(t) for t in triangles)==filled,(height,p,filled)
        assert all((orient(*r)>0)==(height==z) for r in triangles)
    return dict(vertices=len(points),walls=side,triangles_per_cap=len(caps[F(0)]),area=str(expected),volume=str(expected*F(z)),open_notches=12,cap_occupancy_samples_per_end=25,complete_mesh_sha256=h(mesh))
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
            if sweep:
                controls=dict(path=[[0,0,0],[0,0,z]],up=[0,1,0],cap_ends=True)
                operation=dict(operation='profile_sweep',source=profile(),params=controls)
                edit='edit_profile_sweep'
            else:
                controls=params(z)
                operation=dict(operation='profile_solid',profile=profile(),params=controls)
                edit='edit_profile_solid'
            if i==0:action=dict(action='define',features=[dict(name='comb',operation=operation)])
            else:action=dict(action=edit,name='comb',params=controls)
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
    report=dict(scope='Complete precise feature definition and first edit. Checks, reads, save and replay outside sample.',pairs=a.pairs,warmups=1,platform=platform.platform(),binary_sha256=[hashlib.sha256(p.read_bytes()).hexdigest() for p in bins],authored_profile=profile(),operation="precise_profile_sweep" if a.sweep else "precise_profile_solid",executors={})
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
