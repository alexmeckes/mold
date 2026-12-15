"""Independent two-direction 3-4-5 motion check on an asymmetric six-sided collar."""
import argparse
import json
import math
import sys
import tempfile
from pathlib import Path
sys.path[:0]=[str(Path.cwd()/'sdk/python'),str(Path.cwd()/'scripts')]
from mesh_kernel import Client,KernelError
from review_attribute_quality import assert_polymesh_f32_exact

PROFILE=[(-1.,-.75),(.5,-.75),(1.,-.25),(.75,.75),(-.75,1.),(-1.,.25)]
DX,DZ=3/32,4/32
MAX_MOVE=5/32
COLLAR=DZ+1/32
TOP=1.25
SCALE=.75
N=len(PROFILE)

def part(stationary,completed=False):
    levels=[(-1.,1.,0.),(0.,1.,0.)] if stationary else [(0. if completed else DZ,1.,0. if completed else DX),(COLLAR,1.,DX),(TOP,SCALE,DX)]
    positions=[[scale*x+dx,scale*y,h] for h,scale,dx in levels for x,y in PROFILE]
    faces=[]
    for j in range(len(levels)-1):
        for i in range(N):
            k=(i+1)%N
            faces.append([j*N+i,j*N+k,(j+1)*N+k,(j+1)*N+i])
    faces.append(list(reversed(range(N))) if stationary else list(range((len(levels)-1)*N,len(levels)*N)))
    return dict(positions=positions,faces=faces,coordinate_bound=4,max_rounding_error=0,material=7 if stationary else 19)

def sourceop(p):
    return dict(kind='indexed_surface',parameters=dict(params=p))

def volume():
    area=sum(x*v-u*y for (x,y),(u,v) in zip(PROFILE,PROFILE[1:]+PROFILE[:1]))/2
    return area*(1+COLLAR+(TOP-COLLAR)*(1+SCALE+SCALE*SCALE)/3)

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--candidate',type=Path,required=True)
    p.add_argument('--out',type=Path,required=True)
    p.add_argument('--source-only',action='store_true')
    args=p.parse_args()
    reports={}
    cpu={}
    for reference in [True,False]:
        for reverse_order in [True,False]:
            with Client(args.candidate,reference=reference) as c:
                backend=c.call(dict(command='capabilities'))['backend']
                commands=[]
                for fixed in [False,True] if reverse_order else [True,False]:
                    commands.append(dict(command='operation',operation=sourceop(part(fixed)),output_prefix='duct' if fixed else 'collar'))
                c.apply(commands,request_id='parts')
                get=lambda: c.call(dict(command='get_mesh'))['mesh']
                before=get()
                coords={tuple(v):int(k) for k,v in before['vertices'].items()}
                ends={tuple(sorted(e['vertices'])):int(k) for k,e in before['edges'].items()}
                primary=[coords[(x,y,0.)] for x,y in PROFILE]
                moving=[coords[(x+DX,y,DZ)] for x,y in PROFILE]
                edges=lambda rim:[ends[tuple(sorted((a,b)))] for a,b in zip(rim,rim[1:]+rim[:1])]
                primary_edges,moving_edges=edges(primary),edges(moving)
                report_key=f'{backend}/moving_first={reverse_order}'
                if args.source_only:
                    reports[report_key]=dict(primary_edges=len(primary_edges),moving_edges=len(moving_edges),unchanged_source_vertices=len(coords))
                    continue
                def stitch(bound):
                    params=dict(primary_start=primary[2],moving_start=moving[2],max_displacement=bound)
                    op=dict(kind='stitch_boundary_loops',parameters=dict(primary=primary_edges[::-1],moving=moving_edges[1:]+moving_edges[:1],params=params))
                    return c.apply([dict(command='operation',operation=op,output_prefix='join')],request_id='stitch' if bound==MAX_MOVE else 'too-far')
                revision=c.revision
                try: stitch(math.nextafter(MAX_MOVE,0.))
                except KernelError: pass
                else: raise AssertionError('accepted a bound one binary64 step below exact movement')
                assert c.revision==revision
                assert_polymesh_f32_exact(before,get())
                stitch(MAX_MOVE)
                after=get()
                kept={k:v for k,v in before['vertices'].items() if int(k) not in moving}
                assert after['vertices']==kept and len(kept)==24
                remap=dict(zip(moving,primary))
                assert after['faces'].keys()==before['faces'].keys()
                for fid,old in before['faces'].items():
                    new=dict(old,vertices=[remap.get(v,v) for v in old['vertices']])
                    assert new==after['faces'][fid]
                assert set(map(int,after['edges']))==set(map(int,before['edges']))-set(moving_edges)
                for eid,v in after['edges'].items():
                    old=before['edges'][eid]
                    assert v['vertices']==[remap.get(i,i) for i in old['vertices']]
                    assert {k:x for k,x in v.items() if k!='vertices'}=={k:x for k,x in old.items() if k!='vertices'}
                s=c.inspect()['mesh']
                assert s['euler_characteristic']==2 and s['boundary_edges']==0 and s['components']==1
                assert abs(s['signed_volume']-volume())<1e-12,(s['signed_volume'],volume())
                if reference: cpu[reverse_order]=after
                else: assert_polymesh_f32_exact(after,cpu[reverse_order])
                with tempfile.TemporaryDirectory(dir=args.out.parent) as work:
                    path=Path(work)/'collar.json'
                    c.call(dict(command='save',path=str(path)))
                    with Client(args.candidate,reference=reference) as restored:
                        restored.call(dict(command='load',expected_revision=0,path=str(path)))
                        assert_polymesh_f32_exact(after,restored.call(dict(command='get_mesh'))['mesh'])
                reports[report_key]=dict(max_motion=MAX_MOVE,lateral_motion=DX,axial_motion=DZ,section_vertices=N,
                    vertices=len(kept),faces=len(after['faces']),edges=len(after['edges']),volume=s['signed_volume'],
                    predicted_volume=volume(),preserved_all_standing_vertices=True,ulp_below_rejected=True,native_reopen_exact=True)
    args.out.write_text(json.dumps(reports,indent=2)+'\n')

if __name__=='__main__':main()
