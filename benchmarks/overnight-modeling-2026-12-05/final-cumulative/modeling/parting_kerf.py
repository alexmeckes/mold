"""Exact kerf-volume and clearance checks for a hollow tapered two-piece housing."""
import argparse
import hashlib
import json
from fractions import Fraction as F
from pathlib import Path
import sys
sys.path.insert(0,'sdk/python')
from mesh_kernel import Client,KernelError
from section_mating_plate import source,footprint,point,SLOPE,NORMAL,digest
from trim_oracle import target

def interval_volume(a,b):
    a,b=F(a),F(b)
    return (b-a)*(footprint(a/2)+4*footprint((a+b)/4)+footprint(b/2))/6

def point3(m,id):
    return tuple(map(F,m['vertices'][str(id)]))

def minus(a,b):return tuple(x-y for x,y in zip(a,b))
def cross(a,b):return (a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def triangles(m,id):
    f=m['faces'][str(id)];v=f['vertices']
    triplets=([(0,1,2)] if len(v)==3 else [(0,1,3),(1,2,3)] if f.get('quad_diagonal')=='one_three' else [(0,1,2),(0,2,3)])
    return [[point3(m,v[i]) for i in t] for t in triplets]

def expected(center,width):
    # z - (3/4)x = h, so projection along the physical unit normal is (4/5)h.
    a,b=center-F(5,8)*width,center+F(5,8)*width
    return a,b,interval_volume(0,a),interval_volume(b,2)

def characterize(m,ids,side,h,volume,material=None):
    if material is None:material=81 if side=='negative' else 82
    tris=[t for id in ids for t in triangles(m,id)]
    caps=[t for id in ids if m['faces'][str(id)]['material']==material for t in triangles(m,id)]
    assert caps and all(p[2]-SLOPE*p[0]==h for t in caps for p in t)
    # Signed XY area has opposite sign on the two retained pieces.
    area=sum(cross(minus(b,a),minus(c,a))[2] for a,b,c in caps)/2
    sign=1 if side=='negative' else -1
    assert area==sign*footprint(h/2),(area,h,side)
    assert sum(dot(a,cross(b,c)) for a,b,c in tris)/6==volume
    all_points=set(p for t in tris for p in t)
    proj=[dot(p,NORMAL) for p in all_points]
    assert (max(proj) if side=='negative' else min(proj))==F(4,5)*h
    # Canonical geometric signature ignores only generated integer names.
    return dict(volume=str(volume),signed_projected_cap_area=str(area),faces=len(ids),
                triangles=len(tris),cut_vertices=len({p for t in caps for p in t}),
                clamped_plane_coordinate=str(F(4,5)*h),
                physical_triangles_sha256=digest(sorted(sorted([list(map(str,p)) for p in t]) for t in tris)))

def housing_rays(c,m,side,h,center,cap=None):
    # Changing the kerf center changes whether the lower cap covers x=1/2.
    # At x=1/2 the tapered inner wall intersects the vertical ray at h=1.
    def cast(x,start,up):
        y=F(1,16)
        hit=c.call(dict(command='ray_cast',origin=[float(x),float(y),float(start+SLOPE*x)],
                        direction=[0,0,1 if up else -1]))['hit']
        if hit is None:return None
        observed=F(hit['point'][2])-SLOPE*x
        return observed,m['faces'][str(hit['face'])]['material']
    up=side=='positive'
    if cap is None:cap=82 if up else 81
    ring=cast(F(7,8),center,up)
    assert ring==(h,cap),(side,ring,h)
    assert cast(F(0),center,up) is None
    inner=cast(F(1,2),center,up)
    assert inner==((h,cap) if up or h>1 else None),(side,h,inner)
    bottom=cast(F(1,2),F(-1),True)
    assert bottom==((h,cap) if up else (F(1),13) if h>1 else None),(bottom,side,h)
    return dict(ring_hit_plane=str(h),ring_material=cap,open_central_bore=True,
                offset_bore_from_gap=None if inner is None else str(inner[0]),
                offset_bore_from_below=None if bottom is None else str(bottom[0]))

def run(args):
    report={}
    for ref in (True,False):
        for center,width in [(F(1),F(5,8)),(F(5,4),F(5,16))]:
            a,b,low,high=expected(center,width)
            assert 0<a<b<2
            result={}
            for side,h,volume in [('negative',a,low),('positive',b,high)]:
                with Client(args.binary.resolve(),reference=ref) as c:
                    backend=c.call(dict(command='capabilities'))['backend']
                    prog=source()
                    authored_side=({'negative':'positive','positive':'negative'}[side] if args.reverse_normal else side)
                    normal=[.75,0,-1] if args.reverse_normal else [-.75,0,1]
                    material=81 if authored_side=='negative' else 82
                    op=dict(kind='plane_trim',params=dict(plane=dict(origin=[0,0,float(h)],normal=normal),
                            keep=authored_side,cap=True,material=material,max_rounding_error=0))
                    prog['steps'].append(dict(name='half',action=dict(kind='edit',target=target('port',16),operation=op)))
                    c.apply([dict(command='define_program',program=prog)],request_id='retained-half')
                    mesh=c.call(dict(command='get_mesh'))['mesh'];st=c.inspect()['mesh']
                    assert st['components']==1 and st['boundary_edges']==0 and st['euler_characteristic']==0
                    result[side]=characterize(mesh,mesh['faces'],side,h,volume,material)
                    result[side]['rays']=housing_rays(c,mesh,side,h,center,material)
            assert F(result['positive']['clamped_plane_coordinate'])-F(result['negative']['clamped_plane_coordinate'])==width
            result.update(physical_gap=str(width),discarded_volume=str(interval_volume(a,b)),source_volume=str(interval_volume(F(0),F(2))))
            assert low+high+interval_volume(a,b)==interval_volume(F(0),F(2))
            report[backend+'/'+str(center)+'/'+str(width)]=result
    args.out.write_text(json.dumps(report,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary',type=Path,required=True);p.add_argument('--out',type=Path,required=True)
    p.add_argument('--reverse-normal',action='store_true')
    run(p.parse_args())
