"""Identify the triangle limiting a real ordinary trim using its identical binary64 clipping result."""
import argparse, json, math
from pathlib import Path
from trim_oracle import B,SX,SY,Client,source_program,target

def conditioning(mesh):
    rows=[]
    for face_id,face in mesh['faces'].items():
        ids=face['vertices']
        if len(ids)==3: tris=[ids]
        elif len(ids)==4:
            if face.get('diagonal')=='one_three': tris=[[ids[i] for i in ix] for ix in [(0,1,3),(1,2,3)]]
            else: tris=[[ids[i] for i in ix] for ix in [(0,1,2),(0,2,3)]]
        else: raise ValueError(face)
        for tri in tris:
            p,q,r=[mesh['vertices'][str(i)] for i in tri]
            u=[b-a for a,b in zip(p,q)]; v=[b-a for a,b in zip(p,r)]
            area2=math.hypot(*(u[(i+1)%3]*v[(i+2)%3]-u[(i+2)%3]*v[(i+1)%3] for i in range(3)))
            lengths=[math.dist(p,q),math.dist(p,r),math.dist(q,r)]
            rows.append(dict(feature=min(min(lengths),area2/max(lengths)),face=face_id,ids=tri,cap=face['material']==79,points=[p,q,r]))
    return sorted(rows,key=lambda x:x['feature'])

def main(args):
    reports={}
    for side in ('positive','negative'):
        with Client(args.binary.resolve(),reference=True) as c:
            c.apply([dict(command='define_program',program=source_program())],request_id='seed')
            c.apply([dict(command='bake_program')],request_id='freeze')
            c.call(dict(command='precise_begin',expected_revision=c.revision))
            params=dict(plane=dict(origin=[0,0,B],normal=[-SX,-SY,1.]),keep=side,cap=True,material=79)
            c.call(dict(command='precise_apply',expected_revision=0,request_id='cut',commands=[dict(command='apply_to_target',target=target('housing',32),operation=dict(kind='precise_plane_trim',params=params),output_prefix='rim')]))
            mesh=c.call(dict(command='precise_get_mesh'))['mesh']
            ranked=conditioning(mesh)
            reports[side]=dict(nearest=ranked[:5],limiting_cap=next(v for v in ranked if v['cap']),limiting_other=next(v for v in ranked if not v['cap']))
    args.out.write_text(json.dumps(reports,indent=2)+'\n')
if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('--binary',type=Path,required=True);p.add_argument('--out',type=Path,required=True);main(p.parse_args())
