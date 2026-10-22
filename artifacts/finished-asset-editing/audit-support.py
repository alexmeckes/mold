#!/usr/bin/env python3
"""Check that the acceptance fixture exercises actual warped quad surfaces."""
import json,math,sys
from pathlib import Path
D=Path(sys.argv[1]);m=json.loads((D/'support-mesh.json').read_text())
def sub(a,b):return [x-y for x,y in zip(a,b)]
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def cross(a,b):return [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
rows=[]
for fid,f in m['faces'].items():
 if f['material']!=0:continue
 p=[m['vertices'][str(v)] for v in f['vertices']];assert len(p)==4 and f['quad_diagonal']=='zero_two'
 a=cross(sub(p[1],p[0]),sub(p[2],p[0]));b=cross(sub(p[2],p[0]),sub(p[3],p[0]));angle=math.degrees(math.acos(max(-1,min(1,dot(a,b)/math.sqrt(dot(a,a)*dot(b,b))))));departure=abs(dot(sub(p[3],p[0]),a))/math.sqrt(dot(a,a));rows.append(dict(face=fid,triangle_fold_degrees=angle,fourth_corner_plane_departure=departure))
assert len(rows)==48 and all(r['fourth_corner_plane_departure']>1e-6 and 0<r['triangle_fold_degrees']<90 for r in rows)
(D/'support-surface-proof.json').write_text(json.dumps(dict(status='pass',explicit_warped_quads=len(rows),maximum_triangle_fold_degrees=max(r['triangle_fold_degrees'] for r in rows),rows=rows),indent=2)+'\n')
print('All 48 support-stage quads are warped and obey the fold bound')
