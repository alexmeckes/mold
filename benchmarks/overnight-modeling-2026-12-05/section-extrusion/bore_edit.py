"""Change a source bore at fixed section height and measure the associated spacer."""
import argparse
import json
import sys
from fractions import Fraction as F
from pathlib import Path
sys.path.insert(0,'sdk/python')
from mesh_kernel import Client
sys.path.insert(0, 'scripts')
from review_extrude_section import RIM, BORE, NORMAL, OFFSET, THICK, RAW, rings, hashed, target

H=F(3,2)
def footprint(t,u):
    x,y=rings(RIM,t)[2]
    bx=BORE[0][0]+t*(u-BORE[0][0])
    by=BORE[0][1]+t*(BORE[1][1]-BORE[0][1])
    return 4*(x*y-bx*by)

def program():
    p=json.loads(RAW.read_text())
    p['parameters']={'bore_half':dict(value=.375,min=.25,max=.625)}
    coords=p['steps'][0]['action']['params']['positions']
    for i in range(12,16):
        sign=-1 if coords[i][0]<0 else 1
        coords[i][0]=dict(parameter='bore_half',scale=sign)
        coords[i][2]=dict(parameter='bore_half',scale=sign*.75,offset=2)
    params=dict(plane=dict(origin=[0,0,float(H)],normal=[-.75,0,1]),start_offset=float(OFFSET),
                thickness=float(THICK),material=71,coordinate_bound=32,max_rounding_error=0)
    p['steps'].append(dict(name='spacer',action=dict(kind='edit',target=target('port',16),
                      operation=dict(kind='extrude_section',params=params))))
    return p

def sub(a,b):return tuple(x-y for x,y in zip(a,b))
def cross(a,b):return (a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def ray(triangles,x,y):
    start=tuple(coord+(OFFSET-F(1))*n for coord,n in zip((x,y,H+F(3,4)*x),NORMAL))
    hits=set()
    for a,b,c in triangles:
        e1,e2,s=sub(b,a),sub(c,a),sub(start,a)
        h=cross(NORMAL,e2);det=dot(e1,h)
        if not det:continue
        u=dot(s,h)/det;q=cross(s,e1);v=dot(NORMAL,q)/det;t=dot(e2,q)/det
        if t>=0 and u>=0 and v>=0 and u+v<=1:hits.add(t)
    return sorted(hits)

def check(c,u):
    m=c.call(dict(command='get_mesh'))['mesh']
    faces=[f for f in m['faces'].values() if f['material']==71];ts=[]
    for f in faces:
        ids=f['vertices'];uv=f['corner_uvs']
        if len(ids)==4:assert f['quad_diagonal']=='zero_two'
        for i,j,k in ([(0,1,2),(0,2,3)] if len(ids)==4 else [(0,1,2)]):
            a,b,z=[uv[n] for n in (i,j,k)]
            assert (b[0]-a[0])*(z[1]-a[1])-(b[1]-a[1])*(z[0]-a[0])>0
            ts.append([tuple(map(F,m['vertices'][str(ids[n])])) for n in (i,j,k)])
    assert len(faces)==24 and len(ts)==32
    actual=sum(dot(a,cross(b,z)) for a,b,z in ts)/6
    intended=footprint(H/2,u)*F(5,4)*THICK
    assert actual==intended,(actual,intended)
    assert ray(ts,0,0)==[]
    # A probe at x=1/2 changes from solid material to the open bore as the
    # source's upper bore widens. The outer section and placement stay fixed.
    probe=ray(ts,F(1,2),F(1,16))
    expected=[F(1),1+THICK] if u==F(3,8) else []
    assert probe==expected,(u,probe)
    assert ray(ts,F(15,16),F(7,32))==[F(1),1+THICK]
    st=c.inspect()['mesh']
    src_vol=F(1,3)*(footprint(F(0),u)+4*footprint(F(1,2),u)+footprint(F(1),u))
    assert abs(st['signed_volume']-float(src_vol+intended))<1e-12
    assert st['components']==2 and st['boundary_edges']==0
    return dict(upper_half_bore=str(u),spacer_volume=str(actual),source_volume=str(src_vol),
                bore_probe_hits=list(map(str,probe)),solid_probe_hits=['1','21/16'],physical_triangles=len(ts),
                generated_positive_uv_triangles=len(ts),geometry=hashed({k:v for k,v in m.items() if k!='next_id'}))

def run(args):
    args.out.mkdir(parents=True,exist_ok=False);proof={}
    for ref in (True,False):
        with Client(args.binary.resolve(),reference=ref) as c:
            backend=c.call(dict(command='capabilities'))['backend']
            c.apply([dict(command='define_program',program=program())],request_id='associate')
            initial=check(c,F(3,8))
            c.apply([dict(command='set_parameters',values=dict(bore_half=.625))],request_id='widen')
            wide=check(c,F(5,8));assert initial['spacer_volume']!=wide['spacer_volume']
            c.call(dict(command='undo',expected_revision=c.revision))
            assert check(c,F(3,8))==initial
            c.call(dict(command='redo',expected_revision=c.revision))
            assert check(c,F(5,8))==wide
            path=(args.out/('ref.json' if ref else 'metal.json')).resolve()
            c.call(dict(command='save_compact',path=str(path)))
            with Client(args.binary.resolve(),reference=not ref) as other:
                other.call(dict(command='load',expected_revision=0,path=str(path)))
                assert check(other,F(5,8))==wide
            proof[backend]=dict(initial=initial,widened=wide,undo_redo_and_opposite_reopen=True)
    (args.out/'summary.json').write_text(json.dumps(proof,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary',type=Path,required=True);p.add_argument('--out',type=Path,required=True)
    run(p.parse_args())
