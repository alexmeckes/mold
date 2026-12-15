"""Check a tilted trim on one selected octagonal port housing, with a protected second solid."""
import argparse
import json
import math
import sys
import tempfile
from fractions import Fraction as F
from pathlib import Path
sys.path[:0]=[str(Path.cwd()/'sdk/python'),str(Path.cwd()/'scripts')]
from mesh_kernel import Client, KernelError
from review_attribute_quality import assert_polymesh_f32_exact

RIM=[(2,.75),(1.5,1.25),(-1.25,1.25),(-2.,.625),(-2.,-.75),(-1.5,-1.25),(1.25,-1.25),(2.,-.625)]
BORE=[(x/4+.25,y/2-.125) for x,y in RIM]
H=2.5
B=1.125
SX=.25
SY=-.125

def moments(loop):
    p=[(F(x),F(y)) for x,y in loop]
    area=mx=my=F(0)
    for (x,y),(u,v) in zip(p,p[1:]+p[:1]):
        cross=x*v-u*y
        area+=cross/2
        mx+=(x+u)*cross/6
        my+=(y+v)*cross/6
    return area,mx,my

def target(step,n):
    return dict(source=dict(kind='output',step=step,role='faces'),entity_kind='face',min_count=n,max_count=n)

def surface(positions,faces,material):
    return dict(kind='indexed_surface',params=dict(positions=positions,faces=faces,material=material,coordinate_bound=16,max_rounding_error=0))

def source_program():
    n=len(RIM)
    p=[[x,y,z] for loop,z in [(RIM,0),(RIM,H),(BORE,0),(BORE,H)] for x,y in loop]
    faces=[]
    for i in range(n):
        j=(i+1)%n
        faces.extend(([i,j,n+j,n+i],[2*n+j,2*n+i,3*n+i,3*n+j],
            [j,i,2*n+i,2*n+j],[n+i,n+j,3*n+j,3*n+i]))
    box=[[x,y,z] for z in [1.5,2.5] for x,y in [[3.75,-.25],[4.25,-.25],[4.25,.25],[3.75,.25]]]
    box_faces=[[3,2,1,0],[4,5,6,7]] + [[i,(i+1)%4,4+(i+1)%4,4+i] for i in range(4)]
    return dict(version=1,parameters={},steps=[
        dict(name='housing',action=surface(p,faces,5)),
        dict(name='other',action=surface(box,box_faces,53)),
        dict(name='physical',action=dict(kind='edit',target=target('housing',32),operation=dict(kind='set_quad_diagonal',diagonal='one_three'))),
        dict(name='uv',action=dict(kind='edit',target=target('housing',32),operation=dict(kind='game',edit=dict(kind='project_uv',projection=dict(kind='planar',origin=[0,0,0],u=[1,0,0],v=[0,0,1]),channel=1)))),
        dict(name='paint',action=dict(kind='edit',target=target('housing',32),operation=dict(kind='game',edit=dict(kind='set_colors',rgba=[.25,.625,.75,1.])))),
    ])

def audit_side_fields(mesh):
    err=0.
    for key,f in mesh['faces'].items():
        if f['material']!=5:continue
        uv=mesh['game_attributes']['uv1'][key]
        color=mesh['game_attributes']['colors'][key]
        assert len(uv)==len(color)==len(f['vertices'])
        for v,tex,c in zip(f['vertices'],uv,color):
            p=mesh['vertices'][str(v)]
            err=max(err,abs(p[0]-tex[0]),abs(p[2]-tex[1]))
            assert c==[.25,.625,.75,1.]
    assert err<=2e-6,err
    return err

def article(mesh):
    return {f:entry for f,entry in mesh['faces'].items() if entry['material']==53}

def protected(src,dst):
    faces=article(src)
    assert len(faces)==6 and article(dst)==faces
    ids={v for f in faces.values() for v in f['vertices']}
    edges={k:e for k,e in src['edges'].items() if all(v in ids for v in e['vertices'])}
    assert len(edges)==12 and all(dst['edges'][k]==v for k,v in edges.items())
    assert all(src['vertices'][str(v)]==dst['vertices'][str(v)] for v in ids)

def run(args):
    expected={}
    reports={}
    area,mx,my=[a-b for a,b in zip(moments(RIM),moments(BORE))]
    for ref in (True,False):
        for keep in (['negative'] if args.source_only else ([args.keep] if args.keep else ['negative','positive'])):
            with Client(args.binary.resolve(),reference=ref) as c:
                executor=c.call(dict(command='capabilities'))['backend']
                c.apply([dict(command='define_program',program=source_program())],request_id='port')
                before=c.call(dict(command='get_mesh'))['mesh']
                row=c.inspect()['mesh']
                assert row['components']==2 and row['boundary_edges']==0
                assert abs(row['signed_volume']-float(area*F(H)+F(1,4)))<1e-9
                assert len(before['vertices'])==40 and len(before['faces'])==38
                audit_side_fields(before);protected(before,before)
                src=[int(f) for f,v in before['faces'].items() if v['material']==5]
                assert len(src)==32
                if args.source_only:
                    reports[executor]=dict(verified_source=True,source_volume=row['signed_volume'],cross_section_area=str(area),moment_x=str(mx),moment_y=str(my))
                    continue
                # Bake the source so a direct selected operation can follow the live program.
                c.apply([dict(command='bake_program')],request_id='freeze')
                frozen=c.call(dict(command='get_mesh'))['mesh']
                assert_polymesh_f32_exact(before,frozen)
                params=dict(plane=dict(origin=[0,0,B],normal=[-SX,-SY,1.]),keep=keep,cap=True,material=79,max_rounding_error=1e-6)
                def apply(fs,request):
                    return c.apply([dict(command='operation',operation=dict(kind='plane_trim',parameters=dict(faces=fs,params=params)),output_prefix='rim')],request_id=request)
                rev=c.revision
                try:apply(src[:-1],'incomplete')
                except KernelError:pass
                else:raise AssertionError('partial component accepted')
                assert c.revision==rev
                assert_polymesh_f32_exact(before,c.call(dict(command='get_mesh'))['mesh'])
                apply(src,'trim')
                out=c.call(dict(command='get_mesh'))['mesh']; stats=c.inspect()['mesh']
                protected(before,out); ue=audit_side_fields(out)
                lower=F(B)*area+F(SX)*mx+F(SY)*my
                solid=lower if keep=='negative' else area*F(H)-lower
                assert abs(stats['signed_volume']-float(solid+F(1,4)))<2e-5
                assert stats['components']==2 and stats['boundary_edges']==0 and stats['euler_characteristic']==2
                cap_area=cap_err=0.
                for f in out['faces'].values():
                    if f['material']!=79:continue
                    s=[out['vertices'][str(v)] for v in f['vertices']]
                    cap_err=max(cap_err,max(abs(z-B-SX*x-SY*y) for x,y,z in s))
                    ends=[0]+f.get('hole_starts',[])+[len(s)]
                    for lo,hi in zip(ends,ends[1:]):
                        ring=s[lo:hi]
                        cap_area+=sum(x*v-u*y for (x,y,_),(u,v,_) in zip(ring,ring[1:]+ring[:1]))/2
                assert cap_err<2e-6 and abs(cap_area-(1 if keep=='negative' else -1)*float(area))<2e-5
                def ray(x,y):
                    return c.call(dict(command='ray_cast',origin=[x,y,5],direction=[0,0,-1]))['hit']
                assert ray(.25,-.125) is None
                for x,y in [(1.25,0.),(-1.25,0.),(0.,.875)]:
                    h=ray(x,y);assert h and abs(h['point'][2]-(B+SX*x+SY*y if keep=='negative' else H))<3e-6
                if ref:expected[keep]=out
                else:assert_polymesh_f32_exact(expected[keep],out)
                with tempfile.TemporaryDirectory(dir=args.out.parent) as tmp:
                    path=Path(tmp)/'trim.native.json';c.call(dict(command='save',path=str(path.resolve())))
                    with Client(args.binary.resolve(),reference=not ref) as rr:
                        rr.call(dict(command='load',expected_revision=0,path=str(path.resolve())))
                        assert_polymesh_f32_exact(out,rr.call(dict(command='get_mesh'))['mesh'])
                reports[executor+'/'+keep]=dict(components=2,expected_volume_with_protected_box=float(solid+F(1,4)),observed_volume=stats['signed_volume'],
                    expected_cap_area_xy=str(area),signed_cap_area_xy=cap_area,max_plane_error=cap_err,max_source_field_error=ue,
                    protected_faces=6,protected_edges=12,protected_vertices=8,through_port_ray_clear=True,three_solid_rays=True,opposite_executor_reopen=True)
    args.out.write_text(json.dumps(reports,indent=2)+'\n')
if __name__=='__main__':
    ap=argparse.ArgumentParser(description=__doc__);ap.add_argument('--binary',type=Path,required=True);ap.add_argument('--out',type=Path,required=True);ap.add_argument('--source-only',action='store_true')
    ap.add_argument('--keep', choices=['negative', 'positive'])
    run(ap.parse_args())
