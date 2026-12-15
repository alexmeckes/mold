"""Verify a single two-sided cut against exact sections and two frozen separate trims."""
import argparse,json
from pathlib import Path
from parting_kerf import Client,F,source,expected,characterize,SLOPE
def run(a):
    report={}
    manual=json.loads(a.manual.read_text())
    for ref in (True,False):
        for center,width in [(F(1),F(5,8)),(F(5,4),F(5,16))]:
            lo,hi,lv,hv=expected(center,width)
            with Client(a.binary.resolve(),reference=ref) as c:
                backend=c.call(dict(command='capabilities'))['backend']
                key=backend+'/'+str(center)+'/'+str(width)
                c.apply([dict(command='define_program',program=source()),dict(command='bake_program')],request_id='source')
                before=c.call(dict(command='get_mesh'))['mesh']
                # Either sign and any nonzero scale must retain the physical cut.
                sign=-1 if a.reverse_normal else 1
                normal=[-.75*sign*a.scale,0,sign*a.scale]
                c.apply([dict(command='operation',operation=dict(kind='parting_cut',parameters=dict(
                    faces=sorted(map(int,before['faces'])),params=dict(plane=dict(origin=[0,0,float(center)],normal=normal),
                    kerf_width=float(width),negative_material=81,positive_material=82,max_rounding_error=0))),output_prefix='cut')],request_id='part')
                m=c.call(dict(command='get_mesh'))['mesh']
                stats=c.inspect()['mesh']
                assert stats['components']==2 and stats['boundary_edges']==0 and stats['euler_characteristic']==0
                def cast(x,start,up):
                    res=c.call(dict(command='ray_cast',origin=[float(x),.0625,float(start+SLOPE*x)],direction=[0,0,1 if up else -1]))['hit']
                    return None if res is None else (F(res['point'][2])-SLOPE*x,m['faces'][str(res['face'])]['material'])
                counts=0;row={}
                for i,(side,level,volume) in enumerate([('negative',lo,lv),('positive',hi,hv)]):
                    material=(82-i if a.reverse_normal else 81+i)
                    ids=[fid for fid,face in m['faces'].items() if all((F(m['vertices'][str(v)][2])-SLOPE*F(m['vertices'][str(v)][0])<center)==(i==0) for v in face['vertices'])]
                    counts+=len(ids)
                    metrics=characterize(m,ids,side,level,volume,material)
                    original={k:v for k,v in manual[key][side].items() if k!='rays'}
                    assert original==metrics,(side,original,metrics)
                    assert cast(F(7,8),center,i==1)==(level,material)
                    assert cast(F(0),center,i==1) is None
                    assert cast(F(1,2),center,i==1)==((level,material) if i or lo>1 else None)
                    row[side]=metrics
                from_below=cast(F(1,2),-1,True)
                assert from_below==((F(1),13) if lo>1 else (hi,81 if a.reverse_normal else 82)),from_below
                assert counts==len(m['faces']) and F(row['positive']['clamped_plane_coordinate'])-F(row['negative']['clamped_plane_coordinate'])==width
                row.update(ring_from_gap_both=True,bore_from_gap_both_open=True,offset_bore_hit_from_below=[str(x) for x in from_below],
                           physical_gap=str(width),discarded_volume=manual[key]['discarded_volume'],matched_separate_half_triangles=True)
                report[key]=row
    a.out.write_text(json.dumps(report,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for k in ('binary','manual','out'):p.add_argument('--'+k,type=Path,required=True)
    p.add_argument('--reverse-normal',action='store_true')
    p.add_argument('--scale',type=float,default=1)
    run(p.parse_args())
