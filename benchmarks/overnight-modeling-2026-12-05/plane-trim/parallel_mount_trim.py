"""Zero-error oblique trim through a closed sleeve between parallel pitched mounts."""
import argparse,json,sys,tempfile
from pathlib import Path
from trim_oracle import RIM,BORE,B,SX,SY,H,F,source_program,target,protected,audit_side_fields,moments
sys.path.insert(0,'sdk/python')
from mesh_kernel import Client

def run(args):
    program=source_program()
    positions=program['steps'][0]['action']['params']['positions']
    for point in positions:
        x,y,z=point
        assert z in (0.,H)
        point[2]=B+SX*x+SY*y+(-.5 if z==0 else 1.5)
    area=moments(RIM)[0]-moments(BORE)[0]
    records={}
    for ref in (True,False):
        for side,height in [('negative',.5),('positive',1.5)]:
            with Client(args.binary,reference=ref) as c,tempfile.TemporaryDirectory(dir=args.out.parent) as tmp:
                executor=c.call(dict(command='capabilities'))['backend']
                c.apply([dict(command='define_program',program=program)],request_id='angled-flanges')
                before=c.call(dict(command='get_mesh'))['mesh']; audit_side_fields(before)
                assert abs(c.inspect()['mesh']['signed_volume'] - float(2*area+F(1,4)))<1e-10
                c.apply([dict(command='bake_program')],request_id='freeze')
                c.apply([dict(command='apply_to_target',target=target('housing',32),operation=dict(kind='plane_trim',
                    params=dict(plane=dict(origin=[0,0,B],normal=[-SX,-SY,1]),cap=True,keep=side,material=79,
                                max_rounding_error=0.)),output_prefix='cut')],request_id='trim')
                mesh=c.call(dict(command='get_mesh'))['mesh']; protected(before,mesh); audit_side_fields(mesh)
                signed=F(0);remaining={};stats=c.inspect()['mesh']
                for fid,face in mesh['faces'].items():
                    if face['material']!=79:continue
                    pts=[[F(k) for k in mesh['vertices'][str(v)]] for v in face['vertices']]
                    assert all(z==F(B)+F(SX)*x+F(SY)*y for x,y,z in pts)
                    assert len(pts)==3
                    signed+=sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(pts,pts[1:]+pts[:1]))/2
                assert signed==(area if side=='negative' else -area)
                exp=float(area*F(height)+F(1,4))
                assert abs(exp-stats['signed_volume'])<1e-10
                assert stats['components']==2 and stats['boundary_edges']==0 and stats['euler_characteristic']==2
                for x,y in [(1.,0.),(-1.,0.),(0.,.875),(.25,-.125)]:
                    hit=c.call(dict(command='ray_cast',origin=[x,y,6],direction=[0,0,-1]))['hit']
                    if (x,y)==(.25,-.125):assert hit is None
                    else: assert abs(hit['point'][2]-(B+SX*x+SY*y+(0 if side=='negative' else 1.5)))<2e-6
                path=Path(tmp)/'trim.native.json'
                c.call(dict(command='save',path=str(path)))
                with Client(args.binary,reference=not ref) as other:
                    other.call(dict(command='load',path=str(path),expected_revision=0))
                    assert other.call(dict(command='get_mesh'))['mesh']==mesh
                records[executor+'/'+side]=dict(exact_cap_projected_area=str(signed),authored_coordinate_limit=0.,
                        active_height=height,expected_volume=exp,actual_volume=stats['signed_volume'],opposite_executor_recovery=True)
    args.out.write_text(json.dumps(records,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--binary',type=Path,required=True);p.add_argument('--out',type=Path,required=True)
    run(p.parse_args())
