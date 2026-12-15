"""Physical oracle for a world-space spacer derived from a varying hollow port section."""
import argparse
import hashlib
import json
import math
import sys
from fractions import Fraction as F
from pathlib import Path
sys.path.insert(0,'sdk/python')
from mesh_kernel import Client
from trim_oracle import target

SLOPE = F(3,4)
NORMAL = (-F(3,5),F(0),F(4,5))
OFFSET, THICK = F(25,4), F(5,16)
RIM = ((F(2),F(1)), (F(1),F(3,4)))
BORE = ((F(5,8),F(3,8)),(F(3,8),F(1,4)))

def rings(section, t):
    (x0,y0),(x1,y1)=section
    x,y=x0+(x1-x0)*t,y0+(y1-y0)*t
    return [(-x,-y),(x,-y),(x,y),(-x,y)]

def point(x,y,h,dist=F(0)):
    return [float(v+dist*n) for v,n in zip((x,y,h+SLOPE*x),NORMAL)]

def footprint(t):
    (x,y)=rings(RIM,t)[2];(u,v)=rings(BORE,t)[2]
    return 4*(x*y-u*v)

def sides():
    faces=[]
    for a in range(4):
        b=(a+1)%4
        faces.extend(([a,b,4+b,4+a],[8+b,8+a,12+a,12+b],
                      [b,a,8+a,8+b],[4+a,4+b,12+b,12+a]))
    return faces

def surface(points,material):
    return dict(kind='indexed_surface',params=dict(positions=points,faces=sides(),material=material,
                coordinate_bound=32,max_rounding_error=0))

def source():
    positions=[point(x,y,2*t) for section in (RIM,BORE) for t in [F(0),F(1)] for x,y in rings(section,t)]
    return dict(version=1,parameters={},steps=[dict(name='port',action=surface(positions,13))])

def digest(value):
    return hashlib.sha256(json.dumps(value,sort_keys=True,separators=(',',':')).encode()).hexdigest()

def run(args):
    results={}
    for reference in ([True] if args.reference_only else [True,False]):
        with Client(args.binary.resolve(),reference=reference) as c:
            backend=c.call(dict(command='capabilities'))['backend']
            c.apply([dict(command='define_program',program=source())],request_id='tapered-port')
            stats=c.inspect()['mesh']
            # Cross-sectional area is quadratic in t. Simpson's rule is exact.
            source_volume=F(2,6)*(footprint(F(0))+4*footprint(F(1,2))+footprint(F(1)))
            assert abs(stats['signed_volume']-float(source_volume))<1e-12
            before=c.call(dict(command='get_mesh'))['mesh']
            cases=[]
            for h in [F(1,2),F(3,2)]:
                plane=dict(origin=[0.,0.,float(h)],normal=[-.75,0.,1.])
                q=dict(command='inspect_section',expected_revision=c.revision,target=target('port',16),plane=plane)
                region,=c.call(q)['report']['regions']
                hole,=region['holes']
                assert len(region['source_faces'])==8
                loops=[]
                for observed,domain in [(region['outer'],RIM),(hole,BORE)]:
                    expected=[point(x,y,h) for x,y in rings(domain,h/2)]
                    assert sorted(expected)==sorted(observed)
                    loops.append([next(p for p in observed if p==v) for v in expected])
                # Existing interface requires a second authored program and a
                # client-side copy/placement of the section's world rings.
                positions=[[float(F(v)+off*n) for v,n in zip(p,NORMAL)]
                           for loop in loops for off in (OFFSET,OFFSET+THICK) for p in loop]
                with Client(args.binary.resolve(),reference=reference) as part:
                    part.apply([dict(command='define_program', program=dict(version=1,parameters={},
                        steps=[dict(name='spacer',action=surface(positions,71))]))], request_id='spacer')
                    mesh=part.call(dict(command='get_mesh'))['mesh']
                    assert sorted(mesh['vertices'].values())==sorted(positions)
                    st=part.inspect()['mesh']
                    assert st['components']==1 and st['boundary_edges']==0 and st['euler_characteristic']==0
                    area=footprint(h/2)*F(5,4);volume=area*THICK
                    assert abs(st['signed_volume']-float(volume))<1e-12
                    cases.append(dict(plane_height=str(h),true_area=str(area),volume=str(volume),
                        measured_volume=st['signed_volume'],world_vertices=digest(sorted(positions))))
            assert c.revision==1 and c.call(dict(command='get_mesh'))['mesh']==before
            assert cases[0]['world_vertices']!=cases[1]['world_vertices'] and cases[0]['volume']!=cases[1]['volume']
            results[backend]=dict(source_volume=str(source_volume),source_mesh=digest(before),manual_world_space_spacers=cases)
    args.out.write_text(json.dumps(results,indent=2)+'\n')

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary',type=Path,required=True);p.add_argument('--out',type=Path,required=True)
    p.add_argument('--reference-only',action='store_true')
    run(p.parse_args())
