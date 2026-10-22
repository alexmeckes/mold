#!/usr/bin/env python3
"""Independent point/triangle and segment/segment minimum-distance audit.
Uses the final represented triangle meshes; does not reuse kernel interval axes.
"""
import argparse,json,math
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('directory',type=Path);a=p.parse_args();D=a.directory

def sub(a,b):return tuple(x-y for x,y in zip(a,b))
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def cross(a,b):return (a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0])
def norm(a):return dot(a,a)
def point_segment(p,a,b):
 u=sub(b,a);t=max(0.,min(1.,dot(sub(p,a),u)/norm(u)));return norm(sub(p,tuple(x+t*y for x,y in zip(a,u))))
def point_triangle(p,t):
 a,b,c=t;ab=sub(b,a);ac=sub(c,a);ap=sub(p,a);n=cross(ab,ac);nn=norm(n);assert nn>0
 h=dot(ap,n)/nn;q=tuple(x-h*y for x,y in zip(p,n));aq=sub(q,a)
 aa=norm(ab);bb=dot(ab,ac);cc=norm(ac);den=aa*cc-bb*bb
 u=(cc*dot(aq,ab)-bb*dot(aq,ac))/den;v=(aa*dot(aq,ac)-bb*dot(aq,ab))/den
 if u>=0 and v>=0 and u+v<=1:return h*h*nn
 return min(point_segment(p,t[i],t[(i+1)%3]) for i in range(3))
def segment_segment(a,b,c,d):
 u=sub(b,a);v=sub(d,c);w=sub(a,c);aa=norm(u);bb=dot(u,v);cc=norm(v);dd=dot(u,w);ee=dot(v,w);den=aa*cc-bb*bb
 candidates=[point_segment(a,c,d),point_segment(b,c,d),point_segment(c,a,b),point_segment(d,a,b)]
 if den>1e-24:
  s=(bb*ee-cc*dd)/den;t=(aa*ee-bb*dd)/den
  if 0<=s<=1 and 0<=t<=1:candidates.append(norm(tuple(w[k]+s*u[k]-t*v[k] for k in range(3))))
 return min(candidates)
def triangles(mesh):
 result=[]
 for face in mesh['faces'].values():
  assert not face.get('hole_starts');n=len(face['vertices']);assert n in [3,4]
  indices=[[0,1,2]] if n==3 else ([[0,1,3],[1,2,3]] if face.get('quad_diagonal')=='one_three' else [[0,1,2],[0,2,3]])
  for tri in indices:result.append(tuple(tuple(mesh['vertices'][str(face['vertices'][i])]) for i in tri))
 return result

def minimum(a,b):
 best=min(norm(sub(x,y)) for x in a[0] for y in b[0]);pairs=0
 bbox=lambda t:([min(v[k] for v in t) for k in range(3)],[max(v[k] for v in t) for k in range(3)])
 ab=[bbox(t) for t in a];bb=[bbox(t) for t in b]
 for i,x in enumerate(a):
  for j,y in enumerate(b):
   amin,amax=ab[i];bmin,bmax=bb[j];lower=sum(max(0.,amin[k]-bmax[k],bmin[k]-amax[k])**2 for k in range(3))
   if lower>best:continue
   pairs+=1
   best=min(best,*(point_triangle(p,y) for p in x),*(point_triangle(p,x) for p in y),*(segment_segment(x[k],x[(k+1)%3],y[l],y[(l+1)%3]) for k in range(3) for l in range(3)))
 return math.sqrt(max(0,best)),pairs
# Sanity checks include closest features in triangle interiors and skew edge interiors.
assert abs(point_triangle((.2,.2,2),((0,0,0),(1,0,0),(0,1,0)))-4)<1e-12
assert abs(segment_segment((-1,0,0),(1,0,0),(0,-1,1),(0,1,1))-1)<1e-12
rows=[]
for label in ['default','resized']:
 proof=json.loads((D/f'panel-proof-{label}.json').read_text())['reports']
 for backend in ['gpu','reference']:
  assembly=json.loads((D/f'assembly-{backend}-{label}.json').read_text())
  for panel,base,name in [('side_panel_mesh','side_base_mesh','side'),('grip_pad_mesh','grip_base_mesh','grip')]:
   panel_tri=triangles(assembly['parts'][panel]['mesh']);target_tri=triangles(assembly['parts'][base]['mesh']);distance,pairs=minimum(panel_tri,target_tri);report=proof[name]
   assert distance>=.02-2e-6,(name,label,distance)
   assert report['minimum_separation_lower_bound']<=distance+2e-6
   assert distance<=report['minimum_separation_upper_bound']+2e-6
   rows.append(dict(panel=name,backend=backend,variant=label,minimum_triangle_distance=distance,required=.02,engine_lower_bound=report['minimum_separation_lower_bound'],engine_upper_bound=report['minimum_separation_upper_bound'],panel_triangles=len(panel_tri),target_triangles=len(target_tri),evaluated_pairs_after_aabb_pruning=pairs))
report=dict(status='pass',method='Independent point/triangle plus edge/edge feature distances on final represented meshes; AABB pruning only skips pairs beyond current minimum.',rows=rows)
(D/'independent-distance-audit.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
