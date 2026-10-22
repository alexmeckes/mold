#!/usr/bin/env python3
"""Check represented conduit end-cap vertices against actual shoulder triangles."""
import argparse,json,math
from pathlib import Path
parser=argparse.ArgumentParser();parser.add_argument('evidence',type=Path);args=parser.parse_args()
def represented_triangles(face):
 n=len(face['vertices'])
 assert not face.get('hole_starts'), 'body contact probes require simple tri/quad faces'
 if n==3:return [[0,1,2]]
 assert n==4, 'body contact probes require simple tri/quad faces'
 if face.get('quad_diagonal')=='one_three':return [[0,1,3],[1,2,3]]
 return [[0,1,2],[0,2,3]]
def save(name,value):(args.evidence/name).write_text(json.dumps(value,indent=2)+'\n')
def attachment(mesh,label):
 hardware=[f for f in mesh['faces'].values() if f['material']==3]
 pending={v for f in hardware for v in f['vertices']};rows=[]
 while pending:
  component={next(iter(pending))}
  while True:
   grown=component|{v for f in hardware if component.intersection(f['vertices']) for v in f['vertices']}
   if grown==component:break
   component=grown
  pending-=component;assert len(component)==8
  points=[[mesh['vertices'][str(v)][0]-3,*mesh['vertices'][str(v)][1:]] for v in component]
  center=[sum(point[k] for point in points)/8 for k in range(3)];hits=[]
  for f in mesh['faces'].values():
   if f['material'] not in [0,1,2]:continue
   vertices=[mesh['vertices'][str(v)] for v in f['vertices']]
   for triangle in represented_triangles(f):
    a,b,c=[vertices[i] for i in triangle]
    ab=[b[k]-a[k] for k in range(3)];ac=[c[k]-a[k] for k in range(3)]
    determinant=ab[0]*ac[1]-ab[1]*ac[0]
    if abs(determinant)<1e-12:continue
    ap=[center[k]-a[k] for k in range(2)]
    u=(ap[0]*ac[1]-ap[1]*ac[0])/determinant;v=(ab[0]*ap[1]-ab[1]*ap[0])/determinant
    if u< -1e-7 or v< -1e-7 or u+v>1+1e-7:continue
    z=a[2]+u*ab[2]+v*ac[2]
    normal=[ab[1]*ac[2]-ab[2]*ac[1],ab[2]*ac[0]-ab[0]*ac[2],determinant]
    length=math.sqrt(sum(x*x for x in normal));normal=[x/length*(1 if normal[2]>0 else -1) for x in normal]
    hits.append((z,normal))
  assert hits,center
  z,normal=max(hits,key=lambda hit:hit[0]);contact=[center[0],center[1],z]
  distances=[sum((point[k]-contact[k])*normal[k] for k in range(3)) for point in points]
  assert min(distances)<-.001 and max(distances)>.001,(label,center,distances)
  rows.append(dict(center=center,shell_hit=contact,normal=normal,minimum_signed_head_distance=min(distances),maximum_signed_head_distance=max(distances)))
 assert len(rows)==7
 save(f'attachment-{label}.json',dict(instances=rows,all_heads_cross_actual_shell_surface=True))
rows=[]
for label,filename in [('default','mesh.json'),('resized','resized-mesh.json')]:
 mesh=json.loads((args.evidence/filename).read_text());attachment(mesh,label);triangles=[]
 for f in mesh['faces'].values():
  if f['material'] not in [0,1,2]:continue
  # These contacts lie on the original uncut convex source-grid quads at y=-1.02.
  points=[mesh['vertices'][str(v)] for v in f['vertices']]
  for indices in represented_triangles(f):triangles.append([points[i] for i in indices])
 caps=[(fid,f) for fid,f in mesh['faces'].items() if f.get('hole_names')==['bore']];assert len(caps)==2
 for fid,f in caps:
  assert len(f['vertices'])==10 and f['hole_starts']==[6]
  for corner,v in enumerate(f['vertices']):
   raw=mesh['vertices'][str(v)];point=[raw[0]-6,raw[1],raw[2]];hits=[]
   for a,b,c in triangles:
    ab=[b[k]-a[k] for k in range(3)];ac=[c[k]-a[k] for k in range(3)]
    determinant=ab[0]*ac[1]-ab[1]*ac[0]
    if abs(determinant)<1e-12:continue
    ap=[point[k]-a[k] for k in range(2)]
    u=(ap[0]*ac[1]-ap[1]*ac[0])/determinant;w=(ab[0]*ap[1]-ab[1]*ap[0])/determinant
    if u>=-1e-7 and w>=-1e-7 and u+w<=1+1e-7:hits.append(a[2]+u*ab[2]+w*ac[2])
   assert hits,(label,fid,corner,point)
   height=max(hits);error=abs(height-point[2]);assert error<2e-6,(label,fid,corner,error)
   rows.append(dict(parameters=label,cap_face=fid,corner=corner,loop='outer' if corner<6 else 'bore',assembled_point=point,shell_ray_height=height,error=error))
report=dict(cap_vertices_per_parameter_setting=20,total_checks=len(rows),maximum_error=max(row['error'] for row in rows),scope='represented cap vertex contacts on original source-grid facets only',checks=rows)
(args.evidence/'cap-attachment-proof.json').write_text(json.dumps(report,indent=2)+'\n');print('cap attachment passed',report['maximum_error'])
