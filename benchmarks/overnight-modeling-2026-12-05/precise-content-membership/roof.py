"""Live named selections on a physically checked 960-panel corrugated roof."""
import argparse,hashlib,json,platform,statistics,sys,time
from pathlib import Path
sys.path.insert(0,'sdk/python')
from mesh_kernel import Client,KernelError
def digest(v):return hashlib.sha256(json.dumps(v,separators=(',',':'),sort_keys=True).encode()).hexdigest()
def seed(binary,path):
    xyz=[[i*3/16,(i%2)/4,j/4] for j in range(17) for i in range(61)]
    quads=[[j*61+i,j*61+i+1,(j+1)*61+i+1,(j+1)*61+i] for j in range(16) for i in range(60)]
    obj=path.parent/'roof.obj'
    obj.write_text(''.join('v %s %s %s\n'%tuple(p) for p in xyz)+''.join('f %s\n'%' '.join(str(i+1) for i in q) for q in quads))
    with Client(binary,reference=True) as c:
        c.call(dict(command='import_obj',path=str(obj),expected_revision=0))
        m=c.call(dict(command='get_mesh'))['mesh'];assert len(m['vertices'])==1037 and len(m['faces'])==960
        assert sorted(map(tuple,m['vertices'].values()))==sorted(map(tuple,xyz))
        assert all(len(f['vertices'])==4 for f in m['faces'].values())
        c.call(dict(command='precise_begin',expected_revision=c.revision))
        c.call(dict(command='precise_save',path=str(path)))
    value=json.loads(path.read_bytes())['payload']['content']
    assert all(not value[k] for k in ('outputs','selections'))
    return dict(faces=960,vertices=1037,surface_area=75,initial_named_entities=sum(len(s['entities']) for k in ('outputs','selections') for s in value[k].values()))
def run_once(binary,folder,case,proof):
    with Client(binary,reference=True) as c:
        c.call(dict(command='precise_load',expected_revision=0,path=str(folder/'seed.precise.json')))
        m=c.call(dict(command='precise_get_mesh'))['mesh']
        def domain(key,kind):
            return [dict(kind=kind,id=int(k)) for k in m[key]]
        groups=[domain('vertices','vertex'),domain('faces','face'),domain('edges','edge')]
        if case=='dense_repeated':
            # Two successive complete selections must exercise the legacy index path.
            full=[entity for domain_group in groups for entity in domain_group]
            groups=[full,full,full]
        if case=='sparse': groups=[g[:2] for g in groups]
        if case=='medium': groups=[g[::15] for g in groups]
        checks={};elapsed=[]
        for i,g in enumerate(groups):
            q=dict(command='precise_apply',expected_revision=i,request_id='group-'+str(i),commands=[dict(command='set_selection',name='cohort_'+str(i),selection=dict(entities=g))])
            t=time.perf_counter_ns();resp=c.call(q);elapsed.append((time.perf_counter_ns()-t)/1e6)
            checks[str(i)]=[digest(resp),len(g),digest(g)]
            assert c.call(q)['receipt']['replayed']
        assert c.call(dict(command='precise_get_mesh'))['mesh']==m
        f=folder/'result.precise.json';c.call(dict(command='precise_save',path=str(f)))
        content=json.loads(f.read_bytes())['payload']['content']
        for i,g in enumerate(groups):assert content['selections']['cohort_'+str(i)]['entities']==g
        checks['file']=hashlib.sha256(f.read_bytes()).hexdigest()
        assert proof.setdefault(case,checks)==checks
        return sum(elapsed)
def main(a):
    folder=a.out.resolve();folder.mkdir();bs=[a.baseline.resolve(),a.candidate.resolve()]
    roof=seed(bs[0],folder/'seed.precise.json');checks={};rows={}
    for case in ('sparse','medium','dense','dense_repeated'):
        samples=[[],[]]
        for i in range(a.pairs+1):
            for side in ((0,1) if i%2==0 else (1,0)):
                val=run_once(bs[side],folder,case,checks)
                if i:samples[side].append(val)
        rows[case]=dict(median_ms=list(map(statistics.median,samples)),samples=samples)
    out=dict(scope='Three successive precise_apply requests per trial; checks, replay, and native save outside timing.',executor='explicit-reference',pairs=a.pairs,warmups=1,platform=platform.platform(),roof=roof,release_sha256=[hashlib.sha256(b.read_bytes()).hexdigest() for b in bs],cases=rows,controls=checks)
    (folder/'summary.json').write_text(json.dumps(out,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser()
    for k in ('baseline','candidate','out'):p.add_argument('--'+k,required=True,type=Path)
    p.add_argument('--pairs',default=7,type=int);main(p.parse_args())
